//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`); here a stand-in
//! auth server knows two people by their tokens.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-support-1.jsonl");
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;
const FAILED: &str = r#"{"error":"internal_error"}"#;

/// A server on this machine that answers by the head of the request: status, more headers, body.
fn server(answer: impl Fn(&str) -> (u16, String, String) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut one = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                got.push(one[0]);
            }
            let (status, more, body) = answer(&String::from_utf8_lossy(&got));
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The id of a person is their token. The phone of `phone-…` was confirmed long ago.
fn auth_server() -> String {
    server(|head| {
        let token = head
            .lines()
            .find_map(|line| line.strip_prefix("authorization: Bearer "));
        let token = token.unwrap_or_default();
        let id = token.trim_start_matches("phone-");
        let mut user = json!({ "id": id });
        if token != id {
            user["phone_confirmed_at"] = "2020-01-01T00:00:00Z".into();
        }
        match id {
            P | Q => (200, String::new(), user.to_string()),
            _ => (403, String::new(), r#"{"code":"bad_jwt"}"#.to_owned()),
        }
    })
}

fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let mut settings = vec![("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL", auth));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    let settings = settings.into_iter();
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn send(
    routes: &Router,
    method: Method,
    query: &str,
    headers: &[(&str, &str)],
    body: String,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::from(body)).unwrap();
    let visitor = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(visitor);
    let answer = Handler::call(any_service(routes.clone()), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

async fn post(cx: &Cx, headers: &[(&str, &str)]) -> (u16, HeaderMap, String) {
    let routes = routes().with_state(cx.clone());
    send(&routes, Method::POST, "", headers, String::new()).await
}

#[tokio::test]
async fn nobody_is_a_401_and_the_database_is_not_asked() {
    let auth = auth_server();
    let with = cx(NOWHERE, Some(&auth), CLOSED);
    let down = cx(NOWHERE, Some(CLOSED), CLOSED);
    let own = format!("Bearer {P}");
    let small = format!("bearer {P}");
    for (cx, authorization) in [
        (&with, None),
        (&with, Some("Bearer nonsense")),
        (&with, Some("Bearer ")),
        (&with, Some(&*small)),
        (&down, Some(&*own)),
    ] {
        let headers = authorization.map(|value| ("authorization", value));
        let (status, head, body) = post(cx, headers.as_slice()).await;
        assert_eq!((status, &*body), (401, SIGNED_OUT), "{authorization:?}");
        assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
        assert!(!head.contains_key(header::SET_COOKIE));
    }
}

#[tokio::test]
async fn without_the_database_or_the_settings_it_is_a_500() {
    let auth = auth_server();
    let own = format!("Bearer {P}");
    for auth in [Some(&*auth), None] {
        let cx = cx(NOWHERE, auth, CLOSED);
        let (status, _, body) = post(&cx, &[("authorization", &own)]).await;
        assert_eq!((status, &*body), (500, FAILED));
    }
}

#[tokio::test]
async fn only_post_is_there() {
    let routes = routes().with_state(cx(NOWHERE, None, CLOSED));
    for (method, status, allow) in [
        (Method::GET, 405, None),
        (Method::HEAD, 405, None),
        (Method::PUT, 405, None),
        (Method::PATCH, 405, None),
        (Method::DELETE, 405, None),
        (Method::OPTIONS, 204, Some("OPTIONS, POST")),
    ] {
        let (got, head, body) = send(&routes, method.clone(), "", &[], String::new()).await;
        assert_eq!((got, &*body), (status, ""), "{method}");
        if let Some(allow) = allow {
            assert_eq!(head[header::ALLOW], allow);
        }
    }
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    const CLEARED: &str = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(|_| {
        let cookie = format!("Set-Cookie: {CLEARED}\r\n");
        (200, cookie, r#"{"userId":null}"#.to_owned())
    });
    let auth = auth_server();
    let cx = cx(NOWHERE, Some(&auth), &next);
    let cookie = r#"sb-127-auth-token={"access_token":"a","refresh_token":"r","expires_at":1000}"#;
    let (status, head, body) = post(&cx, &[("cookie", cookie)]).await;
    assert_eq!((status, &*body), (401, SIGNED_OUT));
    assert_eq!(head[header::SET_COOKIE], CLEARED);
}

/// The first line of a recording: what empties the tables, and what shows the rows left and the counters.
#[derive(Deserialize)]
struct Queries {
    empty: String,
    left: String,
    counted: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    steps: Vec<Step>,
    /// Puts back what a step took away.
    after: Option<String>,
    /// Status and body, a new id as `#` and its number, the seconds as `N`.
    answers: Vec<(u16, String)>,
    left: Vec<Value>,
    counted: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct Step {
    sub: Option<String>,
    /// `LONG` stands for 200,000 letters.
    body: Option<String>,
    r#type: Option<String>,
    query: Option<String>,
    /// Runs before the call.
    sql: Option<String>,
    /// So many calls at once; their answers are in order of the alphabet.
    times: Option<usize>,
}

impl Step {
    async fn call(&self, routes: Router) -> (u16, String) {
        let mut headers = Vec::new();
        let authorization = self.sub.as_ref().map(|sub| format!("Bearer {sub}"));
        headers.extend(authorization.as_deref().map(|own| ("authorization", own)));
        headers.extend(self.r#type.as_deref().map(|kind| ("content-type", kind)));
        let body = match self.body.as_deref() {
            Some("LONG") => "x".repeat(200_000),
            body => body.unwrap_or_default().to_owned(),
        };
        let query = self.query.as_deref().unwrap_or_default();
        let (status, head, mut body) = send(&routes, Method::POST, query, &headers, body).await;
        assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
        let retry = head.get(header::RETRY_AFTER);
        assert_eq!(retry.is_some(), status == 429);
        if let Some(retry) = retry {
            let seconds: i32 = retry.to_str().unwrap().parse().unwrap();
            assert!((1..=3600).contains(&seconds));
            let end = format!(":{seconds}}}");
            assert!(body.ends_with(&end), "{body}");
            body = body.replace(&end, ":N}");
        }
        (status, body)
    }
}

/// New ids by the order in which they came.
#[derive(Default)]
struct Ids(Vec<String>);

impl Ids {
    fn short(&mut self, id: &str) -> String {
        let new = id.len() == 25
            && id.starts_with('c')
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !new {
            return id.to_owned();
        }
        let at = self.0.iter().position(|known| known == id);
        let at = at.unwrap_or_else(|| {
            self.0.push(id.to_owned());
            self.0.len() - 1
        });
        format!("#{at}")
    }

    fn in_body(&mut self, status: u16, body: String) -> String {
        let id = body
            .strip_prefix(r#"{"id":""#)
            .and_then(|rest| rest.get(..25));
        match id {
            Some(id) if status == 200 => {
                let short = self.short(id);
                body.replacen(id, &short, 1)
            }
            _ => body,
        }
    }
}

fn throwaway() -> String {
    let url = std::env::var("AREA_SUPPORT_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(owner).await.unwrap();
}

async fn rows(owner: &mut PgConnection, sql: &str) -> Vec<Value> {
    let rows = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()));
    rows.fetch_all(owner).await.unwrap()
}

/// `AREA_SUPPORT_1_DB` is `W/bin/fleetdb area-support-1`; it is emptied. `AREA_SUPPORT_1_FULL` may name the unpacked `oracle/full`. One test,
/// because both parts use the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_rows_and_counters_as_typescript() {
    let url = throwaway();
    let full = std::env::var("AREA_SUPPORT_1_FULL").ok();
    let text = full.map_or_else(
        || CASES.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = text.lines();
    let queries: Queries = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    // The counters start anew with every hour, and none may end while this runs.
    let to_go = "SELECT to_jsonb(3600 - floor(extract(epoch FROM now()))::bigint % 3600)";
    let to_go = rows(&mut owner, to_go).await[0].as_u64().unwrap();
    if to_go < 120 {
        tokio::time::sleep(Duration::from_secs(to_go + 1)).await;
    }
    let auth = auth_server();
    let cx = cx(&url, Some(&auth), CLOSED);
    let routes = routes().with_state(cx.clone());
    let (mut cases, mut calls) = (0, 0);
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, &queries.empty).await;
        let mut ids = Ids::default();
        let mut answers = Vec::new();
        for step in case.steps {
            if let Some(sql) = &step.sql {
                run(&mut owner, sql).await;
            }
            let step = Arc::new(step);
            let taps = (0..step.times.unwrap_or(1)).map(|_| {
                let (step, routes) = (step.clone(), routes.clone());
                tokio::spawn(async move { step.call(routes).await })
            });
            let taps: Vec<_> = taps.collect();
            let mut got = Vec::new();
            for tap in taps {
                let (status, body) = tap.await.unwrap();
                got.push((status, ids.in_body(status, body)));
            }
            got.sort();
            calls += got.len();
            answers.extend(got);
        }
        if let Some(after) = &case.after {
            run(&mut owner, after).await;
        }
        assert_eq!(answers, case.answers, "{}", case.name);
        let mut left = rows(&mut owner, &queries.left).await;
        for row in &mut left {
            let short = ids.short(row[0].as_str().unwrap());
            row[0] = short.into();
        }
        assert_eq!(left, case.left, "{}", case.name);
        let counted = rows(&mut owner, &queries.counted).await;
        assert_eq!(counted, case.counted, "{}", case.name);
        cases += 1;
    }
    println!("{cases} cases, {calls} answers");
    assert!(cases >= 43 && calls > 200, "{cases} {calls}");

    // After the answer: a phone confirmed since the account was made counts, and the person was here. On a refusal too.
    run(&mut owner, &queries.empty).await;
    let reset = r#"UPDATE "Profile" SET "trustScore" = 60, "lastSeenAt" = NULL;
        INSERT INTO rl_window (name, key, window_start, count, expires_at) SELECT 'support-thread', id::text,
            to_timestamp(floor(extract(epoch FROM now()) / 3600) * 3600), 20, now() + interval '2 hours' FROM "Profile""#;
    run(&mut owner, reset).await;
    let own = format!("Bearer phone-{P}");
    let (status, _, _) = post(&cx, &[("authorization", &own)]).await;
    assert_eq!(status, 429);
    let seen = r#"SELECT to_jsonb(count(*)) FROM "TrustEvent" e JOIN "Profile" p ON p.id = e."subjectProfileId"
        WHERE e.reason = 'phone_verified' AND e.delta = 10 AND p."lastSeenAt" IS NOT NULL"#;
    let mut tries = 0;
    while rows(&mut owner, seen).await != [json!(1)] {
        tries += 1;
        assert!(tries < 500, "nothing after the answer");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
