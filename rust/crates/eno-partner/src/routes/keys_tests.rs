//! Answers and rows of both files, recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`); here
//! a stand-in auth server names the person of the token.

use std::net::Ipv4Addr;

use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use eno_oauth::auth::hash_api_key;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::{super::keys_id, *};

const CASES: [&str; 3] = [
    include_str!("../../tests/fixtures/area-keys-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-keys-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-keys-1-random.jsonl"),
];
const LIST: &str = "/api/keys";
const ONE: &str = "/api/keys/k1";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
/// And one more character, which names the person.
const PEOPLE: &str = "00000000-0000-4000-8000-00000000000";
const ONLY_BUSINESS: &str = r#"{"error":"business_only"}"#;
const ONLY_BUSINESS_LIST: &str = r#"{"error":"business_only","keys":[]}"#;

/// Id, shop, name, prefix, scopes, age in ms, age of the last use, revoked: null, "pending" or an age.
type Row = (
    String,
    Option<String>,
    String,
    String,
    String,
    i64,
    Option<i64>,
    Value,
);

#[derive(Deserialize)]
struct Case {
    name: String,
    rows: Vec<Row>,
    steps: Vec<Step>,
    #[serde(default)]
    broken: bool,
    answers: Vec<(u16, String)>,
    /// Id, shop, person, name, scopes, made, last used, revoked of each row, the oldest first.
    left: Vec<Value>,
}

#[derive(Deserialize)]
struct Step {
    who: Option<String>,
    /// `null` is a POST without a body; left out, no POST.
    #[serde(default, deserialize_with = "present")]
    body: Option<Option<String>>,
    hex: Option<String>,
    id: Option<String>,
    /// Our answer where a decision differs from TypeScript. It changes no row.
    decided: Option<(u16, String)>,
}

fn present<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(from).map(Some)
}

/// What says who asks: the last letter of the signature is the last one of the person's id.
fn token(who: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": format!("{PEOPLE}{who}") });
    format!(
        "{}.{}.sig{who}",
        part(json!({ "alg": "HS256" })),
        part(claims)
    )
}

/// A server on this machine: `answer` makes the reply from the head of the request.
async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let answer = answer(&String::from_utf8(got).unwrap());
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(more: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 200 OK\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

async fn auth_server() -> String {
    auth_server_of(None).await
}

/// `confirmed`: when each person has confirmed a phone number.
async fn auth_server_of(confirmed: Option<&'static str>) -> String {
    server(move |head| {
        let who = head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let ours = name.eq_ignore_ascii_case("authorization") && value.contains(".sig");
            ours.then(|| value.chars().last())?
        });
        let id = format!("{PEOPLE}{}", who.unwrap());
        let user = json!({
            "id": id, "email": "a@eno.vn", "phone": "84900000000", "phone_confirmed_at": confirmed
        });
        reply("", &user.to_string())
    })
    .await
}

fn routes_on(database: &str, auth: Option<&str>, next: &str) -> Router {
    routes_with(cx_on(database, auth, next))
}

fn routes_with(cx: Cx) -> Router {
    routes().merge(keys_id::routes()).with_state(cx)
}

fn cx_on(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let mut settings = Vec::new();
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), "k".into()));
    }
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

const ALL: [(Method, &str, &str); 3] = [
    (Method::GET, LIST, ONLY_BUSINESS_LIST),
    (Method::POST, LIST, ONLY_BUSINESS),
    (Method::DELETE, ONE, ONLY_BUSINESS),
];

#[tokio::test]
async fn a_guest_is_told_that_this_is_for_a_business() {
    let auth = auth_server().await;
    let signed_in = format!("Bearer {}", token("1"));
    let with = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let without = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    for (method, path, expected) in ALL {
        for (routes, authorization) in [
            (&with, None),
            (&with, Some("bearer x.y.z")),
            (&without, Some(&*signed_in)),
        ] {
            let headers: Vec<_> = authorization
                .map(|token| (header::AUTHORIZATION, token))
                .into_iter()
                .collect();
            let (status, head, body) = send(routes, method.clone(), path, &headers, "{").await;
            assert_eq!((status, &*body), (403, expected), "{method}");
            assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
            assert!(!head.contains_key(header::SET_COOKIE));
        }
    }
}

#[tokio::test]
async fn a_database_that_is_down_is_nexts_empty_500() {
    let auth = auth_server().await;
    let routes = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let authorization = format!("Bearer {}", token("1"));
    let headers = [(header::AUTHORIZATION, &*authorization)];
    for (method, path, _) in ALL {
        let (status, head, body) = send(&routes, method, path, &headers, "{}").await;
        assert_eq!((status, &*body), (500, ""), "{path}");
        assert!(!head.contains_key(header::CONTENT_TYPE));
    }
}

#[tokio::test]
async fn each_route_has_the_methods_of_its_file() {
    let routes = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    for (path, allow, wrong) in [
        (
            LIST,
            "GET, HEAD, OPTIONS, POST",
            vec![Method::PUT, Method::PATCH, Method::DELETE],
        ),
        (
            ONE,
            "DELETE, OPTIONS",
            vec![
                Method::GET,
                Method::HEAD,
                Method::POST,
                Method::PUT,
                Method::PATCH,
            ],
        ),
    ] {
        for method in wrong {
            let (status, _, body) = send(&routes, method.clone(), path, &[], "").await;
            assert_eq!((status, &*body), (405, ""), "{method} {path}");
        }
        let (status, head, _) = send(&routes, Method::OPTIONS, path, &[], "").await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow);
    }
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = move |_: &str| reply(&format!("Set-Cookie: {cleared}\r\n"), r#"{"userId":null}"#);
    let next = server(next).await;
    let auth = auth_server().await;
    let routes = routes_on(NOWHERE, Some(&auth), &next);
    let session = json!({
        "access_token": token("1"), "refresh_token": "r", "expires_at": 1_000,
        "token_type": "bearer", "user": { "id": format!("{PEOPLE}1") }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    let cookie = format!("sb-127-auth-token=base64-{session}");
    for (method, path, expected) in ALL {
        let headers = [(header::COOKIE, &*cookie)];
        let (status, head, body) = send(&routes, method, path, &headers, "").await;
        assert_eq!((status, &*body), (403, expected));
        assert_eq!(head[header::SET_COOKIE], cleared);
    }
}

/// The address of a key, every byte that is no letter or digit as `%XX`.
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

/// What is made at random as a word, and each moment as `@` and its age: as the recording has it.
fn shown(answer: &str, start: i64) -> String {
    let key = |part: &str, long: usize| {
        let body = part.strip_prefix("eno_live_");
        body.is_some_and(|b| b.len() == long && b.bytes().all(|b| b.is_ascii_alphanumeric()))
    };
    let word = |part: &str| {
        if key(part, 32) {
            "SECRET".to_owned()
        } else if key(part, 7) {
            "PREFIX".to_owned()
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

fn is_new_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    text.len() == 25
        && bytes.next() == Some(b'c')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(owner).await.unwrap();
}

/// What the table keeps of a new key opens it.
async fn check_secret(owner: &mut PgConnection, answer: &str) {
    let answer: Value = serde_json::from_str(answer).unwrap();
    let field = |name: &str| answer["key"][name].as_str().unwrap();
    let hash: String = sqlx::query_scalar(
        r#"SELECT "hashedKey" FROM "ApiKey" WHERE id = $1 AND prefix = $2 AND "createdAt" = $3::text::timestamptz AT TIME ZONE 'UTC'"#,
    )
    .bind(field("id"))
    .bind(field("prefix"))
    .bind(field("createdAt"))
    .fetch_one(owner)
    .await
    .unwrap();
    assert_eq!(hash, hash_api_key(field("secret")));
    assert_eq!(field("prefix"), &field("secret")[..16]);
}

type Left = (
    String,
    Option<String>,
    String,
    String,
    String,
    DbTime,
    Option<DbTime>,
    Option<DbTime>,
);

async fn left(owner: &mut PgConnection, start: i64) -> Vec<Value> {
    let rows: Vec<Left> = sqlx::query_as(
        r#"SELECT id, "sellerId", right("profileId"::text, 1), name, scopes, "createdAt", "lastUsedAt", "revokedAt" FROM "ApiKey"
        ORDER BY "createdAt", id"#,
    )
    .fetch_all(owner)
    .await
    .unwrap();
    let when = |at: Option<DbTime>| match at.map(DbTime::millis) {
        None => Value::Null,
        Some(0) => json!("pending"),
        Some(at) if (start..start + 3_600_000).contains(&at) => json!("now"),
        Some(at) => json!(start - at),
    };
    let row = |(id, shop, who, name, scopes, made, used, revoked): Left| {
        let id = if is_new_id(&id) { "ID" } else { &id };
        json!([
            id,
            shop,
            who,
            name,
            scopes,
            when(Some(made)),
            when(used),
            when(revoked)
        ])
    };
    rows.into_iter().map(row).collect()
}

/// Triggers play a key and a shop that go away between two statements of one request, where TypeScript throws: `oracle/gone.ts`.
async fn a_key_or_shop_gone_meanwhile_is_a_500(owner: &mut PgConnection, routes: &Router) {
    run(owner, r#"DELETE FROM "ApiKey";
        INSERT INTO "ApiKey" (id, "profileId", "sellerId", name, prefix, "hashedKey", scopes)
        VALUES ('k1', '00000000-0000-4000-8000-000000000001', 's1', 'K', 'p', 'h', 'listings:read');
        CREATE FUNCTION gone() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
        IF TG_OP = 'UPDATE' THEN RETURN NULL; END IF; NEW."sellerId" := 'gone'; RETURN NEW; END $$;
        CREATE TRIGGER gone BEFORE INSERT OR UPDATE ON "ApiKey" FOR EACH ROW EXECUTE FUNCTION gone()"#).await;
    let authorization = format!("Bearer {}", token("1"));
    let headers = [(header::AUTHORIZATION, &*authorization)];
    let revoked = send(routes, Method::DELETE, ONE, &headers, "").await;
    let made = send(routes, Method::POST, LIST, &headers, "{}").await;
    run(
        owner,
        r#"DROP TRIGGER gone ON "ApiKey"; DROP FUNCTION gone()"#,
    )
    .await;
    for (status, _, body) in [revoked, made] {
        assert_eq!((status, &*body), (500, ""));
    }
    let rows: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "ApiKey""#)
        .fetch_one(owner)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

/// About whom, type, points, reason, by whom.
type Event = (Uuid, String, i32, Option<String>, Option<Uuid>);

/// Asking who somebody is adds the points for a phone confirmed after the account was made, whatever is answered. The scores and rows are those
/// of TypeScript: `oracle/credit.ts`.
async fn a_confirmed_phone_is_credited(owner: &mut PgConnection, url: &str) {
    let trusted = Some("2026-08-17T23:59:59Z");
    let id = format!("{PEOPLE}e");
    let given = r#"INSERT INTO "TrustEvent" (id, "subjectProfileId", type, delta, reason) SELECT 'before', id, 'manual_adjust', 10, 'phone_verified' FROM "Profile""#;
    for (confirmed, score, before, score_after, events) in [
        (trusted, 60, false, 75, 1),
        (trusted, 60, true, 60, 1),
        (trusted, 69, false, 75, 1),
        (trusted, 70, false, 70, 0),
        (Some("2026-08-18T00:00:00Z"), 60, false, 60, 0),
        (Some("2026-12-01T00:00:00Z"), 60, false, 60, 0),
        (None, 60, false, 60, 0),
    ] {
        let auth = auth_server_of(confirmed).await;
        for (method, path, refusal) in ALL {
            run(owner, r#"DELETE FROM "Seller"; DELETE FROM "Profile""#).await;
            run(owner, &format!(
                r#"INSERT INTO "Profile" (id, "accountType", "trustScore", "unsubscribeToken", "updatedAt", "lastSeenAt")
                VALUES ('{id}', 'individual', {score}, 'te', now(), now() + interval '1 day')"#
            )).await;
            if before {
                run(owner, given).await;
            }
            let cx = cx_on(url, Some(&auth), "http://127.0.0.1:1");
            let db = cx.db.clone();
            let authorization = format!("Bearer {}", token("e"));
            let headers = [(header::AUTHORIZATION, &*authorization)];
            let what = format!("{method} {confirmed:?} {score} {before}");
            let (status, _, body) = send(&routes_with(cx), method, path, &headers, "{}").await;
            assert_eq!((status, &*body), (403, refusal), "{what}");
            // Ends when the work after the answer is done.
            assert!(db.shutdown(std::time::Duration::from_secs(10)).await);
            let left: i32 = sqlx::query_scalar(r#"SELECT "trustScore" FROM "Profile""#)
                .fetch_one(&mut *owner)
                .await
                .unwrap();
            assert_eq!(left, score_after, "{what}");
            let rows: Vec<Event> = sqlx::query_as(
                r#"SELECT "subjectProfileId", type, delta, reason, "actorId" FROM "TrustEvent""#,
            )
            .fetch_all(&mut *owner)
            .await
            .unwrap();
            let event = (
                id.parse().unwrap(),
                "manual_adjust".to_owned(),
                10,
                Some("phone_verified".to_owned()),
                None,
            );
            assert_eq!(rows, vec![event; events], "{what}");
        }
    }
}

/// `AREA_KEYS_1_DB` is `W/bin/fleetdb area-keys-1`. `AREA_KEYS_1_FULL` may name the unpacked `oracle/full`: then its cases follow.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_KEYS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let full = std::env::var("AREA_KEYS_1_FULL").ok();
    let full = full.map_or_else(String::new, |path| std::fs::read_to_string(path).unwrap());
    let text = CASES.concat() + &full;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut lines = text.lines();
    let setup: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    run(&mut owner, setup["setup"].as_str().unwrap()).await;
    let auth = auth_server().await;
    let routes = routes_on(&url, Some(&auth), "http://127.0.0.1:1");
    let (mut count, mut decided) = (0, 0);
    for line in lines {
        // The full recording begins with the same people.
        if line.starts_with(r#"{"setup""#) {
            continue;
        }
        count += 1;
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, r#"DELETE FROM "ApiKey""#).await;
        let start = DbTime::now().millis();
        let ago = |age: i64| DbTime::from_millis(start - age).unwrap();
        for (id, shop, name, prefix, scopes, age, used, revoked) in &case.rows {
            let revoked = match revoked {
                Value::Null => None,
                Value::String(_) => Some(pending_at()),
                age => Some(ago(age.as_i64().unwrap())),
            };
            sqlx::query(
                r#"INSERT INTO "ApiKey" (id, "profileId", "sellerId", name, prefix, "hashedKey", scopes, "createdAt", "lastUsedAt", "revokedAt")
                VALUES ($1, $2::text::uuid, $3, $4, $5, $5, $6, $7, $8, $9)"#,
            )
            .bind(id)
            .bind(format!("{PEOPLE}1"))
            .bind(shop)
            .bind(name)
            .bind(prefix)
            .bind(scopes)
            .bind(ago(*age))
            .bind(used.map(ago))
            .bind(revoked)
            .execute(&mut owner)
            .await
            .unwrap();
        }
        let before = left(&mut owner, start).await;
        if case.broken {
            run(&mut owner, r#"ALTER TABLE "ApiKey" RENAME TO "ApiKey_x""#).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        let differs = case.steps.iter().any(|step| step.decided.is_some());
        for (step, recorded) in case.steps.iter().zip(&case.answers) {
            let what = format!(
                "{}: {:?} {:?} {:?}",
                case.name, step.who, step.body, step.id
            );
            let authorization = step
                .who
                .as_ref()
                .map(|who| format!("Bearer {}", token(who)));
            let headers: Vec<_> = authorization
                .iter()
                .map(|token| (header::AUTHORIZATION, &**token))
                .collect();
            let bytes = |hex: &String| -> Bytes {
                let pairs = hex.as_bytes().chunks(2).map(|pair| {
                    u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                });
                pairs.collect()
            };
            let body = match (&step.hex, &step.body) {
                (Some(hex), _) => Some(bytes(hex)),
                (None, Some(body)) => Some(Bytes::from(body.clone().unwrap_or_default())),
                (None, None) => None,
            };
            let (method, path) = match (&step.id, &body) {
                (Some(id), _) => (Method::DELETE, item(id)),
                (None, Some(_)) => (Method::POST, LIST.to_owned()),
                (None, None) => (Method::GET, LIST.to_owned()),
            };
            let (status, head, body) =
                send(&routes, method, &path, &headers, body.unwrap_or_default()).await;
            if status == 500 {
                assert!(!head.contains_key(header::CONTENT_TYPE), "{what}");
            } else {
                assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE, "{what}");
            }
            if status == 201 {
                check_secret(&mut owner, &body).await;
            }
            let answer = (status, shown(&body, start));
            if let Some(ours) = &step.decided {
                assert_ne!(ours, recorded, "{what}: nothing to decide");
                decided += 1;
            }
            assert_eq!(&answer, step.decided.as_ref().unwrap_or(recorded), "{what}");
        }
        if case.broken {
            run(&mut owner, r#"ALTER TABLE "ApiKey_x" RENAME TO "ApiKey""#).await;
        }
        let expected = if differs { before } else { case.left };
        assert_eq!(left(&mut owner, start).await, expected, "{}", case.name);
    }
    assert!(count >= 190 && decided >= 15, "{count} cases, {decided}");

    // Beyond what TypeScript reads and what an address can hold: nothing is made, nothing is revoked.
    run(&mut owner, r#"DELETE FROM "ApiKey""#).await;
    let authorization = format!("Bearer {}", token("1"));
    let headers = [(header::AUTHORIZATION, &*authorization)];
    let long = " ".repeat(BODY_CAP + 1);
    let (status, _, body) = send(&routes, Method::POST, LIST, &headers, long).await;
    assert_eq!((status, &*body), (400, r#"{"error":"bad_request"}"#));
    let (status, _, body) = send(&routes, Method::DELETE, "/api/keys/%FF", &headers, "").await;
    assert_eq!((status, &*body), (404, r#"{"error":"not_found"}"#));
    assert_eq!(left(&mut owner, 0).await, [Value::Null; 0]);

    a_key_or_shop_gone_meanwhile_is_a_500(&mut owner, &routes).await;
    a_confirmed_phone_is_credited(&mut owner, &url).await;
}
