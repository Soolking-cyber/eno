//! The purges of `oracle/db.ts` against a stand-in for Next on this machine.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::Db;
use eno_fetch::Fetch;
use serde_json::{Value, json};

use super::*;
use crate::seller_metrics::tests::{DATABASE, recorded, seeded};

/// Answers 200 and keeps the bodies it got.
fn next() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let got = Arc::new(Mutex::new(Vec::new()));
    let bodies = got.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            bodies
                .lock()
                .unwrap()
                .push(String::from_utf8(body).unwrap());
            let reply = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    (base, got)
}

fn context(db: Db, base: &str) -> Cx {
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(base, &"x".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    }
}

/// The `revalidatePublicPath` calls the sent bodies stand for, sorted: the read has no order.
fn calls(bodies: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for body in bodies {
        let body: Value = serde_json::from_str(body).unwrap();
        for path in body["paths"].as_array().unwrap() {
            out.push(json!([path]).to_string());
        }
        for p in body["patterns"].as_array().unwrap() {
            out.push(json!([p["path"], p["type"]]).to_string());
        }
    }
    out.sort();
    out
}

fn expected(want: &Value) -> Vec<String> {
    let mut out: Vec<String> = want["purged"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    out.sort();
    out
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_pages_are_purged_as_type_script_does() {
    let _one = DATABASE.lock().await;
    let db = seeded().await;
    let (base, bodies) = next();
    let cx = context(db, &base);
    let taken = || std::mem::take(&mut *bodies.lock().unwrap());
    let mut compared = 0;
    for (_, args, want) in recorded(&["sellerPdps"]) {
        refresh_seller_pdps(&cx, args[0].as_str().unwrap(), "sellerPdps").await;
        assert_eq!(calls(&taken()), expected(&want), "{args}");
        compared += 1;
    }
    let mut purged = 0;
    for (_, args, want) in recorded(&["picture"]) {
        let was = ProfilePicture {
            avatar_url: args[1].as_str().map(str::to_owned),
            account_type: args[2].as_str().map(str::to_owned),
        };
        let profile = Uuid::parse_str(args[0].as_str().unwrap()).unwrap();
        refresh_shop_picture_pdps(&cx, profile, was, "shopPicture").await;
        let got = calls(&taken());
        assert_eq!(got, expected(&want), "{args}");
        purged += usize::from(!got.is_empty());
        compared += 1;
    }
    assert!(purged > 0);

    // With the display on, as it will be: the seller's live listings, and past the cap the whole route once.
    let since = Some("2026-10-01T00:00:00.000Z");
    refresh_from(&cx, "s3", "sellerPdps", since).await;
    assert_eq!(calls(&taken()).len(), 57);
    refresh_from(&cx, "big", "sellerPdps", since).await;
    assert_eq!(calls(&taken()), [r#"["/listings/[id]","layout"]"#]);
    refresh_from(&cx, "full", "sellerPdps", since).await;
    assert_eq!(calls(&taken()).len(), 3000);
    refresh_from(&cx, "missing", "sellerPdps", since).await;
    assert!(taken().is_empty());
    println!("{compared} purge cases");
}
