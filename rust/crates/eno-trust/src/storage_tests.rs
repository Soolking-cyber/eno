//! The tombstones, the purge and the owners of videos, on a throwaway database, against what `oracle/trust.ts` recorded:
//! `CORE6_DB="$(fleetdb shared-lib_core-6)"`. The tables are emptied.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::storage_purge::{is_still_referenced, purge_storage_objects};
use crate::video_owner::{record_video_owner, video_owner};

/// The storage of the recording. Here it is the stand-in server, which answers visitors as well.
const HOST: &str = "https://files.example";

#[test]
fn a_reason_is_stored_as_it_is_sent() {
    for reason in [
        TombstoneReason::AccountDeleted,
        TombstoneReason::VisaUploadIntent,
        TombstoneReason::DeadStock,
        TombstoneReason::TeacherCvPending,
        TombstoneReason::ListingImageRehostPending,
        TombstoneReason::EvidenceUploadPending,
    ] {
        assert_eq!(json!(reason), reason.as_str());
    }
}

/// What the storage server says to the deletion of one file, one answer a call; the last one stays.
type Answers = Arc<Mutex<HashMap<String, Vec<Value>>>>;

/// What the real server answers to a purge: `DELETE /object/<bucket>` with the names, `GET /object/public/<bucket>/<name>` of a visitor, and
/// `GET /object/info/<bucket>/<name>` with the login, which a purge must not believe. `403`: the login sees the file and may not delete it.
/// `"hidden"`: it may do neither. `"gateway"` and `"no bucket"`: nothing was deleted, and the visitor gets a 404 that is not about the file.
async fn serve(mut stream: TcpStream, answers: Answers) {
    let mut request = Vec::new();
    let (head, body) = loop {
        let mut some = [0; 4096];
        let n = stream.read(&mut some).await.unwrap();
        if n == 0 {
            return;
        }
        request.extend_from_slice(&some[..n]);
        let text = String::from_utf8_lossy(&request).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let length = head.lines().find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")?
                .trim()
                .parse()
                .ok()
        });
        if body.len() >= length.unwrap_or(0) {
            break (head.to_owned(), body.to_owned());
        }
    };
    let path = head.split(' ').nth(1).unwrap();
    let visitor = path.strip_prefix("/storage/v1/object/public/");
    let head_words = head.to_ascii_lowercase();
    if visitor.is_some() {
        let login = head_words.contains("\r\nauthorization:") || head_words.contains("\r\napikey:");
        assert!(!login, "{head}");
    } else {
        assert!(head_words.contains("bearer login"), "{head}");
    }
    let missing =
        json!({ "statusCode": "404", "error": "not_found", "message": "Object not found" });
    let state = |key: &str| {
        let answers = answers.lock().unwrap();
        answers.get(key).map_or(Value::Null, |a| a[0].clone())
    };
    let (status, answer) = if let Some(address) = visitor {
        let (key, fresh) = address.split_once('?').unwrap();
        assert!(fresh.starts_with("gone="), "{head}");
        match state(key) {
            state if state == 403 || state == "hidden" => (200, json!("the file")),
            state if state == "gateway" => (404, json!("not found")),
            state if state == "no bucket" => (
                400,
                json!({ "statusCode": "404", "error": "Bucket not found", "message": "Bucket not found" }),
            ),
            _ => (400, missing),
        }
    } else if let Some(key) = path.strip_prefix("/storage/v1/object/info/") {
        if state(key) == 403 {
            (200, json!({ "name": key }))
        } else {
            (400, missing)
        }
    } else {
        assert!(head.starts_with("DELETE "), "{head}");
        let bucket = path.strip_prefix("/storage/v1/object/").unwrap();
        let body: Value = serde_json::from_str(&body).unwrap();
        let name = body["prefixes"][0].as_str().unwrap();
        assert_eq!(body["prefixes"].as_array().unwrap().len(), 1);
        let answer = {
            let mut answers = answers.lock().unwrap();
            match answers.get_mut(&format!("{bucket}/{name}")) {
                None => json!(200),
                Some(left) if left.len() > 1 => left.remove(0),
                Some(left) => left[0].clone(),
            }
        };
        match answer.as_u64() {
            Some(200) => (200, json!([{ "name": name }])),
            // Of a file that is not there, or that this login may not delete, the server says only that it deleted nothing.
            Some(404 | 403) => (200, json!([])),
            Some(status) => (status, json!({ "message": "no" })),
            None if answer == "hidden" || answer == "gateway" || answer == "no bucket" => {
                (200, json!([]))
            }
            None if answer == "hang" => {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                return;
            }
            None => return,
        }
    };
    let body = answer.to_string();
    let reply = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    // The caller may have given up.
    let _ = stream.write_all(reply.as_bytes()).await;
}

async fn server(answers: Answers) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, Arc::clone(&answers)));
        }
    });
    url
}

fn database() -> String {
    let url = std::env::var("CORE6_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

fn context(url: &str, host: &str, visitors: &str, storage: Option<Storage>) -> Cx {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let host = ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), host.to_owned());
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::inside(eno_fetch::HangUp::Fails, &[visitors]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage,
        config: Arc::new(Config::new([host])),
    }
}

async fn run(admin: &mut PgConnection, statements: &Value) {
    for sql in statements.as_array().unwrap() {
        let sql = sql.as_str().unwrap().to_owned();
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

type Row = (String, String, String, DbTime, i32, Option<String>);

async fn write(cx: &Cx, step: &Value) -> f64 {
    let (own, step) = (cx.clone(), step.clone());
    cx.db
        .transaction(move |tx| {
            Box::pin(async move {
                let refs: Vec<TombstoneRef> = serde_json::from_value(step[1].clone()).unwrap();
                let reason: TombstoneReason = serde_json::from_value(step[2].clone()).unwrap();
                let now = DbTime::from_millis(step[3].as_i64().unwrap()).unwrap();
                write_tombstones(&own, tx, &refs, &reason, now, &step[4]).await
            })
        })
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_files_go_as_in_typescript() {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let answers = Answers::default();
    let inside = server(Arc::clone(&answers)).await;
    let storage = Storage::new(&inside, Some(&inside), "login").unwrap();
    let cx = context(&url, &inside, &inside, Some(storage.clone()));
    run(
        &mut admin,
        &json!([r#"TRUNCATE "StorageTombstone", kv_store"#]),
    )
    .await;
    let mut seen: HashMap<String, usize> = HashMap::new();
    for line in include_str!("../tests/fixtures/shared-lib_core-6-storage.jsonl").lines() {
        let line = &line.replace(HOST, &inside);
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = case[0].as_str().unwrap();
        *seen.entry(kind.to_owned()).or_default() += 1;
        match kind {
            "tomb" => {
                let step = &case[1];
                let count = match step[0].as_str().unwrap() {
                    "sql" => {
                        run(&mut admin, &json!([step[1]])).await;
                        None
                    }
                    "clear" => {
                        let refs: Vec<TombstoneRef> =
                            serde_json::from_value(step[1].clone()).unwrap();
                        Some(clear_tombstones(&cx, &refs).await.unwrap())
                    }
                    _ => Some(write(&cx, step).await),
                };
                assert_eq!(count, case[2].as_f64(), "{line}");
                let mut rows: Vec<Row> = sqlx::query_as(
                    r#"SELECT bucket, path, reason, "notBefore", attempts, "lastError" FROM "StorageTombstone""#,
                )
                .fetch_all(&mut admin)
                .await
                .unwrap();
                assert_eq!(
                    rows.len(),
                    usize::try_from(case[4].as_u64().unwrap()).unwrap(),
                    "{line}"
                );
                rows.retain(|row| !row.1.starts_with("m/"));
                let plain = |r: Row| json!([r.0, r.1, r.2, r.3.millis(), r.4, r.5]).to_string();
                let mut got: Vec<String> = rows.into_iter().map(plain).collect();
                let mut want: Vec<String> = case[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(Value::to_string)
                    .collect();
                got.sort();
                want.sort();
                assert_eq!(got, want, "{line}");
            }
            "owners" => {
                for pair in case[1].as_array().unwrap() {
                    let [path, owner] = [&pair[0], &pair[1]].map(|v| v.as_str().unwrap());
                    record_video_owner(&cx, path, owner).await.unwrap();
                }
                run(
                    &mut admin,
                    &json!([
                        "SELECT kv_set('vown:num', '5'::jsonb, 100, false)",
                        "SELECT kv_set('vown:obj', '{\"a\":1}'::jsonb, 100, false)",
                        "SELECT kv_set('vown:nul', 'null'::jsonb, 100, false)"
                    ]),
                )
                .await;
                for pair in case[2].as_array().unwrap() {
                    let owner = video_owner(&cx, pair[0].as_str().unwrap()).await.unwrap();
                    assert_eq!(json!(owner), pair[1], "{pair}");
                }
                let two_days: bool = sqlx::query_scalar(
                    "SELECT expires_at BETWEEN now() + interval '47 hours 59 minutes' AND now() + interval '48 hours'
                       FROM kv_store WHERE key LIKE '%vown:1-a.mp4'",
                )
                .fetch_one(&mut admin)
                .await
                .unwrap();
                assert!(two_days);
            }
            "setup" => run(&mut admin, &case[1]).await,
            "ref" => {
                let held = is_still_referenced(&cx, case[1].as_str().unwrap())
                    .await
                    .unwrap();
                assert_eq!(held, case[2], "{line}");
            }
            "purge" => {
                *answers.lock().unwrap() = serde_json::from_value(case[2].clone()).unwrap();
                run(&mut admin, &case[3]).await;
                let urls: Vec<String> = serde_json::from_value(case[1].clone()).unwrap();
                let got = purge_storage_objects(&cx, &urls).await.unwrap();
                run(&mut admin, &case[4]).await;
                assert_eq!(got.to_string(), case[5].to_string(), "{line}");
            }
            _ => {
                let host = case[1].as_str().unwrap_or_default();
                let storage = storage.clone();
                let bare = context(&url, host, &inside, host.is_empty().then_some(storage));
                let urls: Vec<String> = serde_json::from_value(case[2].clone()).unwrap();
                let got = purge_storage_objects(&bare, &urls).await.unwrap();
                assert_eq!(got.to_string(), case[3].to_string(), "{line}");
            }
        }
    }
    assert!(seen["tomb"] > 20 && seen["ref"] > 25 && seen["purge"] == 7 && seen["bare"] == 2);

    // Only in Rust, whose login is a restricted one: a file is gone when no visitor can see it, whatever the login is told.
    let states = json!({ "hidden": ["hidden"], "gateway": ["gateway"], "bucket": ["no bucket"], "gone": [404] });
    let states = states.as_object().unwrap().iter();
    *answers.lock().unwrap() = states
        .map(|(name, a)| {
            let a = a.as_array().unwrap().clone();
            (format!("listings/{name}.webp"), a)
        })
        .collect();
    let urls = ["hidden", "gateway", "bucket", "gone"]
        .map(|name| format!("{inside}/storage/v1/object/public/listings/{name}.webp"));
    let got = purge_storage_objects(&cx, &urls).await.unwrap();
    let want = json!({
        "deleted": 1, "kept": 0, "foreign": 0, "failed": 3,
        "residue": ["delete-failed:listings/hidden.webp", "delete-failed:listings/gateway.webp", "delete-failed:listings/bucket.webp"],
        "settled": [{ "bucket": "listings", "path": "gone.webp" }],
    });
    assert_eq!(got, want);

    // A failure of the store is logged and is no owner.
    run(
        &mut admin,
        &json!(["ALTER TABLE kv_store RENAME TO unit_6"]),
    )
    .await;
    let nobody = video_owner(&cx, "1-a.mp4").await;
    let written = record_video_owner(&cx, "x", "y").await;
    run(
        &mut admin,
        &json!(["ALTER TABLE unit_6 RENAME TO kv_store"]),
    )
    .await;
    assert!(nobody.unwrap().is_none() && written.is_ok());
}
