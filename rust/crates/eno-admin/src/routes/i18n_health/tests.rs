#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::Request,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;

use super::*;

const CASES: &str = include_str!("../../../tests/fixtures/area-admin-i18n-health-1-cases.jsonl");
const NO_KEY: &str = include_str!("../../../tests/fixtures/area-admin-i18n-health-1-nokey.jsonl");
const QUERIES: &str =
    include_str!("../../../tests/fixtures/area-admin-i18n-health-1-queries.jsonl");
const PCT: &str = include_str!("../../../tests/fixtures/area-admin-i18n-health-1-pct.jsonl");

/// Recorded without sessions: the tests that ask a database let [`ADMIN`] in there.
const ADMIN: AdminSession = AdminSession {
    id: uuid::Uuid::nil(),
    session: None,
};
const ANY_ADMIN: &str = "CREATE OR REPLACE FUNCTION public.want_admin(who uuid, session uuid) RETURNS void LANGUAGE sql AS 'SELECT'";

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

#[test]
fn the_probe_is_chosen_as_typescript_chooses_it() {
    let mut cases = 0;
    for case in lines(QUERIES) {
        let query = case[0].as_str().unwrap();
        assert_eq!(asks_for_probe(query), case[1].as_bool().unwrap(), "{case}");
        cases += 1;
    }
    assert!(cases > 1500);
}

#[test]
fn percentages_are_written_as_typescript_writes_them() {
    for case in lines(PCT) {
        let have = case[0].as_i64().unwrap();
        let total = usize::try_from(case[1].as_u64().unwrap()).unwrap();
        let written = js_compat::json::stringify(&pct(have, total)).unwrap();
        assert_eq!(written, case[2].as_str().unwrap(), "{case}");
    }
}

#[test]
fn the_exported_dictionary_can_be_read() {
    let hashes = HASHES.as_deref().unwrap();
    assert!(hashes.len() > 6000);
    assert!(hashes.iter().all(|h| h.len() == 40));
}

#[test]
fn twenty_one_languages_are_counted() {
    let expected = lines(CASES).next().unwrap();
    let targets: Vec<&str> = targets().collect();
    assert_eq!(targets.len(), 21);
    assert_eq!(serde_json::json!(targets), expected["targets"]);
}

fn cx(url: &str, settings: &[(&str, String)]) -> Cx {
    let settings = settings.iter().map(|(n, v)| ((*n).to_owned(), v.clone()));
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn only_get_is_answered() {
    let cx = cx("postgresql://postgres@127.0.0.1:9/none", &[]);
    for (method, status) in [
        ("POST", 405),
        ("PUT", 405),
        ("DELETE", 405),
        ("OPTIONS", 204),
    ] {
        let request = Request::builder().method(method).uri(PATH);
        let service = any_service(routes().with_state(cx.clone()));
        let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
        assert_eq!(response.status().as_u16(), status, "{method}");
    }
}

#[tokio::test]
async fn a_count_that_fails_is_the_500_of_route() {
    let cx = cx("postgresql://postgres@127.0.0.1:9/none", &[]);
    let translator = || -> Translator { unreachable!("no probe after a failed count") };
    let hashes = [sha1("a")];
    let response = answer(
        &cx,
        ADMIN,
        translator,
        Some(&hashes),
        &Method::GET,
        "probe=1",
    )
    .await;
    let expected = (500, r#"{"error":"internal_error"}"#.to_owned());
    assert_eq!(read(response).await, expected);
}

#[tokio::test]
async fn a_probe_without_the_cache_is_an_error() {
    let cx = cx("postgresql://postgres@127.0.0.1:9/none", &[]);
    assert!(
        probe(cx.db.clone(), new_translator(&cx), ADMIN)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_probe_that_takes_too_long_is_an_answer() {
    let limit = Duration::from_millis(20);
    let late = in_time(limit, std::future::pending()).await.unwrap();
    assert_eq!((late.ok, late.ms), (false, 20));
    let done = Probe {
        ok: true,
        ms: 1,
        result: "x".to_owned(),
    };
    assert!(in_time(limit, async { Ok(done) }).await.unwrap().ok);
}

/// A stand-in for Azure on this machine, as the recording's.
#[derive(Default)]
struct Azure {
    mode: Mutex<String>,
    asked: AtomicUsize,
}

fn serve(azure: Arc<Azure>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let azure = azure.clone();
            std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut buffer = [0; 4096];
                let body = loop {
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    got.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length: usize = head
                        .to_ascii_lowercase()
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:").map(str::to_owned))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    if body.len() >= length {
                        break body.to_owned();
                    }
                };
                azure.asked.fetch_add(1, Ordering::SeqCst);
                let mode = azure.mode.lock().unwrap().clone();
                let asked: Vec<Value> = serde_json::from_str(&body).unwrap();
                let translated: Vec<Value> = asked
                    .iter()
                    .map(|item| {
                        let t = item["Text"].as_str().unwrap();
                        let text = match mode.as_str() {
                            "cut" => format!("{}😀", "a".repeat(79)),
                            "long" => format!("{} 😀 \u{2028} \"q\" \\ {t}", "ю".repeat(70)),
                            "echo" => t.to_owned(),
                            "empty" => String::new(),
                            _ => format!("Проверка {t}"),
                        };
                        serde_json::json!({ "translations": [{ "text": text, "to": "ru" }] })
                    })
                    .collect();
                let (status, body) = if mode == "fail" {
                    ("500 Internal Server Error", "boom".to_owned())
                } else {
                    ("200 OK", Value::from(translated).to_string())
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all((head + &body).as_bytes()).unwrap();
            });
        }
    });
    address
}

/// The clock differs from run to run: `ms` and the 13 digits of the sentinel.
fn without_the_clock(body: &str) -> String {
    let mut body = body.to_owned();
    // `ms` is also a language: only the probe's is the clock.
    if let Some(probe) = body.find("\"probe\":{")
        && let Some(at) = body[probe..].find("\"ms\":").map(|at| probe + at)
    {
        let from = at + 5;
        let to = from + body[from..].find(',').unwrap();
        body.replace_range(from..to, "0");
    }
    if let Some(at) = body.find("probe 1") {
        body.replace_range(at + 6..at + 19, "0000000000000");
    }
    body
}

/// In a transaction: `one_write` takes neither a `CREATE` nor a `DROP`.
async fn run(db: &Db, statement: &str) {
    let statement = statement.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&mut **tx)
                .await?;
            Ok::<_, DbError>(())
        })
    })
    .await
    .unwrap();
}

async fn rows(db: &Db) -> i64 {
    sqlx::query_scalar(r#"SELECT COUNT(*) FROM "Translation""#)
        .fetch_one(db)
        .await
        .unwrap()
}

/// The rows the recording had: the first `counts[i]` strings of each language, and some that must not count.
async fn seed(db: &Db, hashes: &[String], counts: &[usize]) {
    run(db, r#"DELETE FROM "Translation""#).await;
    let mut add: Vec<(String, &str)> = vec![(hashes[0].clone(), "en"), (hashes[0].clone(), "vi")];
    for (lang, count) in targets().zip(counts) {
        add.extend(hashes[..*count].iter().map(|h| (h.clone(), lang)));
        add.push(("not-a-ui-string".to_owned(), lang));
    }
    for (i, (hash, lang)) in add.into_iter().enumerate() {
        sqlx::query(
            r#"INSERT INTO "Translation" (id, hash, target, value) VALUES ($1, $2, $3, 'v')"#,
        )
        .bind(format!("r{i}"))
        .bind(hash)
        .bind(lang)
        .execute(db.one_write())
        .await
        .unwrap();
    }
}

/// `ENO_TEST_DB` is the URL `fleetdb` prints.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_of_typescript() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/"),
        "a throwaway database only"
    );
    let azure = Arc::new(Azure::default());
    let endpoint = serve(azure.clone());

    for (recording, key) in [(CASES, "k"), (NO_KEY, "")] {
        let settings = [
            ("AZURE_TRANSLATOR_KEY", key.to_owned()),
            ("AZURE_TRANSLATOR_ENDPOINT", endpoint.clone()),
        ];
        let cx = cx(&url, &settings);
        run(&cx.db, ANY_ADMIN).await;
        let mut cases = lines(recording);
        let head = cases.next().unwrap();
        let hashes: Vec<String> = head["strings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| sha1(s.as_str().unwrap()))
            .collect();
        let counts: Vec<usize> = serde_json::from_value(head["counts"].clone()).unwrap();
        seed(&cx.db, &hashes, &counts).await;
        let before = rows(&cx.db).await;

        let mut ran = 0;
        // The one without an admin is the gate's: `the_gate_lets_an_admin_through_by_cookie`.
        for case in cases.filter(|case| case["admin"] == true) {
            azure.mode.lock().unwrap().clear();
            azure
                .mode
                .lock()
                .unwrap()
                .push_str(case["mode"].as_str().unwrap());
            azure.asked.store(0, Ordering::SeqCst);
            let query = case["query"].as_str().unwrap();
            let query = query.strip_prefix('?').unwrap_or(query);
            // A new one each time: a bench of the case before would skip the stand-in.
            let translator = || new_translator(&cx);
            let response = answer(&cx, ADMIN, translator, Some(&hashes), &Method::GET, query).await;
            let (status, body) = read(response).await;
            let mut expected = case["body"].as_str().unwrap().to_owned();
            if case["mode"] == "cut" {
                // A cut through a pair: JavaScript keeps the half, which no Rust text holds.
                expected = expected.replace("\\ud83d", "\u{fffd}");
            }
            assert_eq!(
                u64::from(status),
                case["status"].as_u64().unwrap(),
                "{query}"
            );
            assert_eq!(without_the_clock(&body), expected, "{query}");
            let asked = azure.asked.load(Ordering::SeqCst) as u64;
            assert_eq!(asked, case["asked"].as_u64().unwrap(), "{query}");
            assert_eq!(rows(&cx.db).await - before, case["left"].as_i64().unwrap());
            ran += 1;
        }
        assert!(ran >= 20);
    }

    // The sentinel's row cannot be taken out: the answer is the same, and the row stays.
    let settings = [
        ("AZURE_TRANSLATOR_KEY", "k".to_owned()),
        ("AZURE_TRANSLATOR_ENDPOINT", endpoint),
    ];
    let cx = cx(&url, &settings);
    run(&cx.db, r#"DELETE FROM "Translation""#).await;
    for statement in [
        "CREATE OR REPLACE FUNCTION refuse_delete() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'no'; END $$",
        r#"CREATE TRIGGER refuse_delete BEFORE DELETE ON "Translation" FOR EACH ROW EXECUTE FUNCTION refuse_delete()"#,
    ] {
        run(&cx.db, statement).await;
    }
    azure.mode.lock().unwrap().clear();
    let found = probe(cx.db.clone(), new_translator(&cx), ADMIN).await;
    run(&cx.db, r#"DROP TRIGGER refuse_delete ON "Translation""#).await;
    assert!(found.unwrap().ok);
    assert_eq!(rows(&cx.db).await, 1);
}

/// An auth server on this machine that knows one person, whatever token is shown.
fn serve_auth(email: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut buffer = [0; 8192];
                assert!(stream.read(&mut buffer).unwrap() > 0);
                let body = serde_json::json!({
                    "id": "11111111-1111-4111-8111-111111111111",
                    "aud": "authenticated",
                    "email": email,
                })
                .to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all((head + &body).as_bytes()).unwrap();
            });
        }
    });
    address
}

#[tokio::test]
async fn the_gate_lets_an_admin_through_by_cookie() {
    // A token made while the test runs: the stand-in alone judges it.
    let part = |v: Value| js_compat::base64::encode_url(v.to_string().as_bytes());
    let token = format!(
        "{}.{}.{}",
        part(serde_json::json!({ "alg": "HS256", "typ": "JWT" })),
        part(
            serde_json::json!({ "sub": "11111111-1111-4111-8111-111111111111", "exp": 4_102_444_800_u64 })
        ),
        "c2ln"
    );
    let session = serde_json::json!({
        "access_token": token, "refresh_token": "r", "token_type": "bearer",
        "expires_at": 4_102_444_800_u64, "expires_in": 3600
    })
    .to_string();
    let cookie = format!(
        "sb-127-auth-token=base64-{}",
        js_compat::base64::encode_url(session.as_bytes())
    );
    for (email, admins, send_cookie, bearer, expected) in [
        ("admin@example.test", "admin@example.test", true, false, 500),
        ("other@example.test", "admin@example.test", true, false, 403),
        (
            "admin@example.test",
            "admin@example.test",
            false,
            false,
            403,
        ),
        ("admin@example.test", "admin@example.test", false, true, 403),
    ] {
        let settings = [
            ("NEXT_PUBLIC_SUPABASE_URL", serve_auth(email)),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "key".to_owned()),
            ("ADMIN_EMAILS", admins.to_owned()),
        ];
        // No database: past the gate the first count fails.
        let cx = cx("postgresql://postgres@127.0.0.1:9/none", &settings);
        let mut request = Request::builder().uri(PATH);
        if send_cookie {
            request = request.header("cookie", &cookie);
        }
        if bearer {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let service = any_service(routes().with_state(cx));
        let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
        let (status, body) = read(response).await;
        assert_eq!(status, expected, "{email} {send_cookie} {bearer}");
        if expected == 403 {
            assert_eq!(body, r#"{"error":"Forbidden"}"#);
        }
    }
}

#[tokio::test]
async fn without_sign_in_settings_the_error_is_the_wrappers() {
    let cx = cx("postgresql://postgres@127.0.0.1:9/none", &[]);
    let request = Request::builder().uri(PATH).body(Body::empty()).unwrap();
    let service = any_service(routes().with_state(cx));
    let response = Handler::call(service, request, ()).await;
    let kind = response.headers()["content-type"].to_str().unwrap();
    assert!(kind.starts_with("application/json"), "{kind}");
    let (status, body) = read(response).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
}
