//! Verdicts are the TypeScript's (`oracle/pure.ts`); the fetch, the cache and the limits run against a server on this machine.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// `(status, body, TypeScript's answer)`.
fn recorded() -> Vec<(u64, String, Value)> {
    [
        include_str!("../tests/fixtures/ucp-pure-1.jsonl"),
        include_str!("../tests/fixtures/ucp-pure-2.jsonl"),
        include_str!("../tests/fixtures/ucp-pure-3.jsonl"),
        include_str!("../tests/fixtures/ucp-pure-4.jsonl"),
        include_str!("../tests/fixtures/ucp-pure-5.jsonl"),
    ]
    .iter()
    .flat_map(|t| t.lines())
    .map(|line| js_compat::json::parse(line).unwrap())
    .filter(|case| case[0] == "profiledoc")
    .map(|case| {
        let status = case[1][0].as_u64().unwrap();
        let body = case[1][1].as_str().unwrap().to_owned();
        (status, body, case[2].clone())
    })
    .collect()
}

fn shown(check: &AgentCheck) -> Value {
    match check {
        AgentCheck::Ok { profile } => json!({ "ok": true, "profile": profile }),
        AgentCheck::Refused {
            code,
            content,
            status,
        } => json!({ "ok": false, "code": code, "status": status, "content": content }),
        AgentCheck::RateLimited { content, reset_sec } => json!({
            "ok": false, "code": "rate_limited", "status": 429, "resetSec": reset_sec, "content": content
        }),
    }
}

#[test]
fn the_verdicts_of_typescript() {
    let cases = recorded();
    assert!(cases.len() >= 30);
    for (status, body, want) in cases {
        let hit = if status == 200 {
            judge(body.as_bytes())
        } else {
            let reason = format!("the profile answered HTTP {status} (redirects are not followed)");
            refused(UNREACHABLE, &reason)
        };
        let got = shown(&verdict("https://agent.example/p", &hit));
        assert_eq!(got, want, "{status} {body}");
    }
}

#[test]
fn the_key_is_typescripts() {
    assert_eq!(
        cache_key("https://agent.example/.well-known/ucp"),
        "ucp:agent:yriABE0CPnIX-cFcITWD2sAF2lLhefAfJkPifGdWDLU"
    );
}

#[test]
fn repeated_headers_are_joined() {
    let mut headers = HeaderMap::new();
    assert_eq!(agent_header(&headers), None);
    headers.append("ucp-agent", "a=1".parse().unwrap());
    headers.append(
        "ucp-agent",
        "profile=\"https://a.example/p\"".parse().unwrap(),
    );
    let joined = agent_header(&headers);
    assert_eq!(
        agent_profile_url(joined.as_deref()).as_deref(),
        Some("https://a.example/p")
    );
}

/// Answers by path, counting the questions.
async fn serve() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            seen.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            let asked = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            assert!(asked.contains("accept: application/json"), "{asked}");
            assert!(asked.contains("user-agent: undici"), "{asked}");
            let good = r#"{"ucp":{"capabilities":{"dev.ucp.shopping.checkout":[{"version":"2026-08-25"}]}}}"#;
            let (head, body) = if asked.starts_with("get /good") {
                ("200 OK", good.to_owned())
            } else if asked.starts_with("get /moved") {
                ("302 Found\r\nlocation: /good", String::new())
            } else if asked.starts_with("get /large") {
                ("200 OK", " ".repeat(MAX_PROFILE + 1))
            } else {
                ("200 OK", "<html>".to_owned())
            };
            let answer = format!(
                "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            // The client may stop reading a body that is too large.
            let _ = socket.write_all(answer.as_bytes()).await;
        }
    });
    (origin, count)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn fetched_cached_and_limited() {
    let url = std::env::var("UCP_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let (origin, count) = serve().await;
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::inside(HangUp::Fails, &[&origin]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    // A new address of the caller each run, so that an earlier run's counts are not in the way.
    let ip = format!("test-{origin}");
    let need = "Checkout needs dev.ucp.shopping.checkout 2026-08-25: ";

    let missing = check_agent(&cx, &HeaderMap::new(), &ip).await;
    assert!(matches!(
        missing,
        AgentCheck::Refused {
            status: 400,
            code: "invalid_profile_url",
            ..
        }
    ));

    let good = format!("{origin}/good");
    for _ in 0..2 {
        let got = check_profile(&cx, Some(&good), &ip).await;
        assert_eq!(
            got,
            AgentCheck::Ok {
                profile: good.clone()
            }
        );
    }
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "the second answer is the cache's"
    );
    let kept: Option<Value> = db.kv().get(&cache_key(&good)).await.unwrap();
    assert_eq!(kept, Some(json!({ "ok": true })));

    for (path, status, reason) in [
        (
            "moved",
            424,
            "the profile answered HTTP 302 (redirects are not followed).",
        ),
        ("large", 422, "the profile is larger than 65536 bytes."),
        ("html", 422, "the profile is not JSON."),
    ] {
        for _ in 0..2 {
            let got = check_profile(&cx, Some(&format!("{origin}/{path}")), &ip).await;
            let AgentCheck::Refused {
                content, status: s, ..
            } = got
            else {
                panic!("{path}: {got:?}")
            };
            assert_eq!((s, content), (status, format!("{need}{reason}")), "{path}");
        }
    }
    assert_eq!(count.load(Ordering::SeqCst), 4);
    // An address the client may not ask.
    let got = check_profile(&cx, Some("https://not-allowed.example/p"), &ip).await;
    assert!(
        matches!(got, AgentCheck::Refused { status: 424, .. }),
        "{got:?}"
    );

    // Five fetches are spent; five more pass, the eleventh does not.
    for i in 0..5 {
        check_profile(&cx, Some(&format!("{origin}/html?{i}&{ip}")), &ip).await;
    }
    let asked = count.load(Ordering::SeqCst);
    let got = check_profile(&cx, Some(&format!("{origin}/html?last")), &ip).await;
    assert!(
        matches!(
            got,
            AgentCheck::RateLimited {
                reset_sec: 1..=60,
                ..
            }
        ),
        "{got:?}"
    );
    assert_eq!(count.load(Ordering::SeqCst), asked);
}
