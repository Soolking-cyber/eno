//! Against what the TypeScript answered: `w/shared-lib-56/oracle/pure.ts`.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
};

use eno_fetch::HangUp;

use super::*;

#[test]
fn the_verdicts_of_the_typescript() {
    let mut seen = std::collections::HashSet::new();
    for line in include_str!("../tests/fixtures/tax_verdict.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let facts = TaxFacts {
            tax_code: case["code"].as_str(),
            checked_at_ms: match &case["checked"] {
                Value::Null => None,
                Value::String(_) => Some(f64::NAN),
                number => number.as_f64(),
            },
            registered_name: case["registered"].as_str(),
            active: case["active"].as_bool(),
            legal_name: case["legal"].as_str(),
            name: case["name"].as_str().unwrap(),
        };
        let got = tax_verdict(&facts, case["now"].as_f64().unwrap());
        assert_eq!(serde_json::to_value(got).unwrap(), case["out"], "{line}");
        seen.insert(case["out"].as_str().unwrap().to_owned());
    }
    assert_eq!(seen.len(), 5);
}

/// A registry on this machine. It answers each question with the next of `answers`, `None` hangs up, and sends back
/// the head of what it was asked.
fn registry(answers: Vec<Option<(u64, String)>>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (heard, asked) = mpsc::channel();
    std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut piece = [0; 4096];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let size = stream.read(&mut piece).unwrap();
                assert!(size > 0);
                got.extend_from_slice(&piece[..size]);
            }
            heard.send(String::from_utf8(got).unwrap()).unwrap();
            if let Some((status, body)) = answer {
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                // The caller may have stopped listening.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
        }
    });
    (url, asked)
}

#[tokio::test]
async fn the_lookups_of_the_typescript() {
    let cases: Vec<Value> = include_str!("../tests/fixtures/tax_lookup.jsonl")
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect();
    assert!(cases.len() > 200);
    let answers = cases
        .iter()
        .map(|c| {
            Some((
                c["status"].as_u64().unwrap(),
                c["body"].as_str().unwrap().to_owned(),
            ))
        })
        .collect();
    let (url, asked) = registry(answers);
    let http = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
    let api = format!("{url}/v2/business/");
    for case in &cases {
        let got = lookup_at(&http, &api, case["mst"].as_str().unwrap()).await;
        let got = match got {
            None => Value::Null,
            Some(TaxLookup::NotFound) => serde_json::json!({ "found": false }),
            Some(TaxLookup::Found {
                registered_name,
                active,
            }) => {
                serde_json::json!({ "found": true, "registeredName": registered_name, "active": active })
            }
        };
        assert_eq!(got, case["out"], "{case}");
        let head = asked.recv().unwrap();
        let path = case["path"].as_str().unwrap();
        assert!(
            head.starts_with(&format!("GET {path} HTTP/1.1\r\n")),
            "{head}"
        );
        let accept = format!("accept: {}\r\n", case["accept"].as_str().unwrap());
        assert!(head.to_ascii_lowercase().contains(&accept), "{head}");
    }
}

#[tokio::test]
async fn a_registry_that_hangs_up_is_could_not_look() {
    let (url, _asked) = registry(vec![None]);
    let http = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
    assert_eq!(
        lookup_at(&http, &format!("{url}/"), "0100109106").await,
        None
    );
}

#[tokio::test]
async fn a_registry_that_is_silent_for_12_seconds_is_could_not_look() {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let http = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
    let look =
        tokio::spawn(async move { lookup_at(&http, &format!("{url}/"), "0100109106").await });
    let (mut stream, _) = listener.accept().await.unwrap();
    assert!(stream.read(&mut [0; 4096]).await.unwrap() > 0);
    // From here the clock runs only to the next deadline.
    tokio::time::pause();
    let asked = tokio::time::Instant::now();
    assert_eq!(look.await.unwrap(), None);
    let waited = asked.elapsed();
    assert!(
        waited > Duration::from_secs(11) && waited < Duration::from_secs(13),
        "{waited:?}"
    );
}
