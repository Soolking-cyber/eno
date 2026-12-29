//! `oracle/route.ts`: the answers and rows of TypeScript. The admin check is another unit's and was mocked there; here a stand-in auth server
//! knows each person by the token.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-partners-1-route.jsonl");
/// Lets anybody in.
const ANY_ADMIN: &str = "CREATE OR REPLACE FUNCTION public.want_admin(who uuid, session uuid) RETURNS void LANGUAGE sql AS 'SELECT'";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

#[derive(Deserialize)]
struct Head {
    seed: Vec<String>,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    method: String,
    admin: Option<bool>,
    /// One character for each byte.
    body: Option<String>,
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    /// The code Rust answers instead, on purpose (DECISIONS-2 21 and 27).
    differs: Option<String>,
    status: u16,
    text: String,
    headers: Vec<(String, String)>,
    /// The rows that are not as seeded. None: no row at all.
    left: Option<Vec<(String, String)>>,
}

fn cases() -> (Head, Vec<Case>) {
    let mut lines = CASES.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

/// A server with one answer for each head of a request.
async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let answer = answer(&String::from_utf8_lossy(&got));
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(status: &str, extra: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\n{extra}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// The token is the person: `ended` has no session any more, `refused` a bad token, anything else is the address before `@eno.vn`.
/// Next renews every session to `boss` and sets its new cookie.
async fn routes_on(database: &str) -> Router {
    let auth = server(|head| {
        let token = head
            .lines()
            .find_map(|line| line.strip_prefix("authorization: Bearer "))
            .unwrap();
        match token {
            "ended" => reply("403 Forbidden", "", r#"{"error_code":"session_not_found"}"#),
            "refused" => reply("401 Unauthorized", "", r#"{"error_code":"bad_jwt"}"#),
            who => {
                let body = format!(
                    r#"{{"id":"00000000-0000-4000-8000-000000000001","email":"{who}@ENO.vn"}}"#
                );
                reply("200 OK", "", &body)
            }
        }
    })
    .await;
    let next = server(|head| {
        assert!(head.contains("x-eno-visitor-ip: 203.0.113.9"), "{head}");
        let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
        let cookie = format!(
            r#"Set-Cookie: sb-127-auth-token={{"access_token":"boss","refresh_token":"r","expires_at":{at}}}; Path=/"#
        );
        if head.contains(r#""access_token":"gone""#) {
            reply("503 Service Unavailable", "Set-Cookie: a=1\r\n", "{}")
        } else {
            let body = r#"{"userId":"00000000-0000-4000-8000-000000000001"}"#;
            reply("200 OK", &format!("{cookie}\r\n"), body)
        }
    })
    .await;
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", &*auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", " Boss@eno.vn , ,ended@eno.vn"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    routes().with_state(Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(&next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    })
}

/// The cookie of a session with so many seconds left.
fn cookie(token: &str, left: i64) -> String {
    let at = OffsetDateTime::now_utc().unix_timestamp() + left;
    format!(
        r#"sb-127-auth-token={{"access_token":"{token}","refresh_token":"r","expires_at":{at}}}"#
    )
}

struct Got {
    status: u16,
    text: String,
    headers: HeaderMap,
}

async fn send(
    routes: &Router,
    method: Method,
    headers: &[(&str, String)],
    body: impl Into<Body>,
) -> Got {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/admin/partners")
        .extension(ClientIp("203.0.113.9".into()));
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let request = request.body(body.into()).unwrap();
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let headers = answer.headers().clone();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    Got {
        status,
        text: String::from_utf8(body.to_vec()).unwrap(),
        headers,
    }
}

fn check(case: &Case, got: &Got) {
    let name = &case.name;
    if let Some(code) = &case.differs {
        let status = if code == "not_found" { 404 } else { 400 };
        let text = format!(r#"{{"error":"{code}"}}"#);
        assert_eq!((got.status, &got.text), (status, &text), "{name}");
        assert_eq!(got.headers["cache-control"], "private, no-store", "{name}");
        return;
    }
    assert_eq!((got.status, &got.text), (case.status, &case.text), "{name}");
    for header in ["cache-control", "content-type"] {
        let expected = case.headers.iter().find(|(known, _)| known == header);
        let got = got.headers.get(header).map(|value| value.to_str().unwrap());
        assert_eq!(got, expected.map(|(_, value)| &**value), "{name} {header}");
    }
    assert!(!got.headers.contains_key("set-cookie"), "{name}");
}

fn asked(case: &Case) -> (Method, Vec<(&'static str, String)>, Vec<u8>) {
    let method = Method::from_bytes(case.method.as_bytes()).unwrap();
    let who = if case.admin == Some(false) {
        "member"
    } else {
        "boss"
    };
    let body = case.body.as_deref().unwrap_or_default();
    let body = body.chars().map(|c| u8::try_from(c).unwrap()).collect();
    (method, vec![("cookie", cookie(who, 3600))], body)
}

/// Everything that is decided before the database: every refusal of TypeScript, and a 500 where a row is needed.
#[tokio::test]
async fn refusals_as_typescript_and_a_bare_500_without_a_database() {
    let routes = routes_on(NOWHERE).await;
    let (mut refused, mut failed) = (0, 0);
    for case in cases().1 {
        let (method, headers, body) = asked(&case);
        let got = send(&routes, method, &headers, body).await;
        if case.differs.is_some() || matches!(case.status, 400 | 403) {
            check(&case, &got);
            refused += 1;
        } else {
            assert_eq!((got.status, &*got.text), (500, ""), "{}", case.name);
            assert!(!got.headers.contains_key("cache-control"), "{}", case.name);
            failed += 1;
        }
    }
    assert!(refused > 100 && failed > 60, "{refused} {failed}");
}

#[tokio::test]
async fn a_token_opens_the_count_and_no_change() {
    let routes = routes_on(NOWHERE).await;
    let body = r#"{"id":"c1","status":"open"}"#;
    let bearer = |token: &str| ("authorization", format!("Bearer {token}"));
    for (method, headers, status) in [
        // 500: through the gate, and there is no database.
        (Method::GET, vec![bearer("boss")], 500),
        (Method::HEAD, vec![bearer("boss")], 500),
        (Method::PATCH, vec![bearer("boss")], 403),
        (Method::GET, vec![bearer("member")], 403),
        // A token counts before the cookies, and an empty one not at all.
        (
            Method::GET,
            vec![bearer("member"), ("cookie", cookie("boss", 3600))],
            403,
        ),
        (
            Method::GET,
            vec![bearer(""), ("cookie", cookie("boss", 3600))],
            500,
        ),
        (
            Method::GET,
            vec![("authorization", "bearer boss".to_owned())],
            403,
        ),
        (
            Method::PATCH,
            vec![bearer("member"), ("cookie", cookie("boss", 3600))],
            500,
        ),
        (Method::GET, vec![], 403),
        (Method::PATCH, vec![], 403),
        (
            Method::PATCH,
            vec![("cookie", cookie("refused", 3600))],
            403,
        ),
    ] {
        let case = format!("{method} {headers:?}");
        let got = send(&routes, method, &headers, body).await;
        assert_eq!(got.status, status, "{case}");
        assert!(!got.headers.contains_key("set-cookie"), "{case}");
    }
    for (method, status) in [
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::DELETE, 405),
    ] {
        let got = send(&routes, method.clone(), &[], Body::empty()).await;
        assert_eq!((got.status, &*got.text), (status, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(got.headers["allow"], "GET, HEAD, OPTIONS, PATCH");
        }
    }
}

#[tokio::test]
async fn the_cookies_of_a_renewed_or_ended_session_go_on_the_answer() {
    let routes = routes_on(NOWHERE).await;
    // Ended: the browser is told to forget it, on a refusal too.
    let got = send(
        &routes,
        Method::PATCH,
        &[("cookie", cookie("ended", 3600))],
        "{",
    )
    .await;
    assert_eq!(got.status, 403);
    assert_eq!(
        got.headers["set-cookie"],
        "sb-127-auth-token=; Path=/; Max-Age=0; Secure; SameSite=lax"
    );
    // Expired: Next renews it, and the new cookie counts for this request.
    let got = send(
        &routes,
        Method::PATCH,
        &[("cookie", cookie("old", -5))],
        "{",
    )
    .await;
    assert_eq!((got.status, &*got.text), (400, r#"{"error":"bad_body"}"#));
    let set = got.headers["set-cookie"].to_str().unwrap();
    assert!(set.contains(r#""access_token":"boss""#), "{set}");
    // Nobody can say: refused, and what Next set still goes out.
    let got = send(
        &routes,
        Method::GET,
        &[("cookie", cookie("gone", -5))],
        Body::empty(),
    )
    .await;
    assert_eq!(got.status, 403);
    assert_eq!(got.headers["set-cookie"], "a=1");
}

#[tokio::test]
async fn a_body_beyond_what_next_keeps_is_a_bad_body() {
    let routes = routes_on(NOWHERE).await;
    let admin = [("cookie", cookie("boss", 3600))];
    let valid = r#"{"id":"c1","status":"open"}"#;
    // 500: read whole, and there is no database. TypeScript has no cap below the 10 MiB of Next.
    for (pad, status) in [(70_000, 500), (MAX_BODY, 400)] {
        let body = format!("{valid}{}", " ".repeat(pad));
        let got = send(&routes, Method::PATCH, &admin, body).await;
        assert_eq!(got.status, status, "{pad}");
    }
}

/// `PARTNERS_DB="$(fleetdb area-admin-partners-1)"`: a throwaway database with the site's tables. `Feedback` is emptied.
/// `PARTNERS_LOGIN`: the same database with the login of `oracle/grants.toml`, for the routes alone.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("PARTNERS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let login = std::env::var("PARTNERS_LOGIN").unwrap_or_else(|_| url.clone());
    assert!(login.contains("@127.0.0.1:5571/eno_gate_u_"));
    let routes = routes_on(&login).await;
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (head, cases) = cases();
    let mut run = async |sql: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    };
    // Recorded without sessions.
    run(ANY_ADMIN).await;
    let mut reader = PgConnection::connect(&url).await.unwrap();
    let mut left_of = async || {
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(head.state.clone()))
            .fetch_one(&mut reader)
            .await
            .unwrap()
    };
    let rows = |left: &str| -> BTreeMap<String, String> {
        left.split(';')
            .filter_map(|pair| pair.rsplit_once('='))
            .map(|(id, status)| (id.to_owned(), status.to_owned()))
            .collect()
    };
    for sql in &head.seed {
        run(sql).await;
    }
    let seeded = rows(&left_of().await);
    for case in &cases {
        for sql in head.seed.iter().chain(&case.before) {
            run(sql).await;
        }
        let (method, headers, body) = asked(case);
        let got = send(&routes, method, &headers, body).await;
        for sql in &case.after {
            run(sql).await;
        }
        check(case, &got);
        let left = rows(&left_of().await);
        let expected = case.left.as_ref().map_or_else(BTreeMap::new, |changed| {
            let mut expected = seeded.clone();
            if case.differs.is_none() {
                expected.extend(changed.iter().cloned());
            }
            expected
        });
        assert_eq!(left, expected, "{}", case.name);
    }
    assert_eq!(cases.len(), 184);
}
