//! `feedback.rs` against what `oracle/pure.ts` and `oracle/db.ts` recorded: the TypeScript, through its own Prisma client, on the same rows.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use eno_ai::claude_first::{CallOpts, Candidate, GeminiApi, GeminiError, GenRequest, GenResponse};
use eno_db::{DbConfig, RoleCheck};
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

#[test]
fn words_and_scores_as_the_typescript_has_them() {
    let mut seen = 0;
    for line in include_str!("../tests/fixtures/shared-lib_classroom-2-words.jsonl").lines() {
        let case = js_compat::json::parse(line).unwrap();
        if case[0] != "words" {
            continue;
        }
        let mut turns = Vec::new();
        for t in case[1].as_array().unwrap() {
            let status = t["assessStatus"].as_str().unwrap();
            if let Some(pron) = pron_of(status, t.get("pron")).unwrap() {
                turns.push((i32::try_from(t["seq"].as_i64().unwrap()).unwrap(), pron));
            }
        }
        let expect: BTreeMap<i32, bool> = case[2]
            .as_object()
            .unwrap()
            .iter()
            .map(|(seq, sentence)| (seq.parse().unwrap(), sentence.is_string()))
            .collect();
        let drill = |seq: i32| expect.range(..seq).next_back().is_some_and(|(_, is)| *is);
        let words: Vec<Value> = words_to_practise(&turns, drill)
            .iter()
            .map(|w| {
                let mut word = json!({ "word": w.word, "score": js_number(w.score), "reliable": w.reliable, "count": w.count });
                if let Some(sounds) = &w.phonemes {
                    word["phonemes"] = json!(sounds);
                }
                word
            })
            .collect();
        assert_eq!(Value::from(words), case[3], "{line}");
        let (pronunciation, fluency) = session_scores(&turns);
        let scores = json!({ "pronunciation": pronunciation.map(js_number), "fluency": fluency.map(js_number) });
        assert_eq!(scores, case[4], "{line}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn a_score_of_another_shape_is_an_error() {
    for bad in [
        json!({ "words": [{ "score": 5 }] }),
        json!({ "words": [null] }),
        json!({ "words": 5 }),
    ] {
        assert!(pron_of("done", Some(&bad)).is_err(), "{bad}");
        assert!(pron_of("failed", Some(&bad)).unwrap().is_none(), "{bad}");
    }
}

#[test]
fn the_log_names_the_status_of_a_failed_call() {
    assert_eq!(DraftError::NotConfigured.status(), Some(503));
    assert_eq!(DraftError::Unusable.status(), None);
}

/// The model and the mail of one case: each seat answers with a status or a text, the last one again and again.
#[derive(Clone)]
struct Script {
    seats: Arc<Vec<Value>>,
    asked: Arc<AtomicU32>,
    alerts: Arc<AtomicU32>,
}

impl Outside for Script {
    fn ai(&self) -> Option<Ai> {
        if self.seats.is_empty() {
            return None;
        }
        Ai::claude_first(None, Some(Arc::new(self.clone())), "unused")
    }

    fn alert<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {
            self.alerts.fetch_add(1, Ordering::SeqCst);
        })
    }
}

type Chunks = BoxStream<'static, Result<GenResponse, GeminiError>>;

impl GeminiApi for Script {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        unreachable!("the report is streamed")
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Chunks, GeminiError>> {
        let asked = self.asked.fetch_add(1, Ordering::SeqCst) as usize;
        let seat = self.seats[asked.min(self.seats.len() - 1)].clone();
        Box::pin(async move {
            let text = match seat {
                Value::Number(status) => {
                    return Err(GeminiError {
                        name: "ApiError".to_owned(),
                        status: status.as_u64().and_then(|s| u16::try_from(s).ok()),
                        message: "down".to_owned(),
                    });
                }
                Value::String(text) => text,
                answer => answer.to_string(),
            };
            let end = Candidate {
                finish_reason: Some("STOP".to_owned()),
                ..Candidate::default()
            };
            let last = GenResponse {
                text,
                candidates: vec![end],
                ..GenResponse::default()
            };
            Ok(stream::iter([Ok(last)]).boxed())
        })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        unreachable!("the report counts nothing")
    }
}

async fn raw(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

async fn fill(admin: &mut PgConnection, clear: &str, case: &Value) {
    raw(admin, "SET session_replication_role = replica").await;
    raw(admin, clear).await;
    for (table, rows) in case["rows"].as_object().unwrap() {
        for row in rows.as_array().unwrap() {
            let columns: Vec<String> = row
                .as_object()
                .unwrap()
                .keys()
                .map(|c| format!("\"{c}\""))
                .collect();
            let columns = columns.join(", ");
            let sql = format!(
                "INSERT INTO \"{table}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{table}\", $1::jsonb)"
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(row)
                .execute(&mut *admin)
                .await
                .unwrap();
        }
    }
    raw(admin, "SET session_replication_role = origin").await;
}

/// `CLASSROOM_2_DB="$(fleetdb shared-lib_classroom-2)"`: it is emptied. `CLASSROOM_2_CASES`: another recording, `oracle/full/db.jsonl`.
/// `CLASSROOM_2_ROLE`: the build logs in as this role, which `oracle/probe/run.sh` gives the rights in `oracle/grants.toml` and no others.
#[tokio::test]
#[ignore = "needs a throwaway database, and waits for the bodies of shared-lib_classroom-1, shared-lib_classroom-4 and shared-lib-43"]
async fn the_same_rows_are_left() {
    let url = std::env::var("CLASSROOM_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = match std::env::var("CLASSROOM_2_ROLE") {
        Ok(role) => {
            let (_, server) = url.split_once('@').unwrap();
            DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap()
        }
        Err(_) => DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
    };
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded = std::env::var("CLASSROOM_2_CASES").map_or_else(
        |_| include_str!("../tests/fixtures/shared-lib_classroom-2-db.jsonl").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recorded
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap());
    let sql = lines.next().unwrap();
    let clear = sql["clear"].as_str().unwrap();
    let mut seen = 0;
    for case in lines {
        fill(&mut admin, clear, &case).await;
        let id = case["id"].as_str().unwrap();
        if case["locked"] == true {
            let key = format!("classroom-feedback:{id}");
            let ttl = Some(Duration::from_secs(60));
            assert!(db.kv().set_if_absent(&key, &"other", ttl).await.unwrap());
        }
        let script = Script {
            seats: Arc::new(case["seats"].as_array().unwrap().clone()),
            asked: Arc::default(),
            alerts: Arc::default(),
        };
        let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
        let outcome = match case["pending"].as_i64().unwrap() {
            0 => match build(&db, &script, id, now).await {
                Ok(BuildOutcome::Ready) => json!("ready"),
                Ok(BuildOutcome::Waiting) => json!("waiting"),
                Ok(BuildOutcome::Pending) => json!("pending"),
                Ok(BuildOutcome::Failed) => json!("failed"),
                Ok(BuildOutcome::Skipped) => json!("skipped"),
                Err(_) => json!("threw"),
            },
            limit => json!(build_pending(&db, &script, limit, now).await.unwrap()),
        };
        let state: String =
            sqlx::query_scalar(AssertSqlSafe(sql["state"].as_str().unwrap().to_owned()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
        let state: Value = serde_json::from_str(&state).unwrap();
        assert_eq!(state, case["state"], "case {seen}: {}", case["rows"]);
        let ours = json!([
            outcome,
            script.alerts.load(Ordering::SeqCst),
            script.asked.load(Ordering::SeqCst)
        ]);
        assert_eq!(
            ours,
            json!([case["outcome"], case["alerts"], case["asked"]]),
            "case {seen}"
        );
        seen += 1;
    }
    assert!(seen > 10, "{seen}");
}
