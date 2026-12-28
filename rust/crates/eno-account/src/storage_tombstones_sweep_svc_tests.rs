//! Expected values from `oracle/record.ts`: the TypeScript on a throwaway database, with supabase-js asking a stand-in for the storage.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const RUNS: [&str; 2] = [
    include_str!("../tests/fixtures/area-cron-storage-tombstones-1-db-1.jsonl"),
    include_str!("../tests/fixtures/area-cron-storage-tombstones-1-db-2.jsonl"),
];
/// The slashes at its end go, as in TypeScript.
const HOST: &str = "https://files.example.test";
/// Nothing listens here.
pub(crate) const NOWHERE: &str = "http://127.0.0.1:9";

pub(crate) fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

/// `files`: where the storage listens; without it there is no login.
pub(crate) fn cx(database: &str, files: Option<&str>, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let storage = files.map(|files| Storage::new(HOST, Some(files), "files-only").unwrap());
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage,
        config: Arc::new(Config::new(settings)),
    }
}

/// The tests share one database: one after the other.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `ENO_TOMBSTONES_DB="$(fleetdb …)"`; its tables are emptied.
pub(crate) struct Throwaway {
    pub url: String,
    pub admin: PgConnection,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl Throwaway {
    pub async fn open() -> Self {
        let url = std::env::var("ENO_TOMBSTONES_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let turn = TURN.lock().await;
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let clear = lines(RUNS[0]).next().unwrap()["clear"].clone();
        run(&mut admin, clear.as_str().unwrap()).await;
        Self {
            url,
            admin,
            _turn: turn,
        }
    }

    pub async fn json(&mut self, sql: &str) -> Value {
        let text: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        text.map_or(Value::Null, |text| serde_json::from_str(&text).unwrap())
    }

    /// One row per name in `teacher-cvs`, all due, in this order.
    pub async fn queue(&mut self, paths: &[&str]) {
        for (at, path) in paths.iter().enumerate() {
            let sql = format!(
                r#"insert into "StorageTombstone" (id, bucket, path, reason, "notBefore")
                   values ('{path}', 'teacher-cvs', '{path}', 'account_deleted', timestamp '2026-01-01' + {at} * interval '1 second')"#
            );
            run(&mut self.admin, &sql).await;
        }
    }

    pub async fn paths(&mut self) -> Value {
        self.json(r#"select json_agg(path order by path)::text from "StorageTombstone""#)
            .await
    }
}

pub(crate) async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.replace("{HOST}", HOST));
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

/// Stands in for the storage and keeps what it was asked.
#[derive(Clone, Default)]
pub(crate) struct Files {
    pub asked: Arc<Mutex<Vec<Value>>>,
    /// Status and body of a delete; without it, the names it was asked to delete.
    pub answer: Option<(u64, String)>,
    /// Whether a file can still be read. The questions are not in `asked`.
    pub there: bool,
    /// Run on the database at the first request, the second …
    pub on_delete: Arc<Mutex<VecDeque<String>>>,
    pub database: String,
    pub slow: Duration,
}

impl Files {
    pub async fn open(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let files = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                files.answer(BufReader::new(stream)).await;
            }
        });
        url
    }

    pub fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }

    async fn answer(&self, mut stream: BufReader<TcpStream>) {
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) < 3 {
                break;
            }
            head.push(line.trim_end().to_owned());
        }
        let header = |name: &str| {
            head.iter().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case(name).then(|| value.trim())
            })
        };
        if head[0].starts_with("GET ") {
            let public = head[0].starts_with("GET /storage/v1/object/public/");
            // A public file is asked for as a visitor.
            assert_eq!(header("apikey").is_none(), public);
            let (status, answer) = if self.there {
                (200, "{}")
            } else {
                let missing =
                    r#"{"statusCode":"404","error":"not_found","message":"Object not found"}"#;
                (400, missing)
            };
            return Self::send(stream, status, answer).await;
        }
        assert_eq!(header("apikey"), Some("files-only"));
        assert_eq!(header("authorization"), Some("Bearer files-only"));
        assert_eq!(header("content-type"), Some("application/json"));
        let mut body = vec![0; header("content-length").unwrap().parse().unwrap()];
        stream.read_exact(&mut body).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let first = head[0].strip_suffix(" HTTP/1.1").unwrap();
        let names: Vec<Value> = body["prefixes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| json!({ "name": name }))
            .collect();
        let names = Value::from(names).to_string();
        self.asked.lock().unwrap().push(json!([first, body]));
        let sql = self.on_delete.lock().unwrap().pop_front();
        if let Some(sql) = sql {
            let mut admin = PgConnection::connect(&self.database).await.unwrap();
            run(&mut admin, &sql).await;
        }
        tokio::time::sleep(self.slow).await;
        let (status, answer) = self.answer.clone().unwrap_or((200, names));
        Self::send(stream, status, &answer).await;
    }

    async fn send(mut stream: BufReader<TcpStream>, status: u64, answer: &str) {
        let size = answer.len();
        let answer = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{answer}"
        );
        let _ = stream.write_all(answer.as_bytes()).await;
    }
}

/// What the recording keeps of the requests of a case with many rows.
fn some_of(asked: Vec<Value>) -> Vec<Value> {
    let mut some = vec![asked.len().into()];
    some.extend(asked.iter().take(2).cloned());
    some.extend(asked.last().cloned());
    some
}

/// Where the storage's answer has no words of its own, only the prefix is the contract.
fn only_prefixes(left: &mut Value) {
    for row in left.as_array_mut().unwrap() {
        let error = row[4].as_str().unwrap();
        let (prefix, _) = error.split_once(": ").unwrap();
        row[4] = prefix.into();
    }
}

async fn replay(db: &mut Throwaway, case: &Value, left: &str) {
    let name = &case["name"];
    let files = Files {
        answer: case["answer"].as_object().map(|answer| {
            let body = answer["body"].as_str().unwrap().to_owned();
            (answer["status"].as_u64().unwrap(), body)
        }),
        on_delete: Arc::new(Mutex::new(
            case["onDelete"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|sql| sql.as_str().unwrap().to_owned())
                .collect(),
        )),
        database: db.url.clone(),
        ..Files::default()
    };
    let settings = [("NEXT_PUBLIC_SUPABASE_URL", "https://files.example.test//")];
    let recorded = case["runs"].as_array().unwrap();
    for (at, recording) in recorded.iter().enumerate() {
        // A second run finds the storage well again.
        let files = Files {
            answer: files.answer.clone().filter(|_| at == 0),
            asked: Arc::default(),
            ..files.clone()
        };
        let cx = cx(&db.url, Some(&files.open().await), &settings);
        let mut holder = PgConnection::connect(&db.url).await.unwrap();
        if let Some(lock) = case["lock"].as_str() {
            run(&mut holder, "begin").await;
            run(&mut holder, lock).await;
        }
        let now = DbTime::from_millis(recording["now"].as_i64().unwrap()).unwrap();
        let result = match sweep_tombstones(&cx, now).await {
            Ok(sweep) => serde_json::to_value(sweep).unwrap(),
            Err(_) => "throws".into(),
        };
        if case["lock"].is_string() {
            run(&mut holder, "rollback").await;
        }
        if let Some(undo) = case["undo"].as_str() {
            run(&mut db.admin, undo).await;
        }
        assert_eq!(result, recording["result"], "{name}");
        let asked = if case["many"] == true {
            some_of(files.asked())
        } else {
            files.asked()
        };
        assert_eq!(Value::from(asked), recording["requests"], "{name}");
        let (mut rows, mut expected) = (db.json(left).await, recording["left"].clone());
        if case["rest"] == "prefix" {
            only_prefixes(&mut rows);
            only_prefixes(&mut expected);
        }
        assert_eq!(rows, expected, "{name}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_asks_and_leaves_what_typescript_does() {
    let mut db = Throwaway::open().await;
    let (mut sweeps, mut statuses) = (0, 0);
    for file in RUNS {
        let mut cases = lines(file);
        let sql = cases.next().unwrap();
        for case in cases {
            run(&mut db.admin, sql["clear"].as_str().unwrap()).await;
            for sql in case["sql"].as_array().unwrap() {
                run(&mut db.admin, sql.as_str().unwrap()).await;
            }
            if case["runs"].is_array() {
                let left = if case["many"] == true {
                    "leftMany"
                } else {
                    "left"
                };
                replay(&mut db, &case, sql[left].as_str().unwrap()).await;
                sweeps += 1;
                continue;
            }
            let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
            let status = tombstone_status(&cx(&db.url, None, &[]), now).await;
            let status = status.map_or("throws".to_owned(), |s| json::stringify(&s).unwrap());
            if let Some(undo) = case["undo"].as_str() {
                run(&mut db.admin, undo).await;
            }
            assert_eq!(status, case["status"].as_str().unwrap(), "{}", case["name"]);
            statuses += 1;
        }
    }
    assert_eq!((sweeps, statuses), (49, 4));
}

/// TypeScript leaves the order of these to the database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_due_at_one_moment_go_by_id() {
    let mut db = Throwaway::open().await;
    db.queue(&["c", "a", "b"]).await;
    let same = r#"update "StorageTombstone" set "notBefore" = '2026-01-01'"#;
    run(&mut db.admin, same).await;
    let files = Files::default();
    let cx = cx(&db.url, Some(&files.open().await), &[]);
    let sweep = sweep_tombstones(&cx, DbTime::now()).await.unwrap();
    assert_eq!(sweep.removed, 3);
    let names: Vec<_> = files
        .asked()
        .iter()
        .map(|asked| asked[1]["prefixes"][0].clone())
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
}

/// Then the row stays.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_file_the_storage_did_not_delete_keeps_its_row() {
    let mut db = Throwaway::open().await;
    for there in [true, false] {
        run(&mut db.admin, r#"delete from "StorageTombstone""#).await;
        db.queue(&["a"]).await;
        let public = r#"insert into "StorageTombstone" (id, bucket, path, reason, "notBefore") values ('b', 'listings', 'b.webp', 'x', '2026-01-02')"#;
        run(&mut db.admin, public).await;
        let files = Files {
            answer: Some((200, "[]".to_owned())),
            there,
            ..Files::default()
        };
        let at = files.open().await;
        let mut cx = cx(&db.url, Some(&at), &[("NEXT_PUBLIC_SUPABASE_URL", &at)]);
        cx.fetch = Fetch::inside(HangUp::Fails, &[&at]).unwrap();
        let sweep = sweep_tombstones(&cx, DbTime::now()).await.unwrap();
        assert_eq!(files.asked().len(), 2);
        let kept = if there { 2 } else { 0 };
        assert_eq!((sweep.removed, sweep.failed), (2 - kept, kept), "{sweep:?}");
        let errors = r#"select json_agg(distinct "lastError")::text from "StorageTombstone""#;
        let said = json!(["storage_remove_failed: the file is still there"]);
        assert_eq!(
            db.json(errors).await,
            if there { said } else { Value::Null }
        );
    }
}

/// Neither an address nor a login: nothing public is judged, nothing at all is deleted, and every row stays.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_a_storage_every_row_stays() {
    let mut db = Throwaway::open().await;
    db.queue(&["a"]).await;
    let public = r#"insert into "StorageTombstone" (id, bucket, path, reason, "notBefore") values ('b', 'listings', 'b.webp', 'x', '2026-01-02')"#;
    run(&mut db.admin, public).await;
    let sweep = sweep_tombstones(&cx(&db.url, None, &[]), DbTime::now()).await;
    assert_eq!(
        sweep.unwrap(),
        TombstoneSweep {
            failed: 2,
            queued: 2,
            ..TombstoneSweep::default()
        }
    );
    let errors = r#"select json_agg("lastError" order by id)::text from "StorageTombstone""#;
    assert_eq!(
        db.json(errors).await,
        json!([
            "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY",
            "reference_check_failed"
        ])
    );
}

#[test]
fn a_storage_that_hangs_up_has_the_prefix() {
    let error = Error::Storage(StorageError::BadAnswer);
    assert_eq!(
        last_error(&error),
        "storage_remove_failed: storage gave an answer of another shape"
    );
}
