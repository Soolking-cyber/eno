//! The two routes of the unit. The fixtures are the recordings of `w/area-handle-1/oracle/route.ts`, which runs the TypeScript handlers on
//! the same rows.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck, sqlx::AssertSqlSafe, sqlx::Connection, sqlx::PgConnection};
use eno_fetch::Fetch;
use eno_guard::as_next_sends;
use serde::Deserialize;
use serde_json::json;

use super::*;
use crate::routes::handle_check;

const CHECK: &str = include_str!("../../tests/fixtures/area-handle-1-check.jsonl");
const CLAIM: &str = include_str!("../../tests/fixtures/area-handle-1-claim.jsonl");
const ME: &str = "00000000-0000-4000-8000-000000000001";

/// Who asks is what the header says: absent is a guest, `throw` a database that is away.
#[derive(Clone)]
struct Known;

fn named(headers: &HeaderMap) -> Option<String> {
    Some(headers.get("x-who")?.to_str().unwrap().to_owned())
}

impl Who for Known {
    async fn profile_id(&self, _: &Cx, headers: &HeaderMap, _: &str) -> Told<Option<String>> {
        Told {
            who: named(headers),
            cookies: vec![HeaderValue::from_static("s=1")],
        }
    }

    fn ends_soon(&self, _: &Cx, headers: &HeaderMap, _: &str) -> bool {
        headers.contains_key("x-ends")
    }

    async fn own(&self, _: &Cx, headers: &HeaderMap, _: &str) -> Told<Result<Option<Own>, Error>> {
        let who = match named(headers).as_deref() {
            Some("throw") => Err(Error::Other("away".to_owned())),
            // The session of a person has the person's own number, see `sessions`.
            other => Ok(other.and_then(|id| id.parse().ok()).map(|id: Uuid| Own {
                id,
                session: Some(id),
            })),
        };
        Told {
            who,
            cookies: vec![HeaderValue::from_static("s=1")],
        }
    }
}

fn cx(url: &str, more: &[(&str, &str)]) -> Cx {
    let settings = [("NEXT_PUBLIC_APP_URL", "https://eno.vn")];
    let config = Config::new(
        settings
            .iter()
            .chain(more)
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(config),
    }
}

/// Where a request goes that Next answers.
fn handed_on() -> Response {
    StatusCode::MISDIRECTED_REQUEST.into_response()
}

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Nobody listens there.
const NOWHERE: &str = "postgresql://nobody@127.0.0.1:9/none";

fn app(cx: &Cx) -> Router {
    mounted(
        cx,
        routes_for(Known, handed_on).merge(handle_check::routes_for(Known, handed_on)),
    )
}

fn mounted(cx: &Cx, routes: Router<Cx>) -> Router {
    as_next_sends(routes)
        .layer(Extension(ClientIp("203.0.113.7".into())))
        .with_state(cx.clone())
}

struct Got {
    status: u16,
    headers: HeaderMap,
    body: String,
}

async fn ask(app: &Router, method: &str, uri: &str, who: Option<&str>, body: Vec<u8>) -> Got {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(who) = who {
        request = request.header("x-who", who);
    }
    let request = request.body(Body::from(body)).unwrap();
    let answer = Handler::call(any_service(app.clone()), request, ()).await;
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    Got {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// The routes as the server mounts them. Without the settings of the sign-in `createSupabaseServer()` throws, and only the check catches it.
#[tokio::test]
async fn without_a_sign_in_service_nobody_is_known() {
    let cx = cx(NOWHERE, &[]);
    let app = mounted(
        &cx,
        routes(handed_on).merge(handle_check::routes(handed_on)),
    );
    for (method, uri, status, body) in [
        ("POST", "/api/handle", 500, r#"{"error":"internal_error"}"#),
        (
            "GET",
            "/api/handle/check?h=alex",
            401,
            r#"{"error":"auth_required"}"#,
        ),
    ] {
        let got = ask(&app, method, uri, Some(ME), Vec::new()).await;
        assert_eq!((got.status, got.body.as_str()), (status, body), "{uri}");
    }
}

#[test]
fn a_handle_of_the_wrong_type_becomes_what_javascript_makes_of_it() {
    for (value, text) in [
        (None, Some("")),
        (Some(json!(null)), Some("")),
        (Some(json!(false)), Some("")),
        (Some(json!(0)), Some("")),
        (Some(json!("")), Some("")),
        (Some(json!(true)), Some("true")),
        (Some(json!(1e21)), Some("1e+21")),
        (Some(json!([])), Some("")),
        (Some(json!(["al", null, "ex"])), Some("al,,ex")),
        (Some(json!({ "a": 1 })), Some("[object Object]")),
        (Some(json!({ "toString": 1 })), None),
        (Some(json!([["a", { "toString": "a" }]])), None),
        (
            Some(json!([{ "a": { "toString": 1 } }])),
            Some("[object Object]"),
        ),
    ] {
        assert_eq!(text_or_empty(value.as_ref()).as_deref(), text, "{value:?}");
    }
}

#[tokio::test]
async fn the_methods_and_the_guest_need_no_database() {
    let app = app(&cx(NOWHERE, &[]));
    for (method, uri, status, allow) in [
        ("GET", "/api/handle/check?h=alex", 401, None),
        ("HEAD", "/api/handle/check?h=alex", 401, None),
        (
            "OPTIONS",
            "/api/handle/check",
            204,
            Some("GET, HEAD, OPTIONS"),
        ),
        ("POST", "/api/handle/check", 405, None),
        ("POST", "/api/handle", 401, None),
        ("OPTIONS", "/api/handle", 204, Some("OPTIONS, POST")),
        ("GET", "/api/handle", 405, None),
        ("HEAD", "/api/handle", 405, None),
        ("DELETE", "/api/handle", 405, None),
    ] {
        let got = ask(&app, method, uri, None, Vec::new()).await;
        assert_eq!(got.status, status, "{method} {uri}");
        let found = got.headers.get("allow").map(|a| a.to_str().unwrap());
        assert_eq!(found, allow, "{method} {uri}");
    }
    // An empty id is a guest; the cookies go on the refusal too.
    let got = ask(&app, "GET", "/api/handle/check", Some(""), Vec::new()).await;
    assert_eq!(got.body, r#"{"error":"auth_required"}"#);
    assert_eq!(got.headers["set-cookie"], "s=1");
}

#[derive(Deserialize)]
struct Head {
    empty: Vec<String>,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    m: String,
    q: Option<String>,
    body: Option<String>,
    who: Option<String>,
    rows: Vec<String>,
    after: Vec<String>,
    status: u16,
    answer: String,
    retry: Option<String>,
    left: String,
}

async fn run(sql: &mut PgConnection, text: &str) {
    sqlx::raw_sql(AssertSqlSafe(text.to_owned()))
        .execute(sql)
        .await
        .unwrap();
}

/// A refusal by the limiter must not straddle its window between the seeding and the asking.
async fn away_from_the_edge_of_a_window() {
    loop {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        if now % 60 < 57 && now % 3600 < 3590 {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// A live session for every account there is.
const SESSIONS: &str = r#"INSERT INTO auth.users (id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
    INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile" ON CONFLICT DO NOTHING"#;

async fn replay(url: &str, fixture: &str) -> usize {
    let cx = cx(url, &[]);
    let app = app(&cx);
    let mut sql = PgConnection::connect(url).await.unwrap();
    let mut lines = fixture.lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut count = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        away_from_the_edge_of_a_window().await;
        for text in head.empty.iter().chain(&case.rows) {
            run(&mut sql, text).await;
        }
        run(&mut sql, SESSIONS).await;
        let uri = match &case.q {
            Some(q) => format!("/api/handle/check{q}"),
            None => "/api/handle".to_owned(),
        };
        let body = case.body.clone().unwrap_or_default().into_bytes();
        let got = ask(&app, &case.m, &uri, case.who.as_deref(), body).await;
        for text in &case.after {
            run(&mut sql, text).await;
        }
        let left: String = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
            .fetch_one(&mut sql)
            .await
            .unwrap();
        let shown = format!("{uri} {:?} {:?}", case.body, case.rows);
        // The recording has a person without an account, whom `getCurrentProfile()` never names; here nobody has a session without one.
        if case.rows.is_empty() && case.answer == r#"{"error":"failed"}"# {
            assert_eq!((got.status, left), (401, case.left), "{shown}");
            count += 1;
            continue;
        }
        assert_eq!((got.status, left), (case.status, case.left), "{shown}");
        // The seconds left of a window depend on the clock.
        let retry = got.headers.get("retry-after").map(|r| r.to_str().unwrap());
        assert_eq!(retry.is_some(), case.retry.is_some(), "{shown}");
        match (retry, case.retry.as_deref()) {
            (Some(mine), Some(theirs)) => assert_eq!(
                got.body.replace(mine, "N"),
                case.answer.replace(theirs, "N"),
                "{shown}"
            ),
            _ => assert_eq!(got.body, case.answer, "{shown}"),
        }
        count += 1;
    }
    count
}

fn database() -> String {
    let url = std::env::var("HANDLE_DB").unwrap();
    assert!(url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"));
    url
}

/// `HANDLE_DB="$(fleetdb area-handle-1)"`: a throwaway database with the site's tables, emptied for every case.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let url = database();
    assert_eq!(replay(&url, CHECK).await, 154);
    assert_eq!(replay(&url, CLAIM).await, 118);

    // Where the two differ, and what only this side has to show.
    let head: Head = serde_json::from_str(CLAIM.lines().next().unwrap()).unwrap();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    for text in &head.empty {
        run(&mut sql, text).await;
    }
    run(&mut sql, SESSIONS).await;
    let dev = cx(&url, &[("NODE_ENV", "development")]);
    let app_of = app(&dev);
    // `JSON.parse` reads 1e400 as Infinity and claims `infinity`; here such a body is no JSON (decision 21).
    let body = br#"{"handle":1e400}"#.to_vec();
    let got = ask(&app_of, "POST", "/api/handle", Some(ME), body).await;
    assert_eq!(
        (got.status, got.body.as_str()),
        (400, r#"{"error":"invalid"}"#)
    );
    // No limiter in `next dev`.
    for _ in 0..8 {
        let got = ask(&app_of, "POST", "/api/handle", Some(ME), b"{}".to_vec()).await;
        assert_eq!(got.status, 400);
    }
    let counted: i64 = sqlx::query_scalar("SELECT count(*) FROM rl_window")
        .fetch_one(&mut sql)
        .await
        .unwrap();
    assert_eq!(counted, 0);

    // The visitor leaves while the claim waits for a lock; it is made all the same.
    let mut other = PgConnection::connect(&url).await.unwrap();
    run(&mut other, r#"BEGIN; LOCK TABLE "Handle""#).await;
    let body = br#"{"handle":"stays"}"#.to_vec();
    let asked = ask(&app_of, "POST", "/api/handle", Some(ME), body);
    assert!(
        tokio::time::timeout(Duration::from_millis(500), asked)
            .await
            .is_err()
    );
    run(&mut other, "COMMIT").await;
    let started = Instant::now();
    loop {
        let rows: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM "Handle" WHERE "handle" = 'stays'"#)
                .fetch_one(&mut sql)
                .await
                .unwrap();
        if rows == 1 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(4));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
