use std::{net::IpAddr, time::Duration};

use eno_fetch::{Bounds, Call, Redirects, header};
use uuid::Uuid;

use crate::{Bridge, SECRET};

/// ⛔ Less than nginx waits for this service (`eno-rs-location.conf`: 15 s): it would show the same session to Next while the first refresh
/// still runs. auth-js repeats a refresh for 30 seconds while the auth server is down; the cookies of one that works later are lost.
pub const SESSION_WAIT: Duration = Duration::from_secs(11);
const CALL: Bounds = Bounds::new(SESSION_WAIT, 64 * 1024);
const VISITOR: &str = "x-eno-visitor-ip";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    SignedIn(Uuid),
    SignedOut,
    /// Nobody could say. Never the same as signed out: the visitor keeps the cookies and may try again.
    Unavailable,
}

/// What the Next app says about a session.
#[derive(Debug, Clone)]
#[must_use]
pub struct SessionReply {
    pub who: Who,
    /// Every one of these goes on the answer to the visitor, whatever `who` is and whatever the route answers.
    pub set_cookies: Vec<header::HeaderValue>,
}

impl SessionReply {
    pub fn apply_set_cookies(self, headers: &mut header::HeaderMap) {
        for cookie in self.set_cookies {
            headers.append(header::SET_COOKIE, cookie);
        }
    }
}

impl Bridge {
    /// Whose session this is, refreshed if it must be. `cookies` is the visitor's `Cookie` header as it came. Not for a request with an
    /// `Authorization` header: that one is [`Bridge::session_of_token`]'s.
    pub async fn session(&self, cookies: &header::HeaderValue, visitor: IpAddr) -> SessionReply {
        self.ask(header::COOKIE, cookies, visitor).await
    }

    /// Whose token this is; Next makes the profile if there is none yet. `authorization` is the app's `Authorization: Bearer …` header as it
    /// came. No cookie goes along and none comes back. A Next without this form refuses: [`Who::Unavailable`].
    pub async fn session_of_token(
        &self,
        authorization: &header::HeaderValue,
        visitor: IpAddr,
    ) -> SessionReply {
        self.ask(header::AUTHORIZATION, authorization, visitor)
            .await
    }

    async fn ask(
        &self,
        name: header::HeaderName,
        value: &header::HeaderValue,
        visitor: IpAddr,
    ) -> SessionReply {
        let call = Call::post(format!("{}/api/internal/session", self.base))
            .secret(SECRET, &self.secret)
            .secret(name.as_str(), value)
            .header(VISITOR, &visitor.to_string())
            .redirects(Redirects::HandBack);
        let reply = match self.fetch.send(call, CALL).await {
            Ok(reply) => reply,
            Err(error) => {
                tracing::warn!(%error, "no answer about a session");
                return SessionReply {
                    who: Who::Unavailable,
                    set_cookies: Vec::new(),
                };
            }
        };
        let set_cookies = reply.headers().get_all(header::SET_COOKIE);
        let set_cookies = set_cookies.iter().cloned().collect();
        let status = reply.status();
        let who = if status == 200 {
            who(reply.json().await.ok())
        } else {
            Who::Unavailable
        };
        if who == Who::Unavailable {
            tracing::warn!(status, "Next could not say whose session it is");
        }
        SessionReply { who, set_cookies }
    }
}

/// `null` is the only signed-out answer. A body of another shape says nothing.
fn who(body: Option<serde_json::Value>) -> Who {
    match body.as_ref().and_then(|body| body.get("userId")) {
        Some(serde_json::Value::Null) => Who::SignedOut,
        Some(serde_json::Value::String(id)) => {
            Uuid::try_parse(id).map_or(Who::Unavailable, Who::SignedIn)
        }
        _ => Who::Unavailable,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// Next with one answer. The task returns the head it got.
    async fn next(answer: String) -> (Bridge, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            stream.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&got).to_lowercase()
        });
        (Bridge::new(&base, &"s".repeat(32)).unwrap(), asked)
    }

    #[tokio::test]
    async fn cookies_come_back_with_every_answer() {
        const COOKIES: &str = "Set-Cookie: a=1; Path=/\r\nSet-Cookie: b=2\r\n";
        for (status, body, expected) in [
            (200, r#"{"userId":null}"#, Who::SignedOut),
            (503, r#"{"error":"x"}"#, Who::Unavailable),
            // A body that promises more than it has.
            (200, r#"{"userId":null"#, Who::Unavailable),
        ] {
            let size = body.len();
            let answer =
                format!("HTTP/1.1 {status} X\r\n{COOKIES}Content-Length: {size}\r\n\r\n{body}");
            let (bridge, asked) = next(answer).await;
            let cookies = header::HeaderValue::from_bytes(b"sb=1; name=\xe9").unwrap();
            let reply = bridge
                .session(&cookies, "203.0.113.9".parse().unwrap())
                .await;
            assert_eq!(reply.who, expected);
            let mut headers = header::HeaderMap::new();
            reply.apply_set_cookies(&mut headers);
            let set: Vec<_> = headers.get_all(header::SET_COOKIE).iter().collect();
            assert_eq!(set, ["a=1; Path=/", "b=2"]);
            let asked = asked.await.unwrap();
            assert!(asked.starts_with("post /api/internal/session "));
            assert!(asked.contains("cookie: sb=1; name="));
            assert!(asked.contains("x-eno-visitor-ip: 203.0.113.9"));
        }
    }

    #[tokio::test]
    async fn a_token_goes_alone() {
        let id = Uuid::from_u128(7);
        let body = format!(r#"{{"userId":"{id}"}}"#);
        let size = body.len();
        let answer = format!("HTTP/1.1 200 X\r\nContent-Length: {size}\r\n\r\n{body}");
        let (bridge, asked) = next(answer).await;
        let token = header::HeaderValue::from_static("Bearer a.b.c");
        let reply = bridge
            .session_of_token(&token, "203.0.113.9".parse().unwrap())
            .await;
        assert_eq!(reply.who, Who::SignedIn(id));
        assert!(reply.set_cookies.is_empty());
        let asked = asked.await.unwrap();
        assert!(asked.starts_with("post /api/internal/session "));
        assert!(asked.contains("authorization: bearer a.b.c"));
        assert!(asked.contains("x-eno-visitor-ip: 203.0.113.9"));
        assert!(!asked.contains("cookie:"));
    }

    #[tokio::test]
    async fn no_answer_is_not_signed_out() {
        let bridge = Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap();
        let cookies = header::HeaderValue::from_static("sb=1");
        let reply = bridge.session(&cookies, "::1".parse().unwrap()).await;
        assert_eq!(reply.who, Who::Unavailable);
        assert!(reply.set_cookies.is_empty());
    }

    /// Else nginx gives up first and shows the session to Next itself, while Next still refreshes it.
    #[test]
    fn nginx_waits_longer_than_a_session_may_take() {
        let nginx = include_str!("../../../../infra/vn-node/rs/eno-rs-location.conf");
        let limits: Vec<u64> = nginx
            .lines()
            .filter_map(|line| line.trim().strip_prefix("proxy_read_timeout "))
            .map(|line| line.split('s').next().unwrap().parse().unwrap())
            .collect();
        assert!(!limits.is_empty());
        for limit in limits {
            assert!(SESSION_WAIT + Duration::from_secs(3) < Duration::from_secs(limit));
        }
    }

    #[test]
    fn only_null_is_signed_out() {
        let id = Uuid::from_u128(7);
        for (body, expected) in [
            (Some(json!({ "userId": null })), Who::SignedOut),
            (Some(json!({ "userId": id.to_string() })), Who::SignedIn(id)),
            (Some(json!({ "userId": "" })), Who::Unavailable),
            (Some(json!({ "userId": 7 })), Who::Unavailable),
            (Some(json!({})), Who::Unavailable),
            (Some(json!(null)), Who::Unavailable),
            (None, Who::Unavailable),
        ] {
            assert_eq!(who(body.clone()), expected, "{body:?}");
        }
    }
}
