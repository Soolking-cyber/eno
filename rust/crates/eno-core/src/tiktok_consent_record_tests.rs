//! Without a database. The answers for real rows are recorded with the routes of eno-teachers (`routes/video_tests.rs`).
#![allow(clippy::unwrap_used)]

use axum::http::HeaderValue;
use eno_db::{DbConfig, RoleCheck};
use tokio::{net::TcpListener, time::Instant};

use super::*;

fn db(port: u16) -> Db {
    let url = format!("postgresql://postgres@127.0.0.1:{port}/none");
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    Db::open(&config).unwrap()
}

fn cookie(value: &'static str) -> HeaderMap {
    HeaderMap::from_iter([(header::COOKIE, HeaderValue::from_static(value))])
}

#[tokio::test]
async fn without_an_answer_the_log_is_not_asked() {
    let nowhere = db(1);
    let mut none = vec![HeaderMap::new()];
    none.extend(["", "a=b", "eno-consent-v2=junk", "eno-consent=all"].map(cookie));
    for headers in none {
        let said = consent_record_names_tiktok(&nowhere, &headers).await;
        assert!(!said.unwrap(), "{headers:?}");
    }
    let asked = cookie("eno-consent-v2=v2.111.1791831600.abcdefgh12");
    assert!(consent_record_names_tiktok(&nowhere, &asked).await.is_err());
}

/// A database that takes the connection and says nothing.
#[tokio::test]
async fn a_log_that_does_not_answer_is_a_no() {
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let db = db(silent.local_addr().unwrap().port());
    let asked = cookie("x=1; eno-consent-v2=v2.111.1791831600.abcdefgh12");
    let started = Instant::now();
    assert!(!consent_record_names_tiktok(&db, &asked).await.unwrap());
    let took = started.elapsed();
    assert!(took >= RECORD_WAIT && took < RECORD_WAIT * 4, "{took:?}");
}
