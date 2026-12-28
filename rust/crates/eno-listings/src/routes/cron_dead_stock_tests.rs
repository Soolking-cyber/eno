#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{RawQuery, Request, State};
use axum::handler::Handler;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::routing::any_service;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbConfig};

use super::{PATH, get, read_dry_run, routes};
use crate::dead_stock::tests::{DATABASE, cx, db, fixture, load, run, text_of};
use crate::dead_stock_media::tests::storage;

#[test]
fn reads_the_dry_run_as_the_typescript_does() {
    let cases = fixture(include_str!(
        "../../tests/fixtures/area-cron-dead-stock-1-dry-query.json"
    ));
    let cases = cases.as_array().unwrap();
    assert!(cases.len() > 300);
    for case in cases {
        let query = case[0].as_str().unwrap();
        // The route gets the text after the `?`; `new URL` keeps a second one as part of the first name.
        assert_eq!(read_dry_run(query), case[1].as_bool(), "{query:?}");
    }
}

async fn ask(cx: &Cx, authorization: Option<&str>, query: Option<&str>) -> (StatusCode, String) {
    let mut headers = HeaderMap::new();
    if let Some(word) = authorization {
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(word).unwrap());
    }
    let answer = get(
        State(cx.clone()),
        headers,
        RawQuery(query.map(str::to_owned)),
    )
    .await;
    let status = answer.status();
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

const WORD: &str = "Bearer a-word-for-tests";

/// Refused before anything is asked of the database: there is none at this address.
#[tokio::test]
async fn refuses_before_anything_runs() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let cx = cx(Db::open(&config).unwrap(), None);
    for word in [None, Some("Bearer no"), Some("a-word-for-tests")] {
        let (status, body) = ask(&cx, word, Some("dryRun=1")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body, r#"{"error":"forbidden"}"#);
    }
    let (status, body) = ask(&cx, Some(WORD), Some("dry=maybe")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body, r#"{"error":"bad_request"}"#);
}

/// Through the router. A run that starts fails on its first question: it has no database.
#[tokio::test]
async fn only_get_starts_a_run() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let cx = cx(Db::open(&config).unwrap(), None);
    for (method, status, text) in [
        (Method::GET, 500, r#"{"error":"internal_error"}"#),
        (Method::HEAD, 405, ""),
        (Method::OPTIONS, 204, ""),
        (Method::POST, 405, ""),
        (Method::PUT, 405, ""),
        (Method::PATCH, 405, ""),
        (Method::DELETE, 405, ""),
    ] {
        let request = Request::builder()
            .method(method.clone())
            .uri(PATH)
            .header(header::AUTHORIZATION, WORD)
            .body(Body::empty())
            .unwrap();
        let service = any_service(routes().with_state(cx.clone()));
        let answer = Handler::call(service, request, ()).await;
        assert_eq!(answer.status().as_u16(), status, "{method}");
        let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        assert_eq!(body, text, "{method}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_in_the_shape_of_the_typescript() {
    let _one = DATABASE.lock().await;
    let case = fixture(include_str!(
        "../../tests/fixtures/area-cron-dead-stock-1-sweep.json"
    ));
    load(&case).await;
    let (url, removed) = storage(false);
    let cx = cx(db().await, Some(&url));

    let (status, body) = ask(&cx, Some(WORD), Some("dryRun=1&seed=1")).await;
    assert_eq!(status, StatusCode::OK);
    let (start, at) = body.split_once(r#","checkedAt":""#).unwrap();
    assert_eq!(
        start,
        r#"{"ok":true,"archiveExpired":0,"deleted":0,"mediaQueued":0,"seen":0,"revived":0,"remaining":0,"dryRun":true,"ifSeeded":2,"media":null"#
    );
    assert!(at.ends_with("Z\"}") && at.len() == 26, "{at}");
    assert!(removed.lock().unwrap().is_empty());

    let (status, body) = ask(&cx, Some(WORD), Some("seed=1")).await;
    assert_eq!(status, StatusCode::OK);
    let start = body.split_once(r#","checkedAt":""#).unwrap().0;
    // The fixture's two listings are dead by the real clock too: a first run only sees them.
    assert!(
        start.starts_with(
            r#"{"ok":true,"archiveExpired":0,"deleted":0,"mediaQueued":0,"seen":2,"revived":0,"remaining":0,"dryRun":false,"media":{"removed":"#
        ),
        "{start}"
    );
    assert!(start.contains(r#","failed":0,"remaining":"#), "{start}");
    assert!(!removed.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_failing_purge_still_sweeps() {
    let _one = DATABASE.lock().await;
    let case = fixture(include_str!(
        "../../tests/fixtures/area-cron-dead-stock-1-sweep.json"
    ));
    load(&case).await;
    run(r#"alter table "ListingArchive" rename to "ListingArchive_gone""#).await;
    let (url, removed) = storage(false);
    let cx = cx(db().await, Some(&url));
    let (status, body) = ask(&cx, Some(WORD), None).await;
    run(r#"alter table "ListingArchive_gone" rename to "ListingArchive""#).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body, r#"{"error":"internal_error"}"#);
    assert!(!removed.lock().unwrap().is_empty());
    let kept = text_of(r#"select count(*)::text as s from "StorageTombstone""#).await;
    assert!(kept.parse::<i64>().unwrap() < 18);
}

/// Not as TypeScript, which deletes and queues no photo.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_the_storage_address_nothing_is_deleted() {
    let _one = DATABASE.lock().await;
    let case = fixture(include_str!(
        "../../tests/fixtures/area-cron-dead-stock-1-sweep.json"
    ));
    load(&case).await;
    let rows = r#"select (select count(*) from "Listing") || ' ' || (select count(*) from "DeadStockSeen") || ' ' || (select count(*) from "StorageTombstone") as s"#;
    let before = text_of(rows).await;
    let mut cx = cx(db().await, None);
    for host in [None, Some(""), Some("/")] {
        let settings = [
            ("CRON_SECRET", Some("a-word-for-tests")),
            (super::STORAGE_HOST, host),
        ];
        let settings = settings
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())));
        cx.config = Arc::new(Config::new(settings));
        let (status, _) = ask(&cx, Some(WORD), None).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{host:?}");
        assert_eq!(text_of(rows).await, before, "{host:?}");
        let (status, _) = ask(&cx, Some(WORD), Some("dryRun=1")).await;
        assert_eq!(status, StatusCode::OK, "{host:?}");
    }
}
