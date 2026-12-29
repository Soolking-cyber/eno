//! Expected values from `oracle/x.ts`: the TypeScript route in front of a stand-in storage, over a throwaway Postgres.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use eno_fetch::{Fetch, HangUp};
use serde_json::json;

use super::*;

const RULE: &str = include_str!("../../tests/fixtures/area-cron-video-gc-1-rule.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-video-gc-1-runs.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const LOGIN: &str = "a-login-for-files";

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn strings(value: &Value) -> Vec<&str> {
    let all = value.as_array().unwrap().iter();
    all.map(|one| one.as_str().unwrap()).collect()
}

#[test]
fn the_same_names_go_as_in_typescript() {
    let referenced = [
        "a-1.mp4",
        "a/b.mp4",
        "%",
        "x.mp4?t=1",
        "é.mp4",
        "Upper.MP4",
        "1600000000000-kept.mp4",
    ];
    let referenced: HashSet<String> = referenced.map(str::to_owned).into();
    let cutoff = (1_800_000_000_000_i64 - AGE_MS) as f64;
    let (mut compared, mut kept_in_doubt) = (0, Vec::new());
    for case in lines(RULE) {
        let created_at = case["created_at"].as_str();
        let names = strings(&case["names"]);
        let ours: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| is_orphan(name, created_at, &referenced, cutoff))
            .collect();
        compared += names.len();
        if ours != strings(&case["removed"]) {
            // The one allowed difference: a date js-compat does not read keeps the file.
            let at = created_at.unwrap();
            assert!(date::parse(at).is_err() && ours.is_empty(), "{case}");
            kept_in_doubt.push(at.to_owned());
        }
    }
    assert!(compared > 1000);
    assert_eq!(
        kept_in_doubt,
        [
            "2020-01-01T00:00:00.1234567891Z",
            "January 1, 2020",
            "12",
            "2020/01/01",
            "0"
        ]
    );
}

#[test]
fn a_run_that_would_delete_too_much_deletes_nothing() {
    for (referenced, orphans, fine) in [
        (0, 0, true),
        (0, 1, false),
        (1, 20, true),
        (20, 21, false),
        (21, 21, true),
        (500, 200, true),
        (500, 201, false),
    ] {
        let refused = refusal(referenced, orphans);
        assert_eq!(refused.is_none(), fine, "{referenced} {orphans}");
    }
}

fn cx(database: Db, secret: Option<&str>, storage: Option<Storage>) -> Cx {
    let settings = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: database,
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage,
        config: Arc::new(Config::new(settings)),
    }
}

/// A database that is not there.
fn no_db() -> Db {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

async fn ask(cx: &Cx, method: Method, query: &str, authorization: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = authorization {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn header_of(case: &Value) -> Option<&str> {
    match case.get("header") {
        None => Some("Bearer sekret"),
        Some(value) => value.as_str(),
    }
}

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    let cx_with_secret = cx(no_db(), Some("sekret"), None);
    let (mut refused, mut started) = (0, 0);
    for case in lines(RUNS) {
        let name = case["name"].as_str().unwrap();
        let guard = ["header ", "query ", "wrong token"];
        if !guard.iter().any(|start| name.starts_with(start)) {
            continue;
        }
        let query = case["query"].as_str().unwrap_or_default();
        let answer = ask(&cx_with_secret, Method::GET, query, header_of(&case)).await;
        // Where TypeScript reached the storage, the run fails here: it has no database.
        if case["asked"].as_array().unwrap().is_empty() {
            refused += 1;
            let recorded = case["answer"].as_str().unwrap().to_owned();
            assert_eq!(
                answer,
                (case["status"].as_u64().unwrap() as u16, recorded),
                "{name}"
            );
        } else {
            started += 1;
            assert_eq!(
                answer,
                (500, r#"{"error":"internal_error"}"#.to_owned()),
                "{name}"
            );
        }
    }
    assert!(refused > 30 && started > 3, "{refused} {started}");

    for secret in [None, Some("")] {
        let cx = cx(no_db(), secret, None);
        let answer = ask(&cx, Method::GET, "", Some("Bearer anything")).await;
        assert_eq!(answer, (401, r#"{"error":"forbidden"}"#.to_owned()));
    }
    for method in [Method::HEAD, Method::POST, Method::DELETE] {
        let answer = ask(&cx_with_secret, method, "", Some("Bearer sekret")).await;
        assert_eq!(answer.0, 405);
    }
}

#[derive(Default)]
struct Stand {
    lists: VecDeque<(u16, String)>,
    removes: VecDeque<(u16, String)>,
    /// Method, path, body; and whether both login headers came.
    asked: Vec<(String, String, String, bool)>,
}

/// A storage server on this computer that answers what it was told to.
fn stand_in() -> (String, Arc<Mutex<Stand>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let stand = Arc::new(Mutex::new(Stand::default()));
    let shared = stand.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let (mut length, mut logins) = (0, 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end().to_ascii_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.strip_prefix("content-length: ") {
                    length = value.parse().unwrap();
                }
                logins += usize::from(line == format!("apikey: {LOGIN}"));
                logins += usize::from(line == format!("authorization: bearer {LOGIN}"));
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let mut words = first.split(' ');
            let method = words.next().unwrap().to_owned();
            let path = words.next().unwrap().to_owned();
            let (status, answer) = {
                let mut stand = shared.lock().unwrap();
                let body = String::from_utf8(body).unwrap();
                let queue = if method == "DELETE" {
                    &mut stand.removes
                } else {
                    &mut stand.lists
                };
                let mut answer = queue.pop_front().unwrap_or((200, "[]".to_owned()));
                // The recordings say `[]` for any delete that went well; the real server names what went.
                if method == "DELETE" && answer == (200, "[]".to_owned()) {
                    let asked: Value = serde_json::from_str(&body).unwrap();
                    let gone = strings(&asked["prefixes"]);
                    let gone: Vec<Value> =
                        gone.iter().map(|name| json!({ "name": name })).collect();
                    answer.1 = Value::from(gone).to_string();
                }
                stand.asked.push((method, path, body, logins == 2));
                answer
            };
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    (url, stand)
}

fn answers(recorded: &Value) -> VecDeque<(u16, String)> {
    let all = recorded.as_array().into_iter().flatten();
    all.map(|one| {
        let status = one["status"].as_u64().unwrap() as u16;
        let body = match one.get("page") {
            None => one["body"].as_str().unwrap().to_owned(),
            Some(page) => {
                let from = page[0].as_u64().unwrap();
                let files: Vec<Value> = (from..from + page[1].as_u64().unwrap())
                    .map(|i| json!({ "name": format!("f{i}.mp4"), "id": "i", "created_at": page[2] }))
                    .collect();
                Value::from(files).to_string()
            }
        };
        (status, body)
    })
    .collect()
}

/// Where the shared storage client words a failure otherwise than storage-js, or reads a `null` page as a fault.
fn differs(name: &str, status: u64, answer: &str) -> (u64, String) {
    if name == "null page" {
        return (500, r#"{"error":"internal_error"}"#.to_owned());
    }
    let cases = [
        ("no words", 500),
        ("empty message", 500),
        ("error object", 500),
        ("html", 502),
        ("array body", 500),
        ("not json 200", 0),
    ];
    let Some((_, sent)) = cases.iter().find(|(case, _)| name.ends_with(case)) else {
        return (status, answer.to_owned());
    };
    let error = match sent {
        0 => "storage: the answer is not JSON".to_owned(),
        sent => format!("HTTP {sent} error"),
    };
    let orphans = name.starts_with("remove").then_some(3);
    let fail = Fail { error, orphans };
    (status, serde_json::to_string(&fail).unwrap())
}

/// Clips that listings show beside those of the recording: without any, or with fewer than the orphans, a run is refused.
const SHOWN: usize = 200;
const SHOW: &str = r#"INSERT INTO "Listing" (id,title,description,price,location,city,images,"categoryId","sellerId","updatedAt",video)
    SELECT 's' || n,'t','d',1,'l','c','{}','c','00000000-0000-0000-0000-000000000000',now(),
           'https://x.supabase.co/storage/v1/object/public/listing-videos/shown-' || n || '.mp4' FROM generate_series(1, 200) n"#;

/// The recorded answer with those clips counted.
fn with_shown(answer: &str) -> String {
    let Some(rest) = answer.strip_prefix(r#"{"ok":true,"referenced":"#) else {
        return answer.to_owned();
    };
    let (count, rest) = rest.split_once(',').unwrap();
    let count = count.parse::<usize>().unwrap() + SHOWN;
    format!(r#"{{"ok":true,"referenced":{count},{rest}"#)
}

/// `AREA_CRON_VIDEO_GC_1_DB="$(fleetdb area-cron-video-gc-1)"`: its listings are deleted.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_runs_as_in_typescript() {
    let url = std::env::var("AREA_CRON_VIDEO_GC_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let run = async |admin: &mut PgConnection, sql: &'static str| {
        sqlx::query(sql).execute(admin).await.unwrap();
    };
    run(&mut admin, "SET session_replication_role = replica").await;

    let mut seen = 0;
    for case in lines(RUNS) {
        let name = case["name"].as_str().unwrap();
        if name == "no table" {
            continue;
        }
        run(&mut admin, r#"DELETE FROM "Listing""#).await;
        run(&mut admin, SHOW).await;
        for (n, video) in case["videos"].as_array().into_iter().flatten().enumerate() {
            sqlx::query(
                r#"INSERT INTO "Listing" (id,title,description,price,location,city,images,"categoryId","sellerId","updatedAt",video)
                   VALUES ($1,'t','d',1,'l','c','{}','c','00000000-0000-0000-0000-000000000000',now(),$2)"#,
            )
            .bind(format!("v{n}"))
            .bind(video.as_str())
            .execute(&mut admin)
            .await
            .unwrap();
        }
        let (at, stand) = stand_in();
        {
            let mut stand = stand.lock().unwrap();
            stand.lists = answers(&case["lists"]);
            stand.removes = answers(&case["removes"]);
        }
        let storage = Storage::new("https://files.example", Some(&at), LOGIN).unwrap();
        let cx = cx(db.clone(), Some("sekret"), Some(storage));
        let query = case["query"].as_str().unwrap_or_default();
        let (status, answer) = ask(&cx, Method::GET, query, header_of(&case)).await;
        let recorded = differs(
            name,
            case["status"].as_u64().unwrap(),
            case["answer"].as_str().unwrap(),
        );
        if name == "ten full pages" {
            let refused = r#"{"error":"refused, nothing deleted: 1000 files look abandoned, more than 200 in one run","orphans":1000}"#;
            assert_eq!((status, answer.as_str()), (500, refused));
            let stand = stand.lock().unwrap();
            assert_eq!(stand.asked.len(), 10);
            assert!(stand.asked.iter().all(|asked| asked.0 == "POST"));
            seen += 1;
            continue;
        }
        let recorded = if name == "odd remove answer" {
            let error = StorageError::BadAnswer.to_string();
            (500, json!({ "error": error, "orphans": 3 }).to_string())
        } else {
            (recorded.0, with_shown(&recorded.1))
        };
        assert_eq!((u64::from(status), answer), recorded, "{name}");

        // The same calls, but that TypeScript deletes all names at once and here they go a hundred at a time.
        let stand = stand.lock().unwrap();
        assert!(stand.asked.iter().all(|asked| asked.3), "{name}: login");
        let mut names: Vec<String> = Vec::new();
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        for (method, path, body, _) in &stand.asked {
            let body: Value = serde_json::from_str(body).unwrap();
            if method == "DELETE" {
                assert_eq!(path, "/storage/v1/object/listing-videos");
                let some = strings(&body["prefixes"]);
                assert!(some.len() <= A_DELETE);
                names.extend(some.into_iter().map(str::to_owned));
            } else {
                ours.push((path.clone(), body));
            }
        }
        let mut removed = None;
        for asked in case["asked"].as_array().unwrap() {
            if asked["method"] == "DELETE" {
                removed = Some(asked);
            } else {
                let body = serde_json::from_str(asked["body"].as_str().unwrap()).unwrap();
                theirs.push((asked["path"].as_str().unwrap().to_owned(), body));
            }
        }
        assert_eq!(ours, theirs, "{name}");
        match removed {
            None => assert!(names.is_empty(), "{name}"),
            Some(asked) => {
                let all: Vec<String> = match asked.get("prefixes") {
                    Some(short) => {
                        let count = short[0].as_u64().unwrap() as usize;
                        // A refused delete ends the run: only the first hundred were sent.
                        let sent = if status == 200 { count } else { A_DELETE };
                        assert_eq!(names.len(), sent, "{name}");
                        assert_eq!(names[0], short[1], "{name}");
                        if status == 200 {
                            assert_eq!(names[count - 1], short[2], "{name}");
                        }
                        continue;
                    }
                    None => {
                        let body: Value =
                            serde_json::from_str(asked["body"].as_str().unwrap()).unwrap();
                        strings(&body["prefixes"])
                            .into_iter()
                            .map(str::to_owned)
                            .collect()
                    }
                };
                assert_eq!(names, all, "{name}");
            }
        }
        seen += 1;
    }
    assert!(seen > 70, "{seen}");

    // A second delete that fails: the first hundred are gone, and the answer counts every orphan.
    let (at, stand) = stand_in();
    {
        let mut stand = stand.lock().unwrap();
        stand.lists =
            answers(&json!([{ "status": 200, "page": [0, 150, "2020-01-01T00:00:00Z"] }]));
        stand.removes = VecDeque::from([
            (200, "[]".to_owned()),
            (500, r#"{"message":"no"}"#.to_owned()),
        ]);
    }
    let storage = Storage::new("https://files.example", Some(&at), LOGIN).unwrap();
    let with_files = cx(db.clone(), Some("sekret"), Some(storage));
    let answer = ask(&with_files, Method::GET, "", Some("Bearer sekret")).await;
    assert_eq!(answer, (500, r#"{"error":"no","orphans":150}"#.to_owned()));
    assert_eq!(stand.lock().unwrap().asked.len(), 3);

    // The storage deletes nothing, or not all, and says so only by the names it gives back.
    for (gone, said) in [
        (r#"[{"other":1}]"#, "only 0 of 2 files were deleted"),
        (r#"[{"name":"f0.mp4"}]"#, "only 1 of 2 files were deleted"),
    ] {
        {
            let mut stand = stand.lock().unwrap();
            stand.lists =
                answers(&json!([{ "status": 200, "page": [0, 2, "2020-01-01T00:00:00Z"] }]));
            stand.removes = VecDeque::from([(200, gone.to_owned())]);
        }
        let answer = ask(&with_files, Method::GET, "", Some("Bearer sekret")).await;
        let failed = json!({ "error": said, "orphans": 2 }).to_string();
        assert_eq!(answer, (500, failed));
    }

    let internal = (500, r#"{"error":"internal_error"}"#.to_owned());
    // No login for files: the database is read first, then the run fails.
    let without = cx(db.clone(), Some("sekret"), None);
    let answer = ask(&without, Method::GET, "", Some("Bearer sekret")).await;
    assert_eq!(answer, internal);

    run(
        &mut admin,
        r#"ALTER TABLE "Listing" RENAME TO "Listing_away""#,
    )
    .await;
    let before = stand.lock().unwrap().asked.len();
    let answer = ask(&with_files, Method::GET, "", Some("Bearer sekret")).await;
    run(
        &mut admin,
        r#"ALTER TABLE "Listing_away" RENAME TO "Listing""#,
    )
    .await;
    assert_eq!(answer, internal);
    assert_eq!(stand.lock().unwrap().asked.len(), before);
    run(&mut admin, r#"DELETE FROM "Listing""#).await;
}
