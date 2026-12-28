//! Expected values from the TypeScript route: `oracle/record.ts` with stand-ins for the sweep and the sort, `oracle/record-db.ts` with the
//! real ones on a throwaway database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::cell::RefCell;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{HeaderValue, Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use eno_photos::PhotoError;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/cron_fb_import.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/cron_fb_import_db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn cases() -> impl Iterator<Item = Value> {
    CASES
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

/// No run here comes as far as a photo.
struct NoPhoto;

impl Pixels for NoPhoto {
    async fn thumbnail(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        panic!("no photo is asked for")
    }
}

/// A service whose database is not there.
fn cx(secret: Option<&str>) -> Cx {
    service("postgresql://postgres@127.0.0.1:9/none", secret)
}

fn service(database: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

async fn ask(cx: &Cx, method: Method, uri: &str, auth: Option<&str>) -> (u16, String, String) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = auth {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes(NoPhoto).with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map(|kind| kind.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (status, kind.unwrap_or_default(), body)
}

fn headers(auth: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(value) = auth {
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
    }
    headers
}

#[tokio::test]
async fn refusals_answer_as_typescript() {
    let mut refused = 0;
    for case in cases() {
        let secret = case["secret"].as_str().and_then(Secret::new);
        let query = case["query"].as_str().unwrap();
        // The one between the path and the query.
        let query = query.strip_prefix('?').unwrap_or(query);
        let auth = case["auth"].as_str();
        let status = case["status"].as_u64().unwrap();
        let passed = gate(secret.as_ref(), query, &headers(auth)).is_ok();
        assert_eq!(passed, matches!(status, 200 | 500), "{case}");
        if passed {
            continue;
        }
        let uri = format!("{PATH}{}", case["query"].as_str().unwrap());
        let cx = cx(case["secret"].as_str());
        let (got, kind, body) = ask(&cx, Method::GET, &uri, auth).await;
        assert_eq!(u64::from(got), status, "{case}");
        assert_eq!(kind, case["type"].as_str().unwrap(), "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        refused += 1;
    }
    assert!(refused > 90, "{refused}");
}

#[tokio::test]
async fn the_job_and_its_answer_are_as_typescript() {
    let mut ran = 0;
    for case in cases().filter(|case| matches!(case["status"].as_u64(), Some(200 | 500))) {
        let calls = RefCell::new(Vec::new());
        let call = |name: &'static str, asked: String| {
            calls.borrow_mut().push(asked);
            if case["fail"] == name {
                Err(DbError::from(eno_db::sqlx::Error::PoolTimedOut))
            } else {
                Ok(())
            }
        };
        let done = job(async { call("sweep", "sweep".to_owned()) }, async {
            call("sort", format!("sort:{SORT_LIMIT}"))
        })
        .await;
        let (status, text) = match done {
            Ok(_) => {
                let n = &case["n"];
                (
                    200,
                    body(&n[0], &n[1], &n[2], &n[3], &case["stop"]).to_string(),
                )
            }
            Err(error) => {
                let response = unhandled(&error).into_response();
                let status = response.status().as_u16();
                let bytes = to_bytes(response.into_body(), 1_000).await.unwrap();
                (status, String::from_utf8(bytes.to_vec()).unwrap())
            }
        };
        assert_eq!(
            u64::from(status),
            case["status"].as_u64().unwrap(),
            "{case}"
        );
        assert_eq!(text, case["body"].as_str().unwrap(), "{case}");
        assert_eq!(json!(calls.into_inner()), case["calls"], "{case}");
        ran += 1;
    }
    assert!(ran > 30, "{ran}");
}

#[tokio::test]
async fn only_get_starts_the_job() {
    let cx = cx(Some("cron-secret"));
    let auth = Some("Bearer cron-secret");
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::POST, 405),
        (Method::DELETE, 405),
        (Method::OPTIONS, 204),
    ] {
        let (got, ..) = ask(&cx, method.clone(), PATH, auth).await;
        assert_eq!(got, status, "{method}");
    }
}

/// `ENO_CRON_FB_IMPORT_DB="$(fleetdb area-cron-fb-import-1)"`; its tables are emptied. The sweep and the sort are the real ones.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn sweeps_and_sorts_as_typescript() {
    let url = std::env::var("ENO_CRON_FB_IMPORT_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let cx = service(&url, Some("word"));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = RUNS
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let left = lines.next().unwrap();
    let left = left.as_str().unwrap();
    let mut runs = 0;
    for case in lines {
        for sql in case["sql"].as_array().unwrap() {
            let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
            sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
        }
        for run in case["runs"].as_array().unwrap() {
            let (status, _, body) = ask(&cx, Method::GET, PATH, Some("Bearer word")).await;
            let name = &case["name"];
            assert_eq!(body, run["body"].as_str().unwrap(), "{name}");
            assert_eq!(u64::from(status), run["status"].as_u64().unwrap(), "{name}");
            let rows: String = sqlx::query_scalar(AssertSqlSafe(left.to_owned()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            let rows: Value = serde_json::from_str(&rows).unwrap();
            assert_eq!(rows, run["left"], "{name}");
            runs += 1;
        }
    }
    assert_eq!(runs, 7);
}
