//! Against what the TypeScript answered (`oracle/spatius.ts`).

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use eno_fetch::HangUp;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::session_turn::tests::server;

fn cases(kind: &str) -> Vec<Value> {
    let recorded = include_str!("../tests/fixtures/area-classroom-5-spatius.jsonl");
    let cases = recorded
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap());
    let cases: Vec<Value> = cases.filter(|case| case[0] == kind).collect();
    assert!(!cases.is_empty(), "{kind}");
    cases
}

#[test]
fn the_settings_are_read_as_in_typescript() {
    for case in cases("config") {
        let names = ["SPATIUS_API_KEY", "SPATIUS_APP_ID", "SPATIUS_REGION"];
        let set = names.iter().zip(case[1].as_array().unwrap());
        let set =
            set.filter_map(|(name, value)| Some(((*name).to_owned(), value.as_str()?.to_owned())));
        let ours = spatius_config(&Config::new(set)).map(|cfg| {
            assert_eq!(format!("{cfg:?}"), "SpatiusConfig { .. }");
            json!({ "apiKey": cfg.api_key, "appId": cfg.app_id, "region": cfg.region, "console": cfg.console })
        });
        assert_eq!(json!(ours), case[2], "{case}");
    }
}

#[test]
fn a_token_dies_when_it_does_in_typescript() {
    for case in cases("expires") {
        let at = |i: usize| DbTime::from_millis(case[1][i].as_i64().unwrap()).unwrap();
        assert_eq!(case[2], token_expire_at(at(0), at(1)), "{case}");
    }
}

fn at(server: &str) -> (Fetch, SpatiusConfig) {
    let cfg = SpatiusConfig {
        api_key: "the-key".into(),
        app_id: "a".into(),
        region: "r",
        console: server.to_owned().leak(),
    };
    (Fetch::inside(HangUp::Fails, &[server]).unwrap(), cfg)
}

#[tokio::test]
async fn a_token_is_made_as_in_typescript() {
    let answer = Arc::new(Mutex::new((200, String::new())));
    let (url, asked) = server(answer.clone()).await;
    let (http, cfg) = at(&url);
    for case in cases("mint") {
        let status = case[1][0].as_u64().unwrap();
        *answer.lock().unwrap() = (status, case[1][1].as_str().unwrap().to_owned());
        let ours = match mint(&http, &cfg, 1_790_000_123).await {
            Ok(token) => json!({ "token": token }),
            Err(error) => json!({ "status": error.status }),
        };
        assert_eq!(ours, case[2], "{case}");
        let ask = asked.lock().unwrap().pop().unwrap();
        let heads = [&ask["x-api-key"], &ask["content-type"]];
        let ask = json!([ask["method"], ask["path"], heads[0], heads[1], ask["body"]]);
        assert_eq!(ask, case[1][2]);
    }
    // ⛔ Not as in TypeScript: the key is not sent on to where a redirect points.
    for status in [301, 302, 307, 308] {
        *answer.lock().unwrap() = (status, "{}".to_owned());
        let refused = mint(&http, &cfg, 1).await;
        assert!(refused.is_err(), "{status}");
        assert_eq!(asked.lock().unwrap().drain(..).count(), 1);
    }
}

#[tokio::test]
async fn no_answer_and_half_an_answer_are_told_apart() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (http, cfg) = at(&url);
    let half = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 4096]).await;
        let half = b"HTTP/1.1 200 OK\r\ncontent-length: 50\r\n\r\n{\"sess";
        stream.write_all(half).await.unwrap();
        // The listener goes with this task: afterwards nobody answers at this address.
        tokio::time::sleep(Duration::from_secs(7)).await;
    });
    let status = |made: Result<String, SpatiusError>| json!(made.unwrap_err().status);
    assert_eq!(status(mint(&http, &cfg, 1).await), cases("cut")[0][2]);
    half.await.unwrap();
    assert_eq!(status(mint(&http, &cfg, 1).await), cases("nobody")[0][2]);
}
