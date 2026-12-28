//! Every call on the rows, with the answer and with what is left, of `w/shared-lib_core-2/oracle/bv.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

use super::*;

fn database() -> String {
    let url = std::env::var("SHARED_LIB_CORE_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// Stands in for Resend and for the storage: keeps what was asked, as `(path, body)`.
#[derive(Clone, Default)]
struct World {
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    storage_fails: Arc<Mutex<bool>>,
}

impl World {
    async fn open(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let world = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let world = world.clone();
                tokio::spawn(async move { world.answer(BufReader::new(stream)).await });
            }
        });
        url
    }

    async fn answer(&self, mut stream: BufReader<tokio::net::TcpStream>) {
        let (mut path, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) < 3 {
                break;
            }
            if path.is_empty() {
                path = line.split(' ').nth(1).unwrap().to_owned();
            }
            if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = size.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        let body = serde_json::from_slice(&body).unwrap_or_default();
        let fails = path.starts_with("/storage") && *self.storage_fails.lock().unwrap();
        let (status, answer) = match path.starts_with("/storage") {
            true if fails => (500, r#"{"message":"down"}"#),
            true => (200, "[]"),
            false => (200, r#"{"id":"1"}"#),
        };
        self.asked.lock().unwrap().push((path, body));
        let size = answer.len();
        let answer = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{answer}"
        );
        stream.write_all(answer.as_bytes()).await.unwrap();
    }

    /// The bodies of the questions to one of the two, in the order they came.
    fn heard(&self, storage: bool) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let of = asked
            .iter()
            .filter(|(path, _)| path.starts_with("/storage") == storage);
        of.map(|(_, body)| body.clone()).collect()
    }
}

async fn service(database: &str, world: &str, env: &Value) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let own = env.as_object().into_iter().flatten();
    let own = own.map(|(name, value)| (name.clone(), text(value)));
    let mail = [
        ("RESEND_API_KEY".to_owned(), "re_test".to_owned()),
        ("RESEND_BASE_URL".to_owned(), world.to_owned()),
    ];
    Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[world]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: Some(
            Storage::new("https://files.example.test", Some(world), "files-only").unwrap(),
        ),
        config: Arc::new(Config::new(own.chain(mail))),
    }
}

/// `{ ok: … }` or `{ threw: true }`, as the recording has it.
async fn call(cx: &Cx, name: &str, args: &Value) -> Value {
    let text = |at: usize| args[at].as_str().unwrap_or_default();
    let verdict = |refused: Option<&str>| {
        refused.map_or_else(
            || json!({ "ok": true }),
            |error| json!({ "ok": false, "error": error }),
        )
    };
    let db = &cx.db;
    let got: Result<Value, Error> = match name {
        "view" => own_verification_view(db, text(0)).await.map(|v| json!(v)),
        "load" => load_own_verification(db, text(0)).await.map(|case| {
            case.map_or(Value::Null, |c| {
                json!({ "id": c.id, "version": c.version, "status": c.status, "documents": c.documents,
                        "submittedAt": c.submitted_at, "reviewedAt": c.reviewed_at, "note": c.note })
            })
        }),
        "draft" => get_or_create_draft(db, text(0)).await.map(|draft| {
            draft.map_or(Value::Null, |(id, documents)| {
                let id = if id.len() == 25 { "new" } else { &id };
                json!({ "id": id, "documents": documents })
            })
        }),
        "append" => {
            let doc = serde_json::from_value(args[1].clone()).unwrap();
            append_verification_doc(db, text(0), doc).await.map(Value::from)
        }
        "has" => case_has_document(db, text(0), text(1)).await.map(Value::from),
        "submit" => submit_verification(cx, text(0), text(1))
            .await
            .map(|done| verdict(done.err().map(SubmitError::as_str))),
        "approve" => approve_verification(cx, text(0), text(1))
            .await
            .map(|done| verdict(done.err().map(ReviewError::as_str))),
        "reject" => reject_verification(cx, text(0), text(1), text(2))
            .await
            .map(|done| verdict(done.err().map(ReviewError::as_str))),
        "sweep" => {
            #[allow(clippy::cast_possible_truncation)]
            let now = DbTime::from_millis(js_compat::date::parse(text(0)).unwrap() as i64).unwrap();
            let limit = args[1].as_i64().unwrap_or(RETENTION_BATCH);
            sweep_verification_retention(cx, now, limit).await.map(|sweep| json!(sweep))
        }
        other => panic!("{other}"),
    };
    got.map_or_else(|_| json!({ "threw": true }), |ok| json!({ "ok": ok }))
}

fn sha256(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// `SHARED_LIB_CORE_2_DB="$(fleetdb shared-lib_core-2)"`; its tables are emptied. `SHARED_LIB_CORE_2` names a folder with the unpacked
/// `oracle/full/*.gz`, to run them all.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    let database = database();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let kept = [
        include_str!("../tests/fixtures/shared-lib_core-2-own.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-2-submit.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-2-review.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-2-sweep.jsonl"),
    ];
    let files = std::env::var("SHARED_LIB_CORE_2").map_or_else(
        |_| kept.map(str::to_owned).to_vec(),
        |folder| vec![std::fs::read_to_string(format!("{folder}/cases.jsonl")).unwrap()],
    );
    let (mut cases, mut mails) = (0, 0);
    for file in files {
        let mut lines = file
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let left_sql = lines.next().unwrap().as_str().unwrap().to_owned();
        for line in lines {
            let (case, told) = (&line[0], &line[3]);
            let name = format!("{} {}", case["call"], case["name"]);
            let empty = r#"TRUNCATE "SellerVerification", "Seller", "Profile", "Notification", identity_verifications CASCADE"#;
            run(&mut admin, &json!([empty])).await;
            run(&mut admin, &case["sql"]).await;
            let world = World::default();
            *world.storage_fails.lock().unwrap() = case["storage"] == "fails";
            let address = world.open().await;
            let cx = service(&database, &address, &case["env"]).await;
            let args = &case["args"];
            let got = call(&cx, case["call"].as_str().unwrap(), args).await;
            assert_eq!(got, line[1], "{name}");

            if let Some(pushed) = told["pushed"].get(0) {
                let (outcome, note) = match case["call"].as_str() {
                    Some("approve") => (VerificationOutcome::Approved, None),
                    _ => (VerificationOutcome::Rejected, args[2].as_str()),
                };
                let notice = Notice::of(&cx, "s1", outcome, note).await.unwrap().unwrap();
                let PushText::Plain(title) = notice.push.title else {
                    panic!("{name}")
                };
                let Some(PushText::Plain(body)) = notice.push.body else {
                    panic!("{name}")
                };
                let push = json!([notice.owner, { "title": title, "body": body, "url": notice.push.url, "tag": notice.push.tag }]);
                assert_eq!(push, *pushed, "{name}");
            }
            // Waits for the mail.
            assert!(cx.db.shutdown(Duration::from_secs(20)).await, "{name}");
            let mailed = world.heard(false).into_iter().map(|mail| {
                let to = mail["to"].get(0).unwrap_or(&mail["to"]).clone();
                let html = sha256(mail["html"].as_str().unwrap());
                json!({ "to": to, "subject": mail["subject"], "html": html, "text": mail["text"] })
            });
            let mailed: Vec<Value> = mailed.collect();
            assert_eq!(json!(mailed), told["mailed"], "{name}");
            let removed = world.heard(true).into_iter();
            let removed: Vec<Value> = removed.map(|asked| asked["prefixes"].clone()).collect();
            assert_eq!(json!(removed), told["removed"], "{name}");

            run(&mut admin, &case["undo"]).await;
            let left: String = sqlx::query_scalar(AssertSqlSafe(left_sql.clone()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            let mut left: Value = serde_json::from_str(&left).unwrap();
            if left["cases"].as_array().unwrap().len() > 100 {
                let all: String = sqlx::query_scalar(
                    r#"SELECT string_agg(concat_ws('|', id, status, documents::text, "retentionUntil"::text), E'\n' ORDER BY id COLLATE "C")
                       FROM "SellerVerification""#,
                )
                .fetch_one(&mut admin)
                .await
                .unwrap();
                left["cases"] = sha256(&all).into();
            }
            assert_eq!(left, line[2], "{name}");
            cases += 1;
            mails += mailed.len();
        }
    }
    println!("{cases} cases, {mails} mails");
    assert!(cases > 100 && mails > 10);
}

/// `race.probe.test.ts`: uploads at the same moment lose no paper, and none gets into a case that is handed in.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn papers_added_at_once_are_all_kept() {
    let database = database();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let setup = json!([
        r#"TRUNCATE "SellerVerification", "Seller", "Profile" CASCADE"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('s1', 'S')"#,
        r#"INSERT INTO "SellerVerification" (id, "sellerId", "updatedAt") VALUES ('v1', 's1', '2026-01-01')"#
    ]);
    run(&mut admin, &setup).await;
    let cx = service(&database, "http://127.0.0.1:1", &Value::Null).await;
    let add = |at: usize| {
        let doc = json!({ "kind": "bank", "path": format!("p/{at}"), "mime": "image/png", "sha256": "", "uploadedAt": "" });
        append_verification_doc(&cx.db, "v1", serde_json::from_value(doc).unwrap())
    };
    let added = tokio::join!(add(0), add(1), add(2), add(3), add(4), add(5));
    let added = [added.0, added.1, added.2, added.3, added.4, added.5];
    assert!(added.into_iter().all(|added| added.unwrap()));
    for at in 0..6 {
        assert!(
            case_has_document(&cx.db, "v1", &format!("p/{at}"))
                .await
                .unwrap()
        );
    }
}

/// `retention.test.ts`: without a login for files nothing is forgotten; a service that stops leaves the rest for the next run.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn papers_that_cannot_be_deleted_are_not_forgotten() {
    let database = database();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let setup = json!([
        r#"TRUNCATE "SellerVerification", "Seller", "Profile" CASCADE"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('s1', 'S')"#,
        r#"INSERT INTO "SellerVerification" (id, "sellerId", status, documents, "retentionUntil", "updatedAt") VALUES
           ('v1', 's1', 'approved', '[{"kind":"bank","path":"p/1","mime":"image/png"}]', '2026-01-01', '2026-01-01')"#
    ]);
    run(&mut admin, &setup).await;
    let mut cx = service(&database, "http://127.0.0.1:1", &Value::Null).await;
    cx.storage = None;
    let now = DbTime::from_millis(1_790_000_000_000).unwrap();
    cx.db.stop_jobs();
    let sweep = sweep_verification_retention(&cx, now, 200).await.unwrap();
    assert_eq!((sweep.swept, sweep.failed, sweep.remaining), (0, 0, 1));
    let cx = Cx {
        storage: None,
        ..service(&database, "http://127.0.0.1:1", &Value::Null).await
    };
    let sweep = sweep_verification_retention(&cx, now, 200).await.unwrap();
    assert_eq!((sweep.swept, sweep.failed, sweep.remaining), (0, 1, 0));
    assert!(case_has_document(&cx.db, "v1", "p/1").await.unwrap());
}

#[test]
fn the_words_of_the_answers() {
    let sweep = RetentionSweep {
        skipped_non_terminal: 3,
        ..RetentionSweep::default()
    };
    assert_eq!(
        serde_json::to_string(&sweep).unwrap(),
        r#"{"swept":0,"failed":0,"malformed":0,"skippedNonTerminal":3,"remaining":0}"#
    );
    let own = OwnCase {
        id: "v1".to_owned(),
        version: 1,
        status: "rejected".to_owned(),
        documents: Vec::new(),
        submitted_at: None,
        reviewed_at: None,
        note: Some("a tax code".to_owned()),
    };
    assert!(!format!("{own:?}").contains("tax"));
}
