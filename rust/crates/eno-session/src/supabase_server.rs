//! `src/lib/supabase/server.ts`; unit `shared:lib/supabase#1`, note `shared-lib_supabase-1.md`.
//!
//! The reading half of `createSupabaseServer()`. What sets cookies (`setAll`, `hold`) stays in Next, behind `Bridge::session`.
#![warn(unused, clippy::all)]

use axum::http::{HeaderMap, header::COOKIE};
use eno_core::supabase_server_fetch::{
    AuthError, AuthUser, CookieSession, SupabaseHttp, read_session_cookie,
};

/// The answer of `auth.getUser()`.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub enum GetUser {
    User(Box<AuthUser>),
    /// `{ user: null, error }`
    Nobody(AuthError),
    /// The session in the cookies needs a refresh, which only Next may do: `Bridge::session`, before the request changes anything. The auth
    /// server was not asked, or refused a token in its last 90 seconds.
    Expired,
}

/// `createSupabaseServer()`: one for a request, over the one [`SupabaseHttp`] of the service.
#[derive(Clone, Debug)]
pub struct SupabaseServer {
    http: SupabaseHttp,
    session: CookieSession,
}

impl SupabaseServer {
    /// `now_ms`: `Date.now()`.
    #[must_use]
    pub fn new(http: &SupabaseHttp, headers: &HeaderMap, now_ms: i64) -> Self {
        // HTTP/2 may split the header. Its bytes are one character each, as Next gets them.
        let lines = headers.get_all(COOKIE).iter();
        let lines: Vec<String> = lines
            .map(|line| line.as_bytes().iter().copied().map(char::from).collect())
            .collect();
        let session = read_session_cookie(Some(&lines.join("; ")), http.cookie_name(), now_ms);
        Self {
            http: http.clone(),
            session,
        }
    }

    /// The session in the cookies, unverified.
    #[must_use]
    pub fn session(&self) -> &CookieSession {
        &self.session
    }

    /// `auth.getUser(jwt)`. Without a token, or with an empty one, the session of the cookies counts.
    pub async fn get_user(&self, jwt: Option<&str>) -> GetUser {
        let jwt = jwt.filter(|jwt| !jwt.is_empty());
        let from_cookies = jwt.is_none();
        let token = match (jwt, &self.session) {
            (Some(jwt), _) => jwt,
            (None, CookieSession::None) => return GetUser::Nobody(AuthError::SessionMissing),
            (None, CookieSession::Expired(_)) => return GetUser::Expired,
            (None, CookieSession::Fresh(session) | CookieSession::Expiring(session)) => {
                &session.access_token
            }
        };
        match self.http.get_user(token).await {
            Ok(user) => GetUser::User(Box::new(user)),
            // TypeScript would have refreshed this session before it asked.
            Err(AuthError::Api { .. } | AuthError::SessionMissing)
                if from_cookies && matches!(self.session, CookieSession::Expiring(_)) =>
            {
                GetUser::Expired
            }
            Err(error) => GetUser::Nobody(error),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::http::HeaderValue;
    use eno_core::cx::Config;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use uuid::Uuid;

    use super::*;

    const NOW: i64 = 1_790_000_000_000;

    /// An auth server that knows everybody but the token `refused`. Keeps the `Authorization` of each call.
    async fn auth_server() -> (SupabaseHttp, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = vec![0; 65536];
                let size = stream.read(&mut got).await.unwrap();
                let got = String::from_utf8_lossy(&got[..size]).into_owned();
                let line = got.lines().find_map(|l| l.strip_prefix("authorization: "));
                kept.lock().unwrap().push(line.unwrap().to_owned());
                let (status, body) = if line == Some("Bearer refused") {
                    ("403 Forbidden", r#"{"code":"bad_jwt"}"#.to_owned())
                } else {
                    ("200 OK", format!(r#"{{"id":"{}"}}"#, Uuid::from_u128(7)))
                };
                let size = body.len();
                let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\n\r\n{body}");
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let config = Config::new([
            ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), base),
            (
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
                "k".to_owned(),
            ),
        ]);
        (SupabaseHttp::new(&config).unwrap().unwrap(), asked)
    }

    fn cookie(left: i64) -> String {
        let at = NOW / 1000 + left;
        format!(
            r#"sb-127-auth-token={{"access_token":"cookie","refresh_token":"r","expires_at":{at}}}"#
        )
    }

    #[tokio::test]
    async fn a_token_counts_before_the_cookies_and_an_expired_session_is_not_asked_about() {
        let (http, asked) = auth_server().await;
        let nobody = "nobody";
        for (cookies, jwt, expected) in [
            (vec![cookie(3600)], None, "Bearer cookie"),
            (vec![cookie(60)], None, "Bearer cookie"),
            (
                vec!["a=\u{e9}".to_owned(), cookie(3600)],
                None,
                "Bearer cookie",
            ),
            (vec![cookie(3600)], Some("jwt"), "Bearer jwt"),
            (vec![cookie(3600)], Some(""), "Bearer cookie"),
            (vec![cookie(-1)], Some("jwt"), "Bearer jwt"),
            (vec![cookie(-1)], None, "expired"),
            (
                vec![cookie(3600).replace("sb-127", "sb-envoy")],
                None,
                nobody,
            ),
            (vec![], None, nobody),
            (vec![], Some(""), nobody),
        ] {
            let mut headers = HeaderMap::new();
            for line in &cookies {
                let bytes: Vec<u8> = line.chars().map(|c| u8::try_from(c).unwrap()).collect();
                headers.append(COOKIE, HeaderValue::from_bytes(&bytes).unwrap());
            }
            let got = SupabaseServer::new(&http, &headers, NOW)
                .get_user(jwt)
                .await;
            let sent = std::mem::take(&mut *asked.lock().unwrap());
            let case = format!("{cookies:?} {jwt:?}");
            match got {
                GetUser::User(user) => {
                    assert_eq!(user.id, Uuid::from_u128(7), "{case}");
                    assert_eq!(sent, [expected], "{case}");
                }
                GetUser::Nobody(AuthError::SessionMissing) => {
                    assert_eq!(expected, nobody, "{case}")
                }
                GetUser::Expired => assert_eq!(expected, "expired", "{case}"),
                GetUser::Nobody(other) => panic!("{case}: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn a_refused_session_in_its_last_seconds_is_one_to_refresh() {
        let (http, _) = auth_server().await;
        for (left, jwt, expired) in [
            (60, None, true),
            (3600, None, false),
            (60, Some("refused"), false),
        ] {
            let mut headers = HeaderMap::new();
            let line = cookie(left).replace("cookie", "refused");
            headers.append(COOKIE, line.parse().unwrap());
            let got = SupabaseServer::new(&http, &headers, NOW)
                .get_user(jwt)
                .await;
            let refused = matches!(got, GetUser::Nobody(AuthError::Api { status: 403, .. }));
            assert_eq!((got == GetUser::Expired, refused), (expired, !expired));
        }
    }
}
