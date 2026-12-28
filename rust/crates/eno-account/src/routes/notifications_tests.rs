//! Answers and rows of both routes, recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`);
//! here the token carries the same `sub` and `email`, and a stand-in auth server accepts it.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::{super::notifications_id, *};

const CASES: [&str; 3] = [
    include_str!("../../tests/fixtures/area-notifications-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-notifications-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-notifications-1-3.jsonl"),
];
const ALL: &str = "/api/notifications";
const ONE: &str = "/api/notifications/n1";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;
const FAILED: &str = r#"{"error":"internal_error"}"#;

/// A server on this machine that gives every request the same answer.
fn server(more: &str, body: &str) -> String {
    let (more, body) = (more.to_owned(), body.to_owned());
    answers(move |_| (more.clone(), body.clone()))
}

fn answers(answer: impl Fn(&str) -> (String, String) + Send + 'static) -> String {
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
            let (more, body) = answer(&String::from_utf8_lossy(&got));
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// It knows the person of every token.
fn auth_server() -> String {
    answers(|head| {
        let mut parts = head.split("Bearer ").nth(1).unwrap_or_default().split('.');
        let claims = parts.nth(1).map(base64::decode_lenient);
        let claims = claims.and_then(|part| serde_json::from_slice::<Value>(&part).ok());
        let id = claims.and_then(|claims| claims["sub"].as_str().map(str::to_owned));
        let id = id.filter(|id| Uuid::try_parse(id).is_ok());
        let id = id.unwrap_or(P.to_owned());
        (String::new(), json!({ "id": id }).to_string())
    })
}

/// The settings of the recording, and an auth server where there is one.
fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let mut settings = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
    ];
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

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: Option<&Value>, email: Option<&str>) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = json!({ "exp": 4_102_444_800_u64 });
    if let Some(sub) = sub {
        claims["sub"] = sub.clone();
    }
    if let Some(email) = email {
        claims["email"] = email.into();
    }
    let head = part(json!({ "alg": "HS256" }));
    format!("{head}.{}.c2ln", part(claims))
}

fn bearer(sub: &str) -> String {
    format!("Bearer {}", token(Some(&sub.into()), None))
}

async fn send(
    cx: &Cx,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    let visitor = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(visitor);
    let both = routes().merge(notifications_id::routes());
    let service = any_service(both.with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

/// The address of a notice, every byte that is no letter or digit as `%XX`.
fn item(id: &str) -> String {
    let mut path = format!("{ALL}/");
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() {
            path.push(b.into());
        } else {
            path.push_str(&format!("%{b:02X}"));
        }
    }
    path
}

const HANDLERS: [(Method, &str); 3] = [
    (Method::GET, ALL),
    (Method::DELETE, ALL),
    (Method::DELETE, ONE),
];

#[tokio::test]
async fn nobody_is_a_401_before_anything_else() {
    let auth = auth_server();
    let with = cx(NOWHERE, Some(&auth), CLOSED);
    let without = cx(NOWHERE, None, CLOSED);
    let signed_in = bearer(P);
    for (method, path) in HANDLERS {
        for (cx, authorization) in [
            (&with, None),
            (&with, Some("Bearer nonsense")),
            (&without, Some(&*signed_in)),
        ] {
            let mut headers = vec![("x-eno-acting-account", Q)];
            headers.extend(authorization.map(|value| ("authorization", value)));
            let (status, head, body) = send(cx, method.clone(), path, &headers).await;
            assert_eq!((status, &*body), (401, SIGNED_OUT), "{method} {path}");
            assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
            assert!(!head.contains_key(header::SET_COOKIE));
        }
    }
}

#[tokio::test]
async fn without_the_database_only_what_needs_none_is_answered() {
    let auth = auth_server();
    let cx = cx(NOWHERE, Some(&auth), CLOSED);
    let own = bearer(P);
    let changed = r#"{"error":"account_changed"}"#;
    let bad = r#"{"error":"bad_request"}"#;
    for (method, path, acting, expected) in [
        (Method::GET, ALL, "", (500, FAILED)),
        (Method::DELETE, ALL, P, (500, FAILED)),
        (Method::DELETE, ONE, "", (500, FAILED)),
        (Method::DELETE, ALL, Q, (409, changed)),
        (Method::DELETE, ONE, Q, (409, changed)),
        // The two below are not TypeScript's: a NUL is a 500 there, and Next refuses an address that is no text itself.
        (Method::DELETE, "/api/notifications/n%00", "", (204, "")),
        (Method::DELETE, "/api/notifications/%FF", "", (400, bad)),
    ] {
        let headers = [("authorization", &*own), ("x-eno-acting-account", acting)];
        let (status, _, body) = send(&cx, method, path, &headers).await;
        assert_eq!((status, &*body), expected, "{path} {acting}");
    }
}

#[tokio::test]
async fn each_route_has_the_methods_of_its_file() {
    let cx = cx(NOWHERE, None, CLOSED);
    let refused = [Method::POST, Method::PUT, Method::PATCH];
    let of_all = refused.iter().map(|method| (method, ALL));
    let of_one = refused.iter().chain([&Method::GET, &Method::HEAD]);
    for (method, path) in of_all.chain(of_one.map(|method| (method, ONE))) {
        let (status, _, body) = send(&cx, method.clone(), path, &[]).await;
        assert_eq!((status, &*body), (405, ""), "{method} {path}");
    }
    for (path, allow) in [
        (ALL, "DELETE, GET, HEAD, OPTIONS"),
        (ONE, "DELETE, OPTIONS"),
    ] {
        let (status, head, _) = send(&cx, Method::OPTIONS, path, &[]).await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow);
    }
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(&format!("Set-Cookie: {cleared}\r\n"), r#"{"userId":null}"#);
    let auth = auth_server();
    let cx = cx(NOWHERE, Some(&auth), &next);
    let session = json!({
        "access_token": token(Some(&json!(P)), None), "refresh_token": "r", "expires_at": 1_000,
        "token_type": "bearer", "user": { "id": P }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    let cookie = format!("sb-127-auth-token=base64-{session}");
    for (method, path) in HANDLERS {
        let (status, head, body) = send(&cx, method, path, &[("cookie", &cookie)]).await;
        assert_eq!((status, &*body), (401, SIGNED_OUT));
        assert_eq!(head[header::SET_COOKIE], cleared);
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    /// The rows.
    sql: Vec<String>,
    steps: Vec<Step>,
    /// A table that is not there.
    away: Option<String>,
    /// Status, content type, body.
    answers: Vec<(u16, Option<String>, String)>,
    /// The ids of the notices left.
    left: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// None for `undefined` and `null`: both are nobody.
    sub: Option<Value>,
    email: Option<String>,
    /// None: GET. `true`: all. A text: that notice.
    del: Option<Value>,
    acting: Option<String>,
}

const EMPTY: &str = r#"SET session_replication_role = replica;
    TRUNCATE "Profile","Seller","Conversation","Notification","ForumUserBlock" CASCADE"#;

/// `AREA_NOTIFICATIONS_1_DB` is `W/bin/fleetdb area-notifications-1`; it is emptied. `AREA_NOTIFICATIONS_1_FULL` may name the unpacked
/// `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_NOTIFICATIONS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let full = std::env::var("AREA_NOTIFICATIONS_1_FULL").ok();
    let text = full.map_or_else(
        || CASES.concat(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let run = async |owner: &mut PgConnection, sql: String| {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql));
        sql.execute(owner).await.unwrap();
    };
    let auth = auth_server();
    let cx = cx(&url, Some(&auth), CLOSED);
    let (mut cases, mut steps) = (0, 0);
    for line in text.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let rows = [EMPTY.to_owned()].into_iter().chain(case.sql);
        run(&mut owner, rows.collect::<Vec<_>>().join(";")).await;
        if let Some(table) = &case.away {
            run(
                &mut owner,
                format!(r#"ALTER TABLE "{table}" RENAME TO away"#),
            )
            .await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, expected) in case.steps.iter().zip(&case.answers) {
            let authorization = token(step.sub.as_ref(), step.email.as_deref());
            let authorization = format!("Bearer {authorization}");
            let mut headers = vec![("authorization", &*authorization)];
            headers.extend(
                step.acting
                    .as_deref()
                    .map(|id| ("x-eno-acting-account", id)),
            );
            let (method, path) = match &step.del {
                None => (Method::GET, ALL.to_owned()),
                Some(Value::String(id)) => (Method::DELETE, item(id)),
                Some(_) => (Method::DELETE, ALL.to_owned()),
            };
            // An empty id has no address of its own.
            if path == format!("{ALL}/") {
                assert_eq!(expected.0, 204);
                run(
                    &mut owner,
                    r#"DELETE FROM "Notification" WHERE id = ''"#.to_owned(),
                )
                .await;
                continue;
            }
            let (status, head, body) = send(&cx, method, &path, &headers).await;
            let kind = head.get(header::CONTENT_TYPE);
            let kind = kind.map(|kind| kind.to_str().unwrap().to_owned());
            let got = (status, kind, body);
            // TypeScript asks the database for whatever the token names. Here the auth server is asked whose it is, and nobody's is refused.
            let nobodys = step.sub.as_ref().and_then(Value::as_str);
            let nobodys = nobodys.is_some_and(|id| !id.is_empty() && Uuid::try_parse(id).is_err());
            if nobodys && step.del.is_none() {
                assert_eq!((got.0, got.2.as_str()), (401, SIGNED_OUT), "{step:?}");
            } else {
                assert_eq!(&got, expected, "{}: {step:?}", case.name);
            }
            steps += 1;
        }
        if let Some(table) = &case.away {
            run(
                &mut owner,
                format!(r#"ALTER TABLE away RENAME TO "{table}""#),
            )
            .await;
        }
        let left = sqlx::query_scalar(r#"SELECT id FROM "Notification" ORDER BY id COLLATE "C""#);
        let left: Vec<String> = left.fetch_all(&mut owner).await.unwrap();
        assert_eq!(left, case.left, "{}", case.name);
        cases += 1;
    }
    println!("{cases} cases, {steps} answers");
    assert!(cases >= 35 && steps > 200, "{cases} {steps}");
}
