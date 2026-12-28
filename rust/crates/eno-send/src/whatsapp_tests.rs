#![allow(clippy::unwrap_used, clippy::panic)]

use std::{collections::HashMap, sync::Arc, time::Instant};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig};
use eno_fetch::{Fetch, HangUp};
use serde::Deserialize;
use serde_json::json;
use tokio::{net::TcpListener, task::JoinSet};

use super::*;
use crate::webhooks::tests::{Answer, StandIn};

/// A text as pieces and how often each stands there.
type Runs = Vec<(String, usize)>;

fn text(runs: &Runs) -> String {
    runs.iter()
        .map(|(piece, times)| piece.repeat(*times))
        .collect()
}

/// What `oracle/whatsapp.ts` recorded: the question TypeScript asked and its answer.
#[derive(Deserialize)]
struct Case {
    name: String,
    env: HashMap<String, String>,
    to: String,
    body: Runs,
    answer: Option<String>,
    #[serde(default)]
    refused: bool,
    url: Option<String>,
    result: Value,
    slow: bool,
    asked: Option<Asked>,
}

#[derive(Deserialize)]
struct Asked {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    login: String,
    body: Runs,
}

fn as_recorded(result: &SendResult) -> Value {
    match result {
        SendResult::Sent { wamid: None } => json!({ "ok": true }),
        SendResult::Sent { wamid: Some(id) } => json!({ "ok": true, "wamid": id }),
        SendResult::Failed {
            error,
            outside_window,
        } => json!({ "ok": false, "error": error, "outsideWindow": outside_window }),
    }
}

async fn run(line: &'static str) {
    let case: Case = serde_json::from_str(&json::mend_surrogates(line)).unwrap();
    let name = &case.name;
    let answer = match case.answer.as_deref() {
        None => Answer::HangUp,
        Some("wait") => Answer::Wait,
        Some(text) => Answer::Bytes(text.to_owned()),
    };
    let server = StandIn::start(move |_| answer.clone()).await;
    let base = if case.refused {
        // A port that was free a moment ago.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    } else {
        server.base.clone()
    };
    let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: Db::open(&nowhere).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&base]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(case.env)),
    };
    let start = Instant::now();
    let result = send(&cx, &format!("{base}/v21.0"), &case.to, &text(&case.body)).await;

    let mut expected = case.result;
    if expected["ok"] == false && expected.get("outsideWindow").is_none() {
        expected["outsideWindow"] = false.into();
    }
    assert_eq!(as_recorded(&result), expected, "{name}");
    assert_eq!(start.elapsed().as_secs() >= 10, case.slow, "{name}");
    let asked = server.asked();
    assert_eq!(asked.len(), usize::from(case.asked.is_some()), "{name}");
    if let (Some(ours), Some(theirs)) = (asked.first(), &case.asked) {
        assert_eq!(ours.path, theirs.path, "{name}");
        assert_eq!(ours.headers["content-type"], theirs.kind, "{name}");
        assert_eq!(ours.headers["authorization"], theirs.login, "{name}");
        assert!(ours.body == text(&theirs.body), "{name}: {}", ours.body);
    }
    if let Some(url) = case.url.filter(|_| name != "phone id with a slash") {
        let phone_id = cx.config.get("WHATSAPP_PHONE_ID").unwrap();
        assert_eq!(url, format!("{GRAPH}/{phone_id}/messages"), "{name}");
    }
}

/// At the same time, because three of them wait fifteen seconds.
#[tokio::test]
async fn asks_and_answers_as_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib-67-whatsapp.jsonl");
    let mut cases: JoinSet<()> = recorded.lines().map(run).collect();
    assert_eq!(cases.len(), 106);
    while let Some(done) = cases.join_next().await {
        done.unwrap();
    }
}
