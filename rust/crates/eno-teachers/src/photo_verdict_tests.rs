#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eno_db::DbConfig;
use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_fetch::storage::Storage;

use super::*;
use crate::photo_check::tests::{Asked, client, says, seat, serve};
use crate::photo_check::{Jpeg, PHOTO_MODEL};

/// What `sharp` made of each file: its size, or nothing. The storage serves a file's name as its content.
struct Replay(HashMap<String, Option<(u32, u32)>>);

impl Pixels for Replay {
    async fn for_check(&self, photo: &[u8]) -> Result<Jpeg, PhotoError> {
        let name = String::from_utf8(photo.to_vec()).unwrap();
        let size = self.0[&name];
        let (width, height) = size.ok_or_else(|| PhotoError::refused("no picture"))?;
        Ok(Jpeg {
            bytes: photo.to_vec(),
            width,
            height,
        })
    }
}

fn person(n: &Value) -> Uuid {
    let n = n.as_u64().unwrap();
    format!("00000000-0000-4000-8000-{n:012}").parse().unwrap()
}

fn reason(v: &Value) -> PhotoReason {
    let both = [PhotoReason::NotPhoto, PhotoReason::NoFace];
    both.into_iter().find(|r| r.as_str() == v).unwrap()
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for statement in sql.as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(statement)).await.unwrap();
    }
}

async fn rows(admin: &mut PgConnection, sql: &'static str) -> Option<Value> {
    let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(admin).await.ok()?;
    rows.iter()
        .map(|row| serde_json::from_str::<Value>(row).ok())
        .collect()
}

const KV: &str = r#"SELECT jsonb_build_array(k.key, CASE jsonb_typeof(k.value) WHEN 'object' THEN k.value - 'at' ELSE k.value END,
           coalesce(CASE jsonb_typeof(k.value) WHEN 'object' THEN k.value->>'at' END ~ '^20..-..-..T..:..:......Z$', false),
           round(extract(epoch FROM k.expires_at - now()) / 120))::text
      FROM kv_store k ORDER BY k.key COLLATE "C""#;
const BELLS: &str = r#"SELECT jsonb_build_array("recipientId", type, title, body, "conversationId", "listingId", read, url IS NULL AND "actorName" IS NULL,
           id ~ '^c[a-z0-9]{24}$' AND abs(extract(epoch FROM "createdAt" - (now() AT TIME ZONE 'utc'))) < 90)::text
      FROM "Notification" ORDER BY "recipientId"::text, "conversationId", "listingId""#;
const AUDIT: &str = "SELECT (to_jsonb(a) - 'id' - 'occurredAt' - 'prevHash' - 'rowHash')::text FROM compliance_audit a ORDER BY id";
const COUNTS: &str = "SELECT jsonb_build_array(name, key, sum(count))::text FROM rl_window GROUP BY name, key ORDER BY name, key";

/// `oracle/photo-db.ts` took the same steps with the TypeScript functions on the same rows, with `sharp` for the pixels. `notify.rs` is in it
/// too. `ENO_TEACHERS_5_DB`: see `message_emails_tests.rs`; not at the same time as that one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_step_by_step() {
    let url = std::env::var("ENO_TEACHERS_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let login = url.replace("//postgres@", "//eno_rust_teachers_5@");
    assert_ne!(login, url);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = include_str!("../tests/fixtures/shared-lib_teachers-5-photo-db.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let first = lines.next().unwrap();
    run(&mut admin, &first["setup"]).await;

    let answers: Arc<Mutex<Vec<Value>>> = Arc::default();
    let models: Arc<Mutex<Vec<&str>>> = Arc::default();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let files = first["files"].clone();
    let (said, seats, seen) = (
        Arc::clone(&answers),
        Arc::clone(&models),
        Arc::clone(&asked),
    );
    let host = serve(move |question: Asked| {
        if question.line.starts_with("post /v1/messages") {
            let names = [PHOTO_MODEL, eno_base::gemini_model::GEMINI_MODEL];
            seats.lock().unwrap().push(names[seat(&question)]);
            let text = said.lock().unwrap().remove(0);
            let (status, body) = says(text.as_str());
            return (0, status, body);
        }
        let header = |name: &str| {
            let mut lines = question.head.lines();
            lines.find_map(|l| l.strip_prefix(name)).unwrap().to_owned()
        };
        let path = question.line.trim_end_matches(" http/1.1").to_owned();
        let line = format!(
            "{path} {} {}",
            header("apikey: "),
            header("authorization: ")
        );
        seen.lock().unwrap().push(line.to_lowercase());
        let name = path.trim_start_matches("get /storage/v1/object/listings/");
        match files[name].as_u64() {
            Some(200) => (0, 200, name.as_bytes().to_vec()),
            status => (
                0,
                u16::try_from(status.unwrap_or(400)).unwrap(),
                b"{}".to_vec(),
            ),
        }
    });
    let ai = client(&host);
    let set = ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), host.clone());
    let cx = Cx {
        db: Db::open(&DbConfig::new(&login).unwrap()).unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: Some(Storage::new(&host, Some(&host), "a-login-for-files").unwrap()),
        config: Arc::new(eno_core::cx::Config::new([set])),
    };
    let pixels = Replay(serde_json::from_value(first["pixels"].clone()).unwrap());
    for budget in first["budgets"].as_array().unwrap() {
        let known = match budget[0].as_str().unwrap() {
            "check" => PhotoBudget::Check,
            "save" => PhotoBudget::Save,
            _ => PhotoBudget::Recheck,
        };
        let (name, a_day) = known.limit();
        assert_eq!(json!([name, a_day]), json!([budget[1], budget[2]]));
    }

    let mut n = 0;
    for line in lines {
        let step = &line["step"];
        *answers.lock().unwrap() = step["answers"].as_array().cloned().unwrap_or_default();
        models.lock().unwrap().clear();
        asked.lock().unwrap().clear();
        let mut got = Value::Null;
        if step["sql"].is_array() {
            run(&mut admin, &step["sql"]).await;
        } else if let Some([teacher, thread, listing]) =
            step["notify"].as_array().map(Vec::as_slice)
        {
            let thread = thread.as_str().unwrap();
            crate::notify::notify_teacher_of_message(
                &cx,
                person(teacher),
                thread,
                listing.as_str(),
            )
            .await;
        } else if let Some([who, url, budget]) = step["verdict"].as_array().map(Vec::as_slice) {
            let budget = match budget.as_str().unwrap() {
                "check" => PhotoBudget::Check,
                "save" => PhotoBudget::Save,
                _ => PhotoBudget::Recheck,
            };
            let url = url.as_str().unwrap().replace("{host}", &host);
            let ai = (step["off"] != true).then_some(&ai);
            let verdict = teacher_photo_verdict(&cx, ai, &pixels, person(who), &url, budget).await;
            got = match verdict {
                Ok(PhotoResult::Off) => json!("off"),
                Ok(PhotoResult::Ok { focus_y: None }) => json!({ "ok": true }),
                Ok(PhotoResult::Ok { focus_y }) => json!({ "ok": true, "focusY": focus_y }),
                Ok(PhotoResult::Refused(why)) => json!({ "ok": false, "reason": why.as_str() }),
                Err(error) => json!(format!("{error} 503")),
            };
        } else if let Some([who, key]) = step["overridden"].as_array().map(Vec::as_slice) {
            let found = photo_overridden(&cx.db, person(who), key.as_str().unwrap()).await;
            got = found.map_or_else(|_| json!("error"), Value::from);
        } else if let Some([who, key, why]) = step["refuse"].as_array().map(Vec::as_slice) {
            record_photo_refusal(&cx.db, person(who), key.as_str().unwrap(), reason(why)).await;
        }
        let js = |v: &Value| js_compat::json::stringify(v).unwrap();
        assert_eq!(js(&got), js(&line["got"]), "{step}");
        assert_eq!(crate::notify::tests::pushed(), line["pushes"], "{step}");
        assert_eq!(json!(*models.lock().unwrap()), line["models"], "{step}");
        let want = line["asked"].to_string().to_lowercase();
        assert_eq!(json!(*asked.lock().unwrap()).to_string(), want, "{step}");
        if step["verdict"].is_array() || step["refuse"].is_array() {
            assert_eq!(json!(rows(&mut admin, KV).await), line["kv"], "{step}");
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
    let end = &first["end"];
    assert_eq!(rows(&mut admin, BELLS).await.unwrap(), end["bells"]);
    assert_eq!(rows(&mut admin, AUDIT).await.unwrap(), end["audit"]);
    assert_eq!(rows(&mut admin, COUNTS).await.unwrap(), end["counts"]);
}

#[test]
fn the_words_of_the_error_and_of_the_cache() {
    let error = PhotoCheckUnavailable { why: "budget" };
    assert_eq!(error.to_string(), "photo_check_unavailable:budget");
    let gone = PhotoError::Unavailable("no free place".to_owned());
    assert_eq!(not_drawn(&gone), "photo_process");
    assert_eq!(not_drawn(&PhotoError::refused("no picture")), "decode");
    assert_eq!(cache_key("a/x.webp"), "teacher-photo:v1:a/x.webp");
}
