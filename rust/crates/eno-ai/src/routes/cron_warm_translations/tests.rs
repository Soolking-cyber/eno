//! Expected values from `oracle/run.ts`: the TypeScript route on a throwaway database, with `translateBatch` replaced by
//! the stand-in engine below.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::Method;
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{Connection, PgConnection};

use super::*;

/// `translateBatch` of `oracle/preload.ts`.
#[derive(Default)]
struct Fake {
    fail_lang: String,
    calls: Mutex<Vec<Value>>,
}

impl Engine for Fake {
    async fn warm_batch(&self, texts: &[String], lang: &str) -> Result<Vec<String>, DbError> {
        let sent = sha1_hex(&js_json::stringify(&texts).unwrap());
        let first: Vec<&String> = texts.iter().take(4).collect();
        let call = json!([lang, texts.len(), sent, first]);
        self.calls.lock().unwrap().push(call);
        if lang == self.fail_lang {
            return Err(sqlx::Error::PoolClosed.into());
        }
        let name = regress::Regex::new(r"\{[A-Za-z_]\w*\}").unwrap();
        Ok(texts
            .iter()
            .map(|t| {
                if t.contains("SAME") {
                    t.clone()
                } else if t.contains("EMPTY") {
                    String::new()
                } else if t.contains("DROP") {
                    let mut kept = String::new();
                    let mut from = 0;
                    for found in name.find_iter(t) {
                        kept.push_str(&t[from..found.start()]);
                        from = found.end();
                    }
                    kept.push_str(&t[from..]);
                    format!("[{lang}] {kept}")
                } else {
                    format!("[{lang}] {t}")
                }
            })
            .collect())
    }
}

const RUNS: &str = concat!(
    include_str!("../../../tests/fixtures/area-cron-warm-translations-1-runs-0.jsonl"),
    include_str!("../../../tests/fixtures/area-cron-warm-translations-1-runs-1.jsonl"),
    include_str!("../../../tests/fixtures/area-cron-warm-translations-1-runs-2.jsonl"),
    include_str!("../../../tests/fixtures/area-cron-warm-translations-1-runs-3.jsonl"),
    include_str!("../../../tests/fixtures/area-cron-warm-translations-1-runs-4.jsonl"),
);
const GATE: &str = include_str!("../../../tests/fixtures/area-cron-warm-translations-1-gate.jsonl");

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

async fn body_of(response: Response) -> String {
    let body = to_bytes(response.into_body(), 100_000).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn runs_as_typescript() {
    let url = std::env::var("ENO_FLEET_DB_URL").expect("ENO_FLEET_DB_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The pool takes prepared statements only.
    let mut seed = PgConnection::connect(&url).await.unwrap();
    let mut cases = 0;
    for case in lines(RUNS) {
        let name = case["name"].as_str().unwrap();
        for sql in case["sql"].as_array().unwrap() {
            let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
            sqlx::raw_sql(sql).execute(&mut seed).await.expect(name);
        }
        let ui: Vec<String> = serde_json::from_value(case["ui"].clone()).unwrap();
        let fake = Fake {
            fail_lang: case["failLang"].as_str().unwrap().to_owned(),
            ..Fake::default()
        };
        let now = case["now"].as_i64().unwrap();
        match run_warm_translations(&db, &fake, &ui, now).await {
            Ok(done) => {
                assert_eq!(case["status"], 200, "{name}");
                let mut line = Map::new();
                done.add_to(&mut line);
                let line = js_json::stringify(&line).unwrap();
                assert_eq!(
                    format!("[cron/warm-translations] {line}"),
                    case["log"].as_str().unwrap(),
                    "{name}"
                );
                assert_eq!(
                    body_of(answer(&done)).await,
                    case["body"].as_str().unwrap(),
                    "{name}"
                );
            }
            Err(_) => assert_eq!(case["status"], 500, "{name}"),
        }
        let calls = fake.calls.into_inner().unwrap();
        assert_eq!(Value::from(calls), case["calls"], "{name}");
        cases += 1;
    }
    assert_eq!(cases, 43);

    // A stop: nobody is asked, and the report has no language.
    db.stop_jobs();
    let fake = Fake::default();
    let done = run_warm_translations(&db, &fake, &["Save".to_owned()], 0)
        .await
        .unwrap();
    assert!(done.report.is_empty() && fake.calls.into_inner().unwrap().is_empty());
}

/// A service whose database is not there: a request that gets through the checks ends in the bare 500.
fn cx(secret: Option<&str>) -> Cx {
    let config = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    let url = "postgresql://postgres@127.0.0.1:9/none";
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, header: Option<&[u8]>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}?{query}"));
    if let Some(value) = header {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    (status, body_of(response).await)
}

#[tokio::test]
async fn the_checks_answer_as_typescript() {
    let mut cases = 0;
    for case in lines(GATE) {
        let cx = cx(case["secret"].as_str());
        // HTTP drops the space around a header's value before either server sees it.
        let header = case["header"].as_str().map(str::trim);
        // What TypeScript reads as one byte a character.
        let bytes = header.map(|h| h.chars().map(|c| c as u8).collect::<Vec<u8>>());
        let query = case["query"].as_str().unwrap();
        let (status, body) = ask(&cx, Method::GET, query, bytes.as_deref()).await;
        // Past the checks TypeScript ran the job; here there is no database for it.
        let expected = match case["status"].as_u64().unwrap() {
            200 => (500, String::new()),
            // A header of the right length with a byte over 0x7f: `timingSafeEqual` throws there.
            500 => (401, r#"{"error":"unauthorized"}"#.to_owned()),
            status => (
                u16::try_from(status).unwrap(),
                case["body"].as_str().unwrap().to_owned(),
            ),
        };
        assert_eq!((status, body), expected, "{case}");
        cases += 1;
    }
    assert_eq!(cases, 89);
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = cx(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), "", Some(b"Bearer word")).await;
        assert_eq!(got.0, status, "{method}");
    }
}

#[test]
fn the_catalogue_is_compiled_in() {
    let ui = UI_STRINGS.as_deref().unwrap();
    assert!(ui.len() > 6000);
    assert!(ui.iter().any(|s| is_template(s)));
    assert_eq!(targets().count(), 22);
    assert!(
        LISTING_WARM_LANGS
            .iter()
            .all(|l| targets().any(|t| t == *l))
    );
}
