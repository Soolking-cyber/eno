//! The fixtures are what the TypeScript did on the same rows (`oracle/gen.ts`). Storage is a stand-in on this machine.

#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

use eno_db::DbTime;
use serde_json::{Value, json};

use super::sweep_dead_stock_media;
use crate::dead_stock::tests::{DATABASE, cx, db, fixture, load, sha, text_of};

pub(crate) type Removed = Arc<Mutex<BTreeMap<String, Vec<String>>>>;

/// A storage server for deletes: notes the names per bucket. It lives as long as the test.
pub(crate) fn storage(fails: bool) -> (String, Removed) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let removed = Removed::default();
    let seen = removed.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let bucket = first
                .strip_prefix("DELETE /storage/v1/object/")
                .and_then(|rest| rest.split(' ').next())
                .unwrap()
                .to_owned();
            let (status, answer) = if fails {
                ("500 Oops", r#"{"message":"down"}"#)
            } else {
                let body: Value = serde_json::from_slice(&body).unwrap();
                let names = body["prefixes"].as_array().unwrap();
                assert!(names.len() <= 100);
                let names = names.iter().map(|n| n.as_str().unwrap().to_owned());
                seen.lock()
                    .unwrap()
                    .entry(bucket)
                    .or_default()
                    .extend(names);
                ("200 OK", "[]")
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    (url, removed)
}

const TOMBS: &str = r#"select coalesce(jsonb_agg(jsonb_build_array(bucket, path, reason, "notBefore"::text) order by bucket, path), '[]')::text as s from "StorageTombstone""#;

async fn replay(text: &str) {
    let _one = DATABASE.lock().await;
    let case = fixture(text);
    load(&case).await;
    let (url, removed) = storage(case["fails"].as_bool().unwrap());
    let cx = cx(db().await, Some(&url));
    let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
    let result = sweep_dead_stock_media(&cx, now, Duration::from_secs(120))
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(result).unwrap(), case["result"]);
    let left = fixture(&text_of(TOMBS).await);
    let mut gone = removed.lock().unwrap().clone();
    gone.values_mut().for_each(|names| names.sort());
    if case.get("left").is_some() {
        assert_eq!(left, case["left"]);
        assert_eq!(json!(gone), case["gone"]);
    }
    assert_eq!(json!(left.as_array().unwrap().len()), case["leftCount"]);
    assert_eq!(json!(sha(&left.to_string())), case["leftSha"]);
    let gone: Vec<_> = gone.into_iter().collect();
    assert_eq!(json!(sha(&json!(gone).to_string())), case["goneSha"]);
}

macro_rules! sweep {
    ($name:ident, $file:literal) => {
        #[tokio::test]
        #[ignore = "needs a throwaway database"]
        async fn $name() {
            replay(include_str!(concat!(
                "../tests/fixtures/area-cron-dead-stock-1-",
                $file,
                ".json"
            )))
            .await;
        }
    };
}

sweep!(removes_what_nothing_holds, "sweep");
sweep!(a_storage_failure_keeps_the_rows, "sweep-fails");
sweep!(goes_batch_by_batch, "sweep-many");
sweep!(stops_after_a_failed_batch, "sweep-many-fails");
sweep!(asks_about_each_ad_picture, "sweep-ads");

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn no_time_or_no_host_claims_nothing() {
    let _one = DATABASE.lock().await;
    let case = fixture(include_str!(
        "../tests/fixtures/area-cron-dead-stock-1-sweep.json"
    ));
    load(&case).await;
    let db = db().await;
    let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
    let before = text_of(TOMBS).await;
    let with_time = cx(db.clone(), None);
    let mut without_host = cx(db, None);
    without_host.config = Arc::default();
    for (cx, budget) in [(with_time, 0), (without_host, 120)] {
        let r = sweep_dead_stock_media(&cx, now, Duration::from_secs(budget))
            .await
            .unwrap();
        assert_eq!((r.removed, r.dropped, r.failed), (0, 0, 0));
        assert!(r.remaining > 0 && r.queued > r.remaining);
    }
    assert_eq!(text_of(TOMBS).await, before);
}
