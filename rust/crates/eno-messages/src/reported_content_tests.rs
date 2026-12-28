//! `w/gap-lib-5/oracle/{pure,db}.ts` ran the TypeScript over the same rows, with the same failures planted by the same trigger.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::Mutex,
    time::Duration,
};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

fn crc32(text: &str) -> u32 {
    !text.bytes().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

/// `["a", 600, "b"]` is 600 times `a`, then `b`.
fn long(text: &Value) -> Option<String> {
    match text {
        Value::Array(parts) => {
            let times = usize::try_from(parts[1].as_u64().unwrap()).unwrap();
            Some(parts[0].as_str().unwrap().repeat(times) + parts[2].as_str().unwrap())
        }
        other => other.as_str().map(str::to_owned),
    }
}

#[test]
fn texts_as_in_typescript() {
    let mut seen = 0;
    for line in include_str!("../tests/fixtures/gap-lib-5-pure.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let args: Vec<Option<String>> = case[1].as_array().unwrap().iter().map(long).collect();
        let text = |i: usize| args[i].as_deref();
        let id = "cmreview0000001";
        let by = || member(text(0), text(1));
        let got = match case[0].as_str().unwrap() {
            "review" => {
                review_pointer(id, text(0).unwrap(), -1, text(2).unwrap(), text(3).unwrap())
            }
            "help-comment" => comment_pointer(id, by(), text(2).unwrap(), text(3).unwrap()),
            "help-post" => post_pointer(id, by(), text(2).unwrap(), text(3).unwrap()),
            "note" => {
                let note = review_removal_note(
                    text(0).unwrap(),
                    text(1),
                    text(2).unwrap(),
                    text(3).unwrap(),
                );
                assert_eq!(json!(note), case[2]);
                assert_eq!(
                    json!(text(1).map(removed_review_conversation_needle)),
                    case[3]
                );
                seen += 1;
                continue;
            }
            other => panic!("{other}"),
        };
        assert_eq!(json!(crc32(&got)), case[2], "{line}\n{got}");
        if case[3].is_string() {
            assert_eq!(json!(got), case[3]);
        }
        seen += 1;
    }
    assert!(seen > 200, "{seen}");
}

#[test]
fn one_deal_is_not_found_in_the_note_of_another() {
    let note = review_removal_note("r", Some("c12"), "case-1", "mod");
    assert!(note.contains(&removed_review_conversation_needle("c12")));
    assert!(!note.contains(&removed_review_conversation_needle("c1")));
}

#[test]
fn the_author_is_told_in_the_words_of_the_contract() {
    let Removed { titles, body } = REMOVED.as_ref().unwrap();
    for words in [
        &titles.review,
        &titles.help_comment,
        &titles.help_post,
        body,
    ] {
        assert!(!words.en.is_empty() && !words.vi.is_empty() && words.en != words.vi);
    }
    assert_eq!(titles.review.get(Locale2::Vi), "Đánh giá của bạn đã bị gỡ");
}

/// The Next app's side of a refresh: it notes what it is told to refresh.
fn next_app() -> (Bridge, Arc<Mutex<Vec<String>>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let told = Arc::new(Mutex::new(Vec::new()));
    let notes = Arc::clone(&told);
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut length, mut line) = (0, String::new());
            while reader.read_line(&mut line).unwrap() > 2 {
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            let list = |name: &str| body[name].as_array().cloned().unwrap_or_default();
            let mut told = notes.lock().unwrap();
            told.extend(
                list("paths")
                    .iter()
                    .map(|path| path.as_str().unwrap().to_owned()),
            );
            told.extend(list("patterns").iter().map(|p| {
                format!(
                    "{}|{}",
                    p["path"].as_str().unwrap(),
                    p["type"].as_str().unwrap()
                )
            }));
            drop(told);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
                .unwrap();
        }
    });
    (Bridge::new(&base, &"s".repeat(64)).unwrap(), told)
}

struct Bench {
    cx: Cx,
    url: String,
    told: Arc<Mutex<Vec<String>>>,
    head: Value,
    start: i64,
    made: Vec<String>,
}

fn person(n: &str) -> String {
    format!("00000000-0000-4000-8000-{n:0>12}")
}

impl Bench {
    /// `GAP_LIB_5_DB="$(fleetdb gap-lib-5)"`: a throwaway database with the site's tables. It is emptied, so one test at a time.
    async fn new() -> Self {
        let url = std::env::var("GAP_LIB_5_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let settings = [
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ];
        let (bridge, told) = next_app();
        let cx = Cx {
            db: Db::connect(&config).await.unwrap(),
            fetch: eno_fetch::Fetch::public().unwrap(),
            bridge,
            storage: None,
            config: Arc::new(Config::new(
                settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
            )),
        };
        let head = CASES.lines().next().unwrap();
        let bench = Self {
            cx,
            url,
            told,
            head: serde_json::from_str(head).unwrap(),
            start: 0,
            made: Vec::new(),
        };
        for sql in bench.head["setup"].as_array().unwrap() {
            bench.run(sql.as_str().unwrap()).await;
        }
        bench
    }

    /// ⛔ Not through [`Db`], whose limits of time are for the site: emptying the tables on a busy computer takes longer.
    async fn run(&self, sql: &str) {
        let mut own = PgConnection::connect(&self.url).await.unwrap();
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::query(sql).execute(&mut own).await.unwrap();
        own.close().await.unwrap();
    }

    /// `@1` is the account 1, `~60` a minute before the case began.
    fn wide(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => {
                let seconds = text.strip_prefix('~').and_then(|n| n.parse::<i64>().ok());
                let account = text.strip_prefix('@').filter(|n| n.parse::<u32>().is_ok());
                match (seconds, account) {
                    (Some(n), _) => {
                        json!(
                            DbTime::from_millis(self.start - n * 1000)
                                .unwrap()
                                .to_string()
                        )
                    }
                    (_, Some(n)) => json!(person(n)),
                    _ => value.clone(),
                }
            }
            Value::Array(items) => items.iter().map(|item| self.wide(item)).collect(),
            Value::Object(fields) => {
                let wide = |(name, value): (&String, &Value)| (name.clone(), self.wide(value));
                Value::Object(fields.iter().map(wide).collect())
            }
            _ => value.clone(),
        }
    }

    async fn fill(&mut self, rows: &Value) {
        self.made.clear();
        self.run(self.head["clear"].as_str().unwrap()).await;
        self.start = DbTime::now().millis();
        for row in rows.as_array().unwrap() {
            let row = match row.as_u64() {
                Some(i) => &self.head["usual"][usize::try_from(i).unwrap()],
                None => row,
            };
            let table = row[0].as_str().unwrap();
            let mut fields = self.head["common"][table].as_object().unwrap().clone();
            if table == "Profile" {
                fields.insert("unsubscribeToken".to_owned(), row[1]["id"].clone());
            }
            fields.extend(row[1].as_object().unwrap().clone());
            let names: Vec<String> = fields.keys().map(|name| format!("\"{name}\"")).collect();
            let names = names.join(",");
            let sql = format!(
                r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(self.wide(&Value::Object(fields)).to_string())
                .execute(self.cx.db.one_write())
                .await
                .unwrap();
        }
    }

    /// The first case the scenario made is `#1`.
    fn named(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for n in 0..100 {
            text = text.replace(&person(&n.to_string()), &format!("@{n}"));
        }
        for (i, id) in self.made.iter().enumerate() {
            text = text.replace(id, &format!("#{}", i + 1));
        }
        text
    }

    fn case(&self, id: &Value) -> String {
        let id = id.as_str().unwrap();
        let made = id
            .strip_prefix('#')
            .map(|n| self.made.get(n.parse::<usize>().unwrap() - 1));
        made.map_or(id, |made| made.map_or("none", String::as_str))
            .to_owned()
    }

    async fn left(&self) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for (table, sql) in self.head["left"].as_object().unwrap() {
            let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
            let rows: Vec<String> = sqlx::query_scalar(sql)
                .fetch_all(&self.cx.db)
                .await
                .unwrap();
            let mut rows: Vec<String> = rows.iter().map(|row| self.named(row)).collect();
            rows.sort_unstable();
            out.push((table.clone(), rows));
        }
        out
    }

    async fn answer(&mut self, op: &str, a: &Value) -> Result<Value, DbError> {
        let text = |name: &str| a[name].as_str();
        Ok(match op {
            "file" => {
                let kind: ContentKind = serde_json::from_value(a["kind"].clone()).unwrap();
                let by = Uuid::parse_str(text("by").unwrap()).unwrap();
                let strikes = i32::try_from(a["strikes"].as_i64().unwrap_or(0)).unwrap();
                let reason = text("reason").unwrap_or("offensive");
                let id = text("id").unwrap();
                let filed =
                    file_content_report(&self.cx, by, strikes, kind, id, reason, text("detail"));
                match filed.await? {
                    ContentReport::Created(id) => {
                        self.made.push(id.clone());
                        json!(["created", id])
                    }
                    ContentReport::Duplicate(id) => json!(["duplicate", id]),
                    ContentReport::Suppressed => json!(["suppressed", null]),
                    ContentReport::NotFound => json!(["not_found", null]),
                    ContentReport::CannotReportSelf => json!(["cannot_report_self", null]),
                }
            }
            "down" => {
                let keep = a["keep"].as_array().into_iter().flatten();
                let keep: Vec<String> = keep.map(|id| self.case(id)).collect();
                let decide = a.get("decide").map(|d| Decision {
                    severity: ReportSeverity::parse(d["severity"].as_str().unwrap()).unwrap(),
                    resolved_by: d["by"].as_str().unwrap(),
                    resolved_at: DbTime::from_millis(self.start - 600_000).unwrap(),
                    decision_note: d.get("note").map(Value::as_str),
                });
                let options = TakeDown {
                    keep_open: &keep,
                    decide,
                };
                let (case, admin) = (self.case(&a["report"]), text("admin").unwrap());
                let done = take_down_reported_content(&self.cx, &case, admin, options).await?;
                json!(done.map(|done| {
                    assert_eq!(done.held, 0);
                    [done.removed, done.decided]
                }))
            }
            "token" => json!(content_case_token(&self.cx.db, &self.case(&a["report"])).await?),
            "trap" => {
                sqlx::query("INSERT INTO gap5_trap VALUES ($1, $2, $3, $4)")
                    .bind(text("tbl"))
                    .bind(text("op"))
                    .bind(self.case(&a["key"]))
                    .bind(text("what"))
                    .execute(self.cx.db.one_write())
                    .await?;
                Value::Null
            }
            "sql" => {
                self.run(text("sql").unwrap()).await;
                Value::Null
            }
            other => panic!("{other}"),
        })
    }

    async fn check(&mut self, line: &str) {
        let case: Value = serde_json::from_str(line).unwrap();
        self.fill(&case[0]).await;
        let before = self.left().await;
        for (call, want) in case[1]
            .as_array()
            .unwrap()
            .iter()
            .zip(case[2].as_array().unwrap())
        {
            self.told.lock().unwrap().clear();
            let args = self.wide(&call[1]);
            let got = self.answer(call[0].as_str().unwrap(), &args).await;
            let got = got.unwrap_or_else(|_| json!({ "error": "db" }));
            let got: Value = serde_json::from_str(&self.named(&got.to_string())).unwrap();
            let mut told = self.told.lock().unwrap().clone();
            told.sort_unstable();
            if let [first, .., last] = told.as_slice()
                && told.len() > 50
            {
                told = vec![told.len().to_string(), first.clone(), last.clone()];
            }
            assert_eq!(json!([got, told]), *want, "{call}\n{line}");
        }
        let mut changes = Map::new();
        for ((table, was), (_, is)) in before.iter().zip(&self.left().await) {
            let fresh: Vec<&String> = is.iter().filter(|row| !was.contains(row)).collect();
            let gone = was.iter().filter(|row| !is.contains(row)).count();
            let mut row = vec![json!(gone)];
            if fresh.len() > 50 {
                row.push(json!(fresh.len()));
            } else {
                row.extend(fresh.iter().map(|row| serde_json::from_str(row).unwrap()));
            }
            if gone > 0 || !fresh.is_empty() {
                changes.insert(table.clone(), Value::Array(row));
            }
        }
        for (table, want) in case[3].as_object().unwrap() {
            let got = changes.remove(table).unwrap_or_default();
            assert_eq!(got, *want, "{table}\n{line}");
        }
        assert!(changes.is_empty(), "{changes:?}\n{line}");
    }
}

const CASES: &str = include_str!("../tests/fixtures/gap-lib-5-cases.jsonl");

/// `GAP_LIB_5_FULL` names the full recording, unpacked.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn cases_as_in_typescript() {
    let mut bench = Bench::new().await;
    let full = std::env::var("GAP_LIB_5_FULL").map(|path| std::fs::read_to_string(path).unwrap());
    let cases = full.as_deref().unwrap_or(CASES);
    let mut seen = 0;
    for line in cases.lines().skip(1) {
        bench.check(line).await;
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
    println!("{seen} cases");

    // Two taps at the same moment make one case, under the lock TypeScript takes.
    bench
        .fill(&json!([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]))
        .await;
    let (review, reporter) = ("cmreview0000001", Uuid::parse_str(&person("5")).unwrap());
    let file = || {
        let kind = ContentKind::Review;
        file_content_report(&bench.cx, reporter, 0, kind, review, "other", None)
    };
    let key = format!("report-content:{reporter}:[[reported review {review}]]");
    let held = bench.cx.db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
                .bind(key)
                .execute(&mut **tx)
                .await?;
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok::<_, DbError>(tokio::time::Instant::now())
        })
    });
    let filed = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let both = tokio::join!(file(), file());
        (both, tokio::time::Instant::now())
    };
    let (held, ((one, two), after)) = tokio::join!(held, filed);
    assert!(after > held.unwrap());
    let ids = [one.unwrap(), two.unwrap()].map(|end| match end {
        ContentReport::Created(id) => (0, id),
        ContentReport::Duplicate(id) => (1, id),
        other => panic!("{other:?}"),
    });
    assert_eq!(ids[0].0 + ids[1].0, 1);
    assert_eq!(ids[0].1, ids[1].1);
    listings_that_wait_are_counted(&mut bench).await;
}

/// The hold of a shop's owner ends with the review, and the listings it took down wait for the identity check (`oracle/held.ts`).
async fn listings_that_wait_are_counted(bench: &mut Bench) {
    let case = include_str!("../tests/fixtures/gap-lib-5-held.json");
    let case: Value = serde_json::from_str(case).unwrap();
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("IDENTITY_GATE_ENFORCED", "1"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    bench.cx.config = Arc::new(Config::new(settings));
    let usual = bench.head["usual"].clone();
    bench.fill(&usual).await;
    for sql in case[0].as_array().unwrap() {
        bench.run(sql.as_str().unwrap()).await;
    }
    let reporter = Uuid::parse_str(&person("5")).unwrap();
    let (kind, review) = (ContentKind::Review, "cmreview0000001");
    let filed = file_content_report(&bench.cx, reporter, 0, kind, review, "offensive", None);
    let ContentReport::Created(report) = filed.await.unwrap() else {
        panic!("no case");
    };
    let options = TakeDown {
        keep_open: &[],
        decide: None,
    };
    let done = take_down_reported_content(&bench.cx, &report, "mod@example.test", options);
    let done = done.await.unwrap().unwrap();
    assert_eq!(json!([done.removed, done.held]), case[1]);
    let left: Value = sqlx::query_scalar(
        r#"SELECT jsonb_agg(jsonb_build_array(id, verified, "identityHold") ORDER BY id) FROM "Listing" WHERE "sellerId" = 's1'"#,
    )
    .fetch_one(&bench.cx.db)
    .await
    .unwrap();
    assert_eq!(left, case[2]);
}
