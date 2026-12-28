//! The cases come from `oracle/offer.ts`, which runs the TypeScript functions, the call against a server on the same machine.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use eno_fetch::HangUp;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::*;
use crate::job_dms_facts::tests::recorded;

fn cases() -> Vec<Value> {
    let small = include_str!("../tests/fixtures/job_dms_offer_check.jsonl");
    recorded("job_dms_offer_check", small)
}

fn jev(url: &str, key: &str) -> Jev {
    let config = Config::new([("TYPESAFE_API_KEY".to_owned(), key.to_owned())]);
    let fetch = Fetch::inside(HangUp::Fails, &[url]).unwrap();
    Jev {
        url: format!("{url}/v1/systemone"),
        limit: Duration::from_millis(500),
        ..Jev::new(&config, fetch)
    }
}

/// Answers one question with these bytes and gives back what was asked. `WAIT` at the end leaves the connection open.
async fn server(answer: String) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut got = Vec::new();
        loop {
            let mut piece = [0; 4096];
            let size = stream.read(&mut piece).await.unwrap();
            got.extend_from_slice(&piece[..size]);
            let text = String::from_utf8_lossy(&got).into_owned();
            // The question is one JSON object.
            if size == 0 || text.ends_with("}}}") {
                break;
            }
        }
        let bytes = answer.trim_end_matches("WAIT");
        stream.write_all(bytes.as_bytes()).await.unwrap();
        if bytes.len() < answer.len() {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        String::from_utf8(got).unwrap()
    });
    (url, asked)
}

#[test]
fn as_the_typescript_takes_contacts_out() {
    let mut seen = 0;
    for case in cases().iter().filter(|case| case[0] == "text") {
        assert_eq!(offer_text(case[1].as_str().unwrap()), case[2], "{case}");
        seen += 1;
    }
    assert!(seen > 100, "{seen}");
    assert_eq!(offer_text(&"a ".repeat(700)), "a ".repeat(600));
    assert_eq!(
        offer_text(&format!("{}😀", "x".repeat(1199))),
        format!("{}\u{fffd}", "x".repeat(1199))
    );
}

#[tokio::test]
async fn as_the_typescript_asks() {
    let mut seen = 0;
    for case in cases().iter().filter(|case| case[0] == "call") {
        let text = |i: usize| case[i].as_str().unwrap();
        let (url, asked) = server(text(2).to_owned()).await;
        let jev = jev(&url, " test-key ");
        let key = jev.key.clone().unwrap();
        let got = ask(&jev, &key, "Tutor \"wanted\", call 0901 234 567 – Quận 7").await;
        let (p, log) = match got {
            Ok(p) => (p, String::new()),
            Err(Trouble::Status(status)) => (None, format!("status {status}")),
            Err(Trouble::Timeout) => (None, "timeout".to_owned()),
            Err(Trouble::Failed(_)) => (None, "error".to_owned()),
        };
        assert_eq!(p, case[3].as_f64(), "{case}");
        assert_eq!(log, text(4), "{case}");
        if !case[5].is_null() {
            let asked = asked.await.unwrap();
            let (head, body) = asked.split_once("\r\n\r\n").unwrap();
            assert_eq!(body, case[5]["body"]);
            let head = head.to_lowercase();
            for line in [
                "post /v1/systemone http/1.1",
                "authorization: bearer test-key",
                "content-type: application/json",
                "accept: */*",
                "user-agent: bun/1.5.0",
            ] {
                assert!(head.lines().any(|l| l == line), "{line} in {head}");
            }
        }
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// Also through the public function, which writes the lines of the log.
#[tokio::test]
async fn fails_open() {
    for key in ["", "  "] {
        // Nobody listens there, and nobody is asked.
        assert_eq!(
            offer_probability(&jev("http://127.0.0.1:1", key), "x").await,
            None
        );
    }
    assert_eq!(
        offer_probability(&jev("http://127.0.0.1:1", "k"), "x").await,
        None
    );
    let (url, _asked) = server("HTTP/1.1 500 Oops\r\ncontent-length: 0\r\n\r\n".to_owned()).await;
    assert_eq!(offer_probability(&jev(&url, "k"), "x").await, None);
}
