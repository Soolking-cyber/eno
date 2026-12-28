#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use axum::{
    body::to_bytes,
    http::{HeaderValue, Request},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use tower::ServiceExt;

use super::*;

/// A service whose address is `https://eno.vn`. The database is opened only when something asks it.
pub(crate) fn cx(url: &str) -> Cx {
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let settings = [("NEXT_PUBLIC_APP_URL", "https://eno.vn")];
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    }
}

pub(crate) struct Answered {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl Answered {
    pub(crate) fn assert_is(&self, row: &Value) {
        let about = format!("{} {} {}", row["method"], row["req"], row["accept"]);
        assert_eq!(u64::from(self.status), row["status"], "{about}");
        let headers = serde_json::to_value(&self.headers).unwrap();
        assert_eq!(headers, row["headers"], "{about}");
        assert_eq!(self.body, row["body"].as_str().unwrap(), "{about}");
    }
}

pub(crate) async fn read(response: Response) -> Answered {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter(|(name, _)| *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.as_str().to_owned(), value.to_str().unwrap().to_owned()))
        .collect();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    Answered {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

fn rows(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const NOWHERE: &str = "postgres://nobody@127.0.0.1:9/none";

async fn ask(cx: &Cx, method: &str, row: &Value, body: String) -> Answered {
    let mut request = Request::builder().method(method).uri("/api/mcp/docs");
    for (name, key) in [("mcp-protocol-version", "version"), ("accept", "accept")] {
        if let Some(value) = row[key].as_str() {
            // One byte for each character, as the server in TypeScript reads a header.
            let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
            request = request.header(name, HeaderValue::from_bytes(&bytes).unwrap());
        }
    }
    let router = routes()
        .layer(Extension(ClientIp("192.0.2.1".into())))
        .with_state(cx.clone());
    let response = router.oneshot(request.body(Body::from(body)).unwrap());
    read(response.await.unwrap()).await
}

/// Everything that is answered without a limiter: the reading of messages, GET, OPTIONS and the version header.
#[tokio::test]
async fn answers_as_typescript() {
    let cx = cx(NOWHERE);
    let recorded = rows(include_str!("../../tests/fixtures/mcp_docs.jsonl"));
    assert!(recorded.len() > 70);
    for row in recorded {
        let method = row["method"].as_str().unwrap();
        let text = row["req"].as_str().unwrap();
        let early = method != "POST"
            || row["status"] == 400
                && row["body"]
                    .as_str()
                    .unwrap()
                    .contains("MCP-Protocol-Version");
        let got = if early {
            ask(&cx, method, &row, text.to_owned()).await
        } else {
            // The route's decoder drops one byte-order mark.
            let text = text.strip_prefix('\u{feff}').unwrap_or(text);
            read(respond(&cx, "https://eno.vn", "192.0.2.1", text).await).await
        };
        got.assert_is(&row);
    }
}

/// Where the shared JSON reader differs from `JSON.parse` (DECISIONS-2, 21). TypeScript answers all four with 200: the two
/// texts with the lone surrogate as it came, the number as `null`.
#[tokio::test]
async fn odd_json_as_decided() {
    let cx = cx(NOWHERE);
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let parse_error =
        r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#;
    for (text, status, body) in [
        (
            r#"{"jsonrpc":"2.0","id":"\ud83d","method":"ping"}"#,
            200,
            "{\"jsonrpc\":\"2.0\",\"id\":\"\u{fffd}\",\"result\":{}}",
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"\ude00x"}"#,
            200,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32601,\"message\":\"Method not found: \u{fffd}x\"}}",
        ),
        (
            r#"{"jsonrpc":"2.0","id":1e400,"method":"ping"}"#,
            400,
            parse_error,
        ),
        (
            &format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","x":{deep}}}"#),
            400,
            parse_error,
        ),
    ] {
        let got = read(respond(&cx, "https://eno.vn", "192.0.2.1", text).await).await;
        assert_eq!((got.status, got.body.as_str()), (status, body), "{text}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_with_its_limiter() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/"),
        "only the throwaway database"
    );
    let cx = cx(&url);
    for row in rows(include_str!("../../tests/fixtures/mcp_docs.jsonl")) {
        let method = row["method"].as_str().unwrap();
        let text = row["req"].as_str().unwrap().to_owned();
        ask(&cx, method, &row, text).await.assert_is(&row);
    }
    for row in rows(include_str!("../../tests/fixtures/mcp_docs_cap.jsonl")) {
        let len = usize::try_from(row["len"].as_u64().unwrap()).unwrap();
        let head = r#"{"jsonrpc":"2.0","id":1,"method":"ping","x":""#;
        let text = format!("{head}{}\"}}", "a".repeat(len - head.len() - 2));
        ask(&cx, "POST", &row, text).await.assert_is(&row);
    }
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let minute = Window::minutes(1);
    for _ in 0..1200 {
        if !cx
            .db
            .rate_limit("mcp-docs-ip", "192.0.2.1", 600, minute)
            .await
            .success
        {
            break;
        }
    }
    let got = ask(&cx, "POST", &Value::Null, ping.to_owned()).await;
    assert_eq!(got.status, 429);
    assert_eq!(got.headers["content-type"], "application/json");
    let wait: i32 = got.headers["retry-after"].parse().unwrap();
    assert!((1..=60).contains(&wait));
    assert_eq!(
        got.body,
        r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32001,"message":"Too many requests. Slow down."}}"#
    );
}

#[tokio::test]
#[ignore = "needs docs-tools (shared:lib/mcp#2), not ported"]
async fn tools_as_typescript() {
    let cx = cx(NOWHERE);
    for row in rows(include_str!("../../tests/fixtures/mcp_docs_tools.jsonl")) {
        let text = row["req"].as_str().unwrap();
        let got = read(respond(&cx, "https://eno.vn", "192.0.2.1", text).await).await;
        got.assert_is(&row);
    }
}
