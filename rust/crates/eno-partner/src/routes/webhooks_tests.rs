//! Answers and rows of the three files, recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`);
//! here a stand-in auth server names the person of the token.

use std::{net::Ipv4Addr, sync::Arc};

use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::{
    super::{webhooks_id, webhooks_whatsapp},
    *,
};

const CASES: [&str; 5] = [
    include_str!("../../tests/fixtures/area-webhooks-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-webhooks-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-webhooks-1-3.jsonl"),
    include_str!("../../tests/fixtures/area-webhooks-1-4.jsonl"),
    include_str!("../../tests/fixtures/area-webhooks-1-random.jsonl"),
];
const LIST: &str = "/api/webhooks";
const ONE: &str = "/api/webhooks/w1";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
/// And one more character, which names the person.
const PEOPLE: &str = "00000000-0000-4000-8000-00000000000";
const NOT_FOUND: &str = r#"{"error":"not_found"}"#;

/// Id, shop, address, events, enabled, failures, last error, age of the last delivery, age in ms.
type Row = (
    String,
    String,
    String,
    String,
    bool,
    i32,
    Option<String>,
    Option<i64>,
    i64,
);
/// Status, body, content type, cache control.
type Answer = (u16, String, Option<String>, Option<String>);

#[derive(Deserialize)]
struct Case {
    name: String,
    rows: Vec<Row>,
    steps: Vec<Step>,
    /// "table": it is not there. "gone": rows go away between two statements of one request.
    fault: Option<String>,
    answers: Vec<Answer>,
    /// Each row, the oldest first.
    left: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct Step {
    who: Option<String>,
    method: String,
    id: Option<String>,
    body: Option<String>,
    hex: Option<String>,
    /// Our answer where a decision differs from TypeScript. It changes no row.
    decided: Option<(u16, String)>,
}

/// What says who asks: the last letter of the signature is the last one of the person's id.
fn token(who: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": format!("{PEOPLE}{who}"), "session_id": format!("{PEOPLE}{who}") });
    let head = part(json!({ "alg": "HS256" }));
    format!("Bearer {head}.{}.sig{who}", part(claims))
}

/// A server on this machine: `answer` makes the body, and more headers, from the head of the request.
async fn server(answer: impl Fn(&str) -> (String, &'static str) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let (body, more) = answer(&String::from_utf8(got).unwrap());
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

async fn auth_server() -> String {
    server(|head| {
        let who = head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let ours = name.eq_ignore_ascii_case("authorization") && value.contains(".sig");
            ours.then(|| value.chars().last())?
        });
        let user = json!({ "id": format!("{PEOPLE}{}", who.unwrap()), "email": "a@eno.vn" });
        (user.to_string(), "")
    })
    .await
}

fn routes_on(database: &str, auth: Option<&str>, next: &str) -> Router {
    let mut settings = Vec::new();
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), "k".into()));
    }
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let routes = routes().merge(webhooks_id::routes());
    routes.merge(webhooks_whatsapp::routes()).with_state(cx)
}

async fn send(
    routes: &Router,
    method: Method,
    path: &str,
    headers: &[(header::HeaderName, &str)],
    body: impl Into<Body>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    let mut request = request.body(body.into()).unwrap();
    let visitor = ClientIp(Ipv4Addr::LOCALHOST.to_string().into());
    request.extensions_mut().insert(visitor);
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

const ALL: [(Method, &str, u16, &str); 5] = [
    (
        Method::GET,
        LIST,
        403,
        r#"{"error":"business_only","webhooks":[]}"#,
    ),
    (Method::POST, LIST, 403, r#"{"error":"business_only"}"#),
    (Method::GET, ONE, 404, NOT_FOUND),
    (Method::PATCH, ONE, 404, NOT_FOUND),
    (Method::DELETE, ONE, 404, NOT_FOUND),
];

#[tokio::test]
async fn a_guest_gets_the_refusal_of_everybody_without_a_shop() {
    let auth = auth_server().await;
    let signed_in = token("1");
    let with = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let without = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    for (method, path, status, expected) in ALL {
        for (routes, headers) in [
            (&with, vec![]),
            (&with, vec![(header::AUTHORIZATION, "bearer x.y.z")]),
            (&without, vec![(header::AUTHORIZATION, &*signed_in)]),
        ] {
            let (got, _, body) = send(routes, method.clone(), path, &headers, "{").await;
            assert_eq!((got, &*body), (status, expected), "{method} {path}");
        }
    }
}

#[tokio::test]
async fn a_database_that_is_down_is_nexts_empty_500() {
    let auth = auth_server().await;
    let routes = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let headers = [(header::AUTHORIZATION, &*token("1"))];
    for (method, path, ..) in ALL {
        let (status, head, body) = send(&routes, method, path, &headers, "{}").await;
        assert_eq!((status, &*body), (500, ""), "{path}");
        assert!(!head.contains_key(header::CONTENT_TYPE));
        assert!(!head.contains_key(header::CACHE_CONTROL));
    }
}

/// `whatsapp` is a file of its own and `sepay`, which this edition does not have, is an id like any other.
#[tokio::test]
async fn each_route_has_the_methods_of_its_file() {
    let routes = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    let list = "GET, HEAD, OPTIONS, POST";
    let one = "DELETE, GET, HEAD, OPTIONS, PATCH";
    for (path, allow, wrong) in [
        (LIST, list, vec![Method::PUT, Method::PATCH, Method::DELETE]),
        (
            "/api/webhooks/whatsapp",
            list,
            vec![Method::PUT, Method::PATCH, Method::DELETE],
        ),
        (ONE, one, vec![Method::POST, Method::PUT]),
        ("/api/webhooks/sepay", one, vec![Method::POST, Method::PUT]),
    ] {
        for method in wrong {
            let (status, _, body) = send(&routes, method.clone(), path, &[], "").await;
            assert_eq!((status, &*body), (405, ""), "{method} {path}");
        }
        let (status, head, _) = send(&routes, Method::OPTIONS, path, &[], "").await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow);
        let (status, _, body) = send(&routes, Method::HEAD, path, &[], "").await;
        assert_eq!((status, &*body), (if path == LIST { 403 } else { 404 }, ""));
    }
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    let next = |_: &str| {
        let more = "Set-Cookie: sb-127-auth-token=; Path=/; Max-Age=0\r\n";
        (r#"{"userId":null}"#.to_owned(), more)
    };
    let next = server(next).await;
    let auth = auth_server().await;
    let routes = routes_on(NOWHERE, Some(&auth), &next);
    let access = token("1");
    let session = json!({
        "access_token": access.strip_prefix("Bearer "), "refresh_token": "r", "expires_at": 1_000,
        "token_type": "bearer", "user": { "id": format!("{PEOPLE}1") }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    let cookie = format!("sb-127-auth-token=base64-{session}");
    for (method, path, status, expected) in ALL {
        let headers = [(header::COOKIE, &*cookie)];
        let (got, head, body) = send(&routes, method, path, &headers, "").await;
        assert_eq!((got, &*body), (status, expected));
        let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
        assert_eq!(head[header::SET_COOKIE], cleared);
    }
}

/// The address of a webhook, every byte that is no letter or digit as `%XX`.
fn item(id: &str) -> String {
    let mut path = format!("{LIST}/");
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() {
            path.push(b.into());
        } else {
            path.push_str(&format!("%{b:02X}"));
        }
    }
    path
}

fn is_new_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    text.len() == 25
        && bytes.next() == Some(b'c')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_secret(text: &str) -> bool {
    let key = text.strip_prefix("whsec_");
    let base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/';
    key.is_some_and(|key| key.len() == 32 && key.bytes().all(base64))
}

/// What is made at random as a word, and each moment as `@` and its age: as the recording has it.
fn shown(answer: &str, start: i64) -> String {
    let word = |part: &str| {
        if is_secret(part) {
            "SECRET".to_owned()
        } else if is_new_id(part) {
            "ID".to_owned()
        } else if part.len() == 24
            && part.ends_with('Z')
            && let Ok(at) = js_compat::date::parse(part)
        {
            match start - at as i64 {
                -3_599_999..=0 => "@new".to_owned(),
                age => format!("@{age}"),
            }
        } else {
            part.to_owned()
        }
    };
    let parts: Vec<String> = answer.split('"').map(word).collect();
    parts.join("\"")
}

/// The auth server's own row for the session of each person, which the functions of the database ask for.
const SESSIONS: &str = r#"DELETE FROM auth.sessions; INSERT INTO auth.users (id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
    INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile""#;

async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(owner).await.unwrap();
}

/// The table signs with the secret its maker was shown.
async fn check_secret(owner: &mut PgConnection, answer: &str) {
    let answer: Value = serde_json::from_str(answer).unwrap();
    let kept: String = sqlx::query_scalar(r#"SELECT secret FROM "WebhookEndpoint" WHERE id = $1"#)
        .bind(answer["webhook"]["id"].as_str())
        .fetch_one(owner)
        .await
        .unwrap();
    assert_eq!(answer["webhook"]["secret"], kept);
}

type Left = (
    String,
    String,
    String,
    String,
    String,
    bool,
    i32,
    Option<String>,
    Option<DbTime>,
    DbTime,
);

/// The database's time, which its functions write.
async fn clock(owner: &mut PgConnection) -> i64 {
    let now: DbTime = sqlx::query_scalar("SELECT clock_timestamp() AT TIME ZONE 'UTC'")
        .fetch_one(owner)
        .await
        .unwrap();
    now.millis()
}

async fn left(owner: &mut PgConnection, start: i64) -> Vec<Value> {
    let rows: Vec<Left> = sqlx::query_as(
        r#"SELECT id, "sellerId", url, events, secret, enabled, "failureCount", "lastError", "lastDeliveryAt", "createdAt" FROM "WebhookEndpoint"
        ORDER BY "createdAt", id"#,
    )
    .fetch_all(owner)
    .await
    .unwrap();
    let when = |at: Option<DbTime>| match at.map(DbTime::millis) {
        None => Value::Null,
        Some(at) if (start..start + 3_600_000).contains(&at) => json!("now"),
        Some(at) => json!(start - at),
    };
    let row = |(id, shop, url, events, secret, enabled, failures, error, last, made): Left| {
        let id = if is_new_id(&id) { "ID" } else { &id };
        let secret = if is_secret(&secret) {
            "SECRET"
        } else {
            &secret
        };
        let (last, made) = (when(last), when(Some(made)));
        json!([
            id, shop, url, events, secret, enabled, failures, error, last, made
        ])
    };
    rows.into_iter().map(row).collect()
}

const FAULTS: [(&str, &str, &str); 2] = [
    (
        "table",
        r#"ALTER TABLE "WebhookEndpoint" RENAME TO "WebhookEndpoint_x""#,
        r#"ALTER TABLE "WebhookEndpoint_x" RENAME TO "WebhookEndpoint""#,
    ),
    (
        "gone",
        r#"CREATE FUNCTION gone() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
        IF TG_OP = 'INSERT' THEN NEW."sellerId" := 'gone'; RETURN NEW; END IF; RETURN NULL; END $$;
        CREATE TRIGGER gone BEFORE INSERT OR UPDATE OR DELETE ON "WebhookEndpoint" FOR EACH ROW EXECUTE FUNCTION gone()"#,
        r#"DROP TRIGGER gone ON "WebhookEndpoint"; DROP FUNCTION gone()"#,
    ),
];

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn database() -> String {
    let url = std::env::var("AREA_WEBHOOKS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// Who the routes log in as: the role with only the grants of these routes, if `oracle/grants.sh` made one.
fn login(url: &str) -> String {
    std::env::var("AREA_WEBHOOKS_1_LOGIN").unwrap_or_else(|_| url.to_owned())
}

/// Nine are there and four come at the same moment: one gets the last place. TypeScript counts under the same lock.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn of_several_at_the_limit_one_is_registered() {
    let _one = ONE_AT_A_TIME.lock().await;
    let url = database();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let setup: Value = serde_json::from_str(CASES[0].lines().next().unwrap()).unwrap();
    run(&mut owner, setup["setup"].as_str().unwrap()).await;
    run(&mut owner, SESSIONS).await;
    run(
        &mut owner,
        r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, events, secret) SELECT 'w' || n, 's1', 'https://8.8.8.8/', '*', 'x' FROM generate_series(1, 9) n"#,
    )
    .await;
    let auth = auth_server().await;
    let routes = routes_on(&login(&url), Some(&auth), "http://127.0.0.1:1");
    let one = token("1");
    let headers = [(header::AUTHORIZATION, &*one)];
    let post = || {
        let body = r#"{"url":"https://8.8.8.8/hook"}"#;
        send(&routes, Method::POST, LIST, &headers, body)
    };
    // The table can be counted and not written until all four have had the time to count nine.
    let mut holder = PgConnection::connect(&url).await.unwrap();
    let mut held = holder.begin().await.unwrap();
    sqlx::query(r#"LOCK TABLE "WebhookEndpoint" IN EXCLUSIVE MODE"#)
        .execute(&mut *held)
        .await
        .unwrap();
    let release = async {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        held.commit().await.unwrap();
    };
    let (a, b, c, d, ()) = tokio::join!(post(), post(), post(), post(), release);
    let mut statuses = [a.0, b.0, c.0, d.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 400, 400, 400]);
    for (status, _, body) in [a, b, c, d] {
        if status == 400 {
            assert_eq!(body, r#"{"error":"too_many_webhooks","max":10}"#);
        }
    }
    assert_eq!(left(&mut owner, 0).await.len(), 10);
}

/// `AREA_WEBHOOKS_1_DB` is `W/bin/fleetdb area-webhooks-1`. `AREA_WEBHOOKS_1_FULL` may name the unpacked `oracle/full`: then its cases follow.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let _one = ONE_AT_A_TIME.lock().await;
    let url = database();
    let full = std::env::var("AREA_WEBHOOKS_1_FULL").ok();
    let full = full.map_or_else(String::new, |path| std::fs::read_to_string(path).unwrap());
    let text = CASES.concat() + &full;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let auth = auth_server().await;
    let routes = routes_on(&login(&url), Some(&auth), "http://127.0.0.1:1");
    let (mut count, mut decided) = (0, 0);
    for line in text.lines() {
        // The people, at the start of each recording.
        if line.starts_with(r#"{"setup""#) {
            let setup: Value = serde_json::from_str(line).unwrap();
            run(&mut owner, setup["setup"].as_str().unwrap()).await;
            run(&mut owner, SESSIONS).await;
            continue;
        }
        count += 1;
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, r#"DELETE FROM "WebhookEndpoint""#).await;
        let start = clock(&mut owner).await;
        let ago = |age: i64| DbTime::from_millis(start - age).unwrap();
        for (id, shop, url, events, enabled, failures, error, last, age) in &case.rows {
            sqlx::query(
                r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, events, secret, enabled, "failureCount", "lastError", "lastDeliveryAt", "createdAt")
                VALUES ($1, $2, $3, $4, 'of ' || $1, $5, $6, $7, $8, $9)"#,
            )
            .bind(id)
            .bind(shop)
            .bind(url)
            .bind(events)
            .bind(enabled)
            .bind(failures)
            .bind(error)
            .bind(last.map(ago))
            .bind(ago(*age))
            .execute(&mut owner)
            .await
            .unwrap();
        }
        let before = left(&mut owner, start).await;
        let fault = FAULTS
            .iter()
            .find(|(name, ..)| case.fault.as_deref() == Some(name));
        assert_eq!(fault.is_some(), case.fault.is_some());
        if let Some((_, begin, _)) = fault {
            run(&mut owner, begin).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        let differs = case.steps.iter().any(|step| step.decided.is_some());
        for (step, recorded) in case.steps.iter().zip(case.answers) {
            let what = format!("{}: {step:?}", case.name);
            let authorization = step.who.as_deref().map(token);
            let headers: Vec<_> = authorization
                .iter()
                .map(|token| (header::AUTHORIZATION, &**token))
                .collect();
            let body: Bytes = match &step.hex {
                Some(hex) => {
                    let pairs = hex.as_bytes().chunks(2).map(|pair| {
                        u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                    });
                    pairs.collect()
                }
                None => step.body.clone().unwrap_or_default().into(),
            };
            let path = step.id.as_deref().map_or_else(|| LIST.to_owned(), item);
            let method = step.method.parse().unwrap();
            let (status, head, body) = send(&routes, method, &path, &headers, body).await;
            if status == 201 {
                check_secret(&mut owner, &body).await;
            }
            let named = |name| Some(head.get(name)?.to_str().unwrap().to_owned());
            let (kind, cache) = (named(header::CONTENT_TYPE), named(header::CACHE_CONTROL));
            let answer = (status, shown(&body, start), kind, cache);
            if let Some((status, body)) = &step.decided {
                assert_ne!(
                    (*status, body),
                    (recorded.0, &recorded.1),
                    "{what}: nothing to decide"
                );
                assert_eq!((answer.0, &answer.1), (*status, body), "{what}");
                decided += 1;
            } else {
                assert_eq!(answer, recorded, "{what}");
            }
        }
        if let Some((_, _, end)) = fault {
            run(&mut owner, end).await;
        }
        let expected = if differs { before } else { case.left };
        assert_eq!(left(&mut owner, start).await, expected, "{}", case.name);
    }
    assert!(count >= 200 && decided >= 13, "{count} cases, {decided}");

    // Beyond what TypeScript reads and what an address can hold: nothing is made, changed or removed.
    run(&mut owner, r#"DELETE FROM "WebhookEndpoint""#).await;
    let headers = [(header::AUTHORIZATION, &*token("1"))];
    let long = " ".repeat(JSON_BODY_CAP + 1);
    let (status, _, body) = send(&routes, Method::POST, LIST, &headers, long).await;
    assert_eq!((status, &*body), (400, r#"{"error":"url_required"}"#));
    for method in [Method::GET, Method::PATCH, Method::DELETE] {
        let path = "/api/webhooks/%FF";
        let (status, _, body) = send(&routes, method, path, &headers, "").await;
        assert_eq!((status, &*body), (404, NOT_FOUND));
    }
    assert_eq!(left(&mut owner, 0).await, [Value::Null; 0]);
}
