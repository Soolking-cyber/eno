//! All routes of one listing (`eno-listings` `id_*.rs`, `eno-imports` `listings_id_goplus_link.rs` and this file) against what TypeScript
//! answered and left behind on equal rows (`oracle/route.ts` of the unit), through the real routers, with an auth server of this machine.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    http::Method,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use eno_listings::routes::{
    id_buyers, id_contact, id_sale_confirmation, id_save, id_sold, id_status, own_takedown,
};
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt as _;

use super::*;

const WORLD: &str = include_str!("../../tests/fixtures/one-listing-world.sql");
/// How many days ago a moment was. The fixed ones of October were 89 days old when this was recorded.
const STATE: &str = include_str!("../../tests/fixtures/one-listing-state.sql");
const CASES: [&str; 12] = [
    include_str!("../../tests/fixtures/one-listing-1.jsonl"),
    include_str!("../../tests/fixtures/one-listing-2.jsonl"),
    include_str!("../../tests/fixtures/one-listing-3.jsonl"),
    include_str!("../../tests/fixtures/one-listing-4.jsonl"),
    include_str!("../../tests/fixtures/one-listing-5.jsonl"),
    include_str!("../../tests/fixtures/one-listing-6.jsonl"),
    include_str!("../../tests/fixtures/one-listing-7.jsonl"),
    include_str!("../../tests/fixtures/one-listing-8.jsonl"),
    include_str!("../../tests/fixtures/one-listing-9.jsonl"),
    include_str!("../../tests/fixtures/one-listing-10.jsonl"),
    include_str!("../../tests/fixtures/one-listing-11.jsonl"),
    include_str!("../../tests/fixtures/one-listing-12.jsonl"),
];
/// `scripts/rust-login-reads.sql` makes it on the live database.
const DESKS: &str = r#"CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text LANGUAGE sql STABLE AS $$
 SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id $$"#;
const EMPTY: &str = r#"SET session_replication_role = replica; TRUNCATE "Profile","Category","Seller","Listing","Conversation","Message","Notification","ForumUserBlock","ContactReveal","Handle","PartnerPurchaseLink","TeacherProfile","PriceStat","Review","Report","TrustEvent","StorageTombstone","compliance_audit","rl_window","Translation" CASCADE; SET session_replication_role = origin"#;

/// Where Rust answers something else on purpose: a buyer's id in capitals is the same buyer, who is asked like any other and whose "no" stays
/// (TypeScript keeps a second person in the history, does not know its own buyer again and takes the question back), and a number only
/// JavaScript reads is a bad body.
const ON_PURPOSE: [&str; 11] = [
    "sold in capitals step 0",
    "sold in capitals bells",
    "sold in capitals limits",
    "sold in capitals listings",
    "sold capitals after a no step 1",
    "sold capitals after a no limits",
    "sold capitals after a no listings",
    "sold price 1e400 step 0",
    "sold price 1e400 bells",
    "sold price 1e400 limits",
    "sold price 1e400 listings",
];

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    steps: Vec<Step>,
    after: Option<String>,
    answers: Vec<Said>,
    state: Value,
}

/// Status, `Cache-Control`, `X-Robots-Tag`, whether there is `Retry-After`, the body.
type Said = (u16, Option<String>, Option<String>, bool, String);

#[derive(Deserialize)]
struct Step {
    m: String,
    r: String,
    id: Option<String>,
    q: Option<String>,
    who: Option<Person>,
    body: Option<String>,
    #[serde(default)]
    h: Map<String, Value>,
    sql: Option<String>,
}

#[derive(Deserialize)]
struct Person {
    id: String,
    by: String,
}

/// An auth server on this machine: the user of a token is the one its claims name. It is Next too, which gives whoever comes with an
/// ended session one of [`BUYER`]'s that has not, and knows whoever is shown to it.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            let (mut cookie, mut told) = (String::new(), None);
            let shown = head.starts_with("POST /api/internal/session ");
            if shown && head.contains(&session(BUYER, 1)) {
                cookie = format!("Set-Cookie: {}; Path=/\r\n", session(BUYER, LATER));
                told = Some(json!({ "userId": BUYER }));
            }
            let claims = head
                .split_once("earer ")
                .or_else(|| head.split_once(r#""access_token":""#))
                .and_then(|(_, rest)| rest.split('.').nth(1))
                .map(base64::decode_lenient)
                .unwrap_or_default();
            let claims: Value = serde_json::from_slice(&claims).unwrap_or_default();
            let user = json!({ "id": claims["sub"], "email": claims["email"], "app_metadata": {} });
            if shown && told.is_none() {
                assert!(claims["sub"].is_string(), "{head}");
                told = Some(json!({ "userId": claims["sub"] }));
            }
            let user = told.unwrap_or(user);
            let (user, size) = (user.to_string(), user.to_string().len());
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n{cookie}Content-Length: {size}\r\n\r\n{user}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

/// Of the world: whom the seller of `l1` has answered in the cases about the phone number.
const BUYER: &str = "00000000-0000-4000-8000-00000000bbbb";
const LATER: u64 = 4_102_444_800;

/// The cookie of a session that ends then.
fn session(id: &str, ends: u64) -> String {
    let session = json!({ "access_token": token(id), "refresh_token": "r", "expires_at": ends });
    format!("sb-127-auth-token={session}")
}

/// A token only the auth server can judge, made here so that no key-shaped text is kept in a file.
fn token(id: &str) -> String {
    let email = if id.ends_with("aaaa") {
        "admin@example.test"
    } else {
        "somebody@example.test"
    };
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    // A session with the id of the person.
    let claims = json!({ "sub": id, "email": email, "exp": LATER, "session_id": id });
    format!("{}.{}.c2ln", part(json!({ "alg": "HS256" })), part(claims))
}

fn with_settings(url: &str, auth: &str, next: &str, fetch: &Fetch) -> Cx {
    let settings = [
        ("NODE_ENV", "production"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("CONTACT_IP_SALT", "salt"),
    ];
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    Cx {
        db,
        fetch: fetch.clone(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
        )),
    }
}

fn server(url: &str, auth: &str, next: &str, fetch: &Fetch) -> (Router, Db) {
    let cx = with_settings(url, auth, next, fetch);
    let db = cx.db.clone();
    let routes = routes()
        .merge(id_buyers::routes())
        .merge(id_contact::routes())
        .merge(id_sale_confirmation::routes())
        .merge(id_save::routes())
        .merge(id_sold::routes())
        .merge(id_status::routes())
        .merge(eno_imports::routes::listings_id_goplus_link::routes());
    (routes.with_state(cx), db)
}

/// What the service mounts: its login may write no listing.
fn own_server(url: &str, auth: &str, fetch: &Fetch, to_next: fn() -> Response) -> (Router, Db) {
    let cx = with_settings(url, auth, auth, fetch);
    let db = cx.db.clone();
    (own_takedown::routes(to_next).with_state(cx), db)
}

fn request(step: &Step) -> Request {
    let id = js_compat::url::encode_component(step.id.as_deref().unwrap_or("l1"));
    let route = if step.r.is_empty() { "" } else { "/" };
    let query = step.q.as_deref().unwrap_or_default();
    let mut request = Request::builder()
        .method(Method::from_bytes(step.m.as_bytes()).unwrap())
        .uri(format!("/api/listings/{id}{route}{}{query}", step.r));
    let mut ip = "203.0.113.9";
    for (name, value) in &step.h {
        let value = value.as_str().unwrap();
        if name == "x-test-ip" {
            ip = value;
        } else {
            request = request.header(name, value);
        }
    }
    if let Some(who) = &step.who {
        request = if who.by == "cookie" {
            request.header(header::COOKIE, session(&who.id, LATER))
        } else {
            request.header(header::AUTHORIZATION, format!("Bearer {}", token(&who.id)))
        };
    }
    let body = Body::from(step.body.clone().unwrap_or_default());
    let mut request = request.body(body).unwrap();
    request.extensions_mut().insert(ClientIp(ip.into()));
    request
}

/// Times that come from the clock of the recording are not compared.
fn comparable(body: &str) -> String {
    let mut body = body.to_owned();
    for (key, end) in [
        (r#""priceDropAt":""#, '"'),
        (r#""dropExpiresAt":""#, '"'),
        (r#""retryAfterSeconds":"#, '}'),
    ] {
        let mut from = 0;
        while let Some(at) = body[from..].find(key) {
            let start = from + at + key.len();
            let stop = start + body[start..].find(end).unwrap();
            body.replace_range(start..stop, "N");
            from = start;
        }
    }
    body
}

/// Numbers by their value: Postgres writes `5` where a driver may read `5.0`.
fn by_value(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(by_value).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), by_value(v))).collect(),
        other => other.clone(),
    }
}

async fn run(db: &mut PgConnection, sql: String) {
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(db).await.unwrap();
}

fn header_of(answer: &Response, name: &str) -> Option<String> {
    let value = answer.headers().get(name)?;
    Some(value.to_str().unwrap().to_owned())
}

/// `AREA_LISTINGS_1_DB="$(fleetdb area-listings-1)"`: it is emptied.
fn database() -> String {
    let url = std::env::var("AREA_LISTINGS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// Until a statement of this database waits for a lock.
async fn waits(owner: &mut PgConnection) {
    let sql = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')";
    while !sqlx::query_scalar::<_, bool>(sql)
        .fetch_one(&mut *owner)
        .await
        .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The session of the request has ended: Next gives a new one, which the answer carries. And whoever leaves while the row of the reveal
/// waits stops nothing: the number is written down and counted, as in Next.
async fn an_ended_session_and_a_visitor_who_leaves(url: &str, auth: &str, fetch: &Fetch) {
    let mut owner = PgConnection::connect(url).await.unwrap();
    let cases = CASES.iter().flat_map(|part| part.lines());
    let mut cases = cases.map(|line| serde_json::from_str::<Case>(line).unwrap());
    let replied = cases.find(|case| case.name == "contact who").unwrap().sql;
    let world = format!("{EMPTY};{WORLD}{}", replied.join(";"));
    let ask = || {
        let mut request = Request::post("/api/listings/l1/contact")
            .header(header::COOKIE, session(BUYER, 1))
            .body(Body::empty())
            .unwrap();
        let ip = ClientIp("203.0.113.9".into());
        request.extensions_mut().insert(ip);
        request
    };
    let counts = r#"SELECT "contactCount", (SELECT count(*)::int FROM "ContactReveal") FROM "Listing" WHERE id = 'l1'"#;

    run(&mut owner, world.clone()).await;
    let (routes, db) = server(url, auth, auth, fetch);
    let answer = routes.oneshot(ask()).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let given = header_of(&answer, "set-cookie").unwrap();
    assert_eq!(given, format!("{}; Path=/", session(BUYER, LATER)));
    assert!(db.shutdown(Duration::from_secs(60)).await);

    run(&mut owner, world).await;
    let (routes, db) = server(url, auth, auth, fetch);
    let mut lock = PgConnection::connect(url).await.unwrap();
    let mut held = lock.begin().await.unwrap();
    sqlx::query(r#"LOCK TABLE "ContactReveal" IN ACCESS EXCLUSIVE MODE"#)
        .execute(&mut *held)
        .await
        .unwrap();
    tokio::select! {
        answer = routes.oneshot(ask()) => panic!("{answer:?}"),
        () = waits(&mut owner) => {}
    }
    held.rollback().await.unwrap();
    assert!(db.shutdown(Duration::from_secs(60)).await);
    let counted: (i32, i32) = sqlx::query_as(counts).fetch_one(&mut owner).await.unwrap();
    assert_eq!(counted, (1, 1));
}

/// `ONLY` names the cases to run.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = database();
    let only = std::env::var("ONLY").unwrap_or_default();
    let auth = auth_server().await;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    run(&mut owner, DESKS.to_owned()).await;
    let fetch = Fetch::public().unwrap();
    an_ended_session_and_a_visitor_who_leaves(&url, &auth, &fetch).await;
    let (mut failed, mut cases) = (Vec::new(), 0);
    for line in CASES.iter().flat_map(|part| part.lines()) {
        let case: Case = serde_json::from_str(line).unwrap();
        if !case.name.starts_with(&only) {
            continue;
        }
        cases += 1;
        run(&mut owner, format!("{EMPTY};{WORLD}{}", case.sql.join(";"))).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (at, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            if let Some(sql) = &step.sql {
                run(&mut owner, sql.clone()).await;
            }
            // A server of its own for each step: shutting it down waits for the work after the answer.
            let (routes, db) = server(&url, &auth, "http://127.0.0.1:1", &fetch);
            let answer = routes.oneshot(request(step)).await.unwrap();
            let status = answer.status().as_u16();
            let cache = header_of(&answer, "cache-control");
            let robots = header_of(&answer, "x-robots-tag");
            let retry = answer.headers().contains_key(header::RETRY_AFTER);
            let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
            let body = comparable(str::from_utf8(&body).unwrap());
            assert!(db.shutdown(Duration::from_secs(60)).await, "{}", case.name);
            let got = (status, cache, robots, retry, body);
            let mut expected = expected.clone();
            expected.4 = comparable(&expected.4);
            if got != expected {
                let what = format!("{} step {at}", case.name);
                failed.push((what, format!("{got:?}\n   != {expected:?}")));
            }
        }
        if let Some(sql) = &case.after {
            run(&mut owner, sql.clone()).await;
        }
        let state: String = sqlx::query_scalar(STATE)
            .fetch_one(&mut owner)
            .await
            .unwrap();
        let state: Value = serde_json::from_str(&state).unwrap();
        for (table, got) in state.as_object().unwrap() {
            let expected = &case.state[table];
            if by_value(got) != by_value(expected) {
                let what = format!("{} {table}", case.name);
                failed.push((what, format!("{got}\n   != {expected}")));
            }
        }
    }
    for expected in ON_PURPOSE.iter().filter(|what| what.starts_with(&only)) {
        let at = failed.iter().position(|(what, _)| what == expected);
        assert!(
            at.is_some(),
            "no difference any more: {expected}, left: {failed:?}"
        );
        failed.remove(at.unwrap());
    }
    let failed: Vec<_> = failed
        .iter()
        .map(|(w, how)| format!("{w}: {how}"))
        .collect();
    assert!(!only.is_empty() || cases == 191, "{cases}");
    assert!(
        failed.is_empty(),
        "{} differences in {cases} cases\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// The same cases by the functions of the login that may not write a listing, with a live session: each step is answered as in TypeScript, or
/// handed on with nothing changed, and then the routes above go on. The rows at the end are those of TypeScript.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn own_takedowns_are_as_in_typescript_or_left_to_next() {
    const SESSIONS: &str = r#"DELETE FROM auth.sessions; INSERT INTO auth.users (id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
        INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile"; DELETE FROM listing_note; DELETE FROM listing_down"#;
    const HANDED: &str = "x-handed-on";
    let url = database();
    let auth = auth_server().await;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    run(&mut owner, DESKS.to_owned()).await;
    let fetch = Fetch::public().unwrap();
    let (mut failed, mut cases, mut here, mut handed) = (Vec::new(), 0, 0, 0);
    let ours = |step: &Step| {
        matches!(
            (&*step.m, &*step.r),
            ("POST", "status" | "sold") | ("DELETE", "")
        )
    };
    for line in CASES.iter().flat_map(|part| part.lines()) {
        let case: Case = serde_json::from_str(line).unwrap();
        if !case.steps.iter().any(ours) {
            continue;
        }
        cases += 1;
        let world = format!("{EMPTY};{WORLD}{};{SESSIONS}", case.sql.join(";"));
        run(&mut owner, world).await;
        for (at, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            if let Some(sql) = &step.sql {
                run(&mut owner, sql.clone()).await;
            }
            let (whole, db) = server(&url, &auth, &auth, &fetch);
            let mut answer = None;
            if ours(step) {
                let (own, db) = own_server(&url, &auth, &fetch, || {
                    ([(HANDED, "yes")], Body::empty()).into_response()
                });
                let before = left(&mut owner).await;
                let got = own.oneshot(request(step)).await.unwrap();
                assert!(db.shutdown(Duration::from_secs(60)).await, "{}", case.name);
                if got.headers().contains_key(HANDED) {
                    handed += 1;
                    assert_eq!(left(&mut owner).await, before, "{} step {at}", case.name);
                } else {
                    here += 1;
                    answer = Some(got);
                }
            }
            let answer = match answer {
                Some(answer) => answer,
                None => whole.oneshot(request(step)).await.unwrap(),
            };
            let status = answer.status().as_u16();
            let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
            let body = comparable(str::from_utf8(&body).unwrap());
            assert!(db.shutdown(Duration::from_secs(60)).await, "{}", case.name);
            let expected = (expected.0, comparable(&expected.4));
            if (status, &body) != (expected.0, &expected.1) {
                let what = format!("{} step {at}", case.name);
                failed.push((what, format!("{status} {body}\n   != {expected:?}")));
            }
        }
        if let Some(sql) = &case.after {
            run(&mut owner, sql.clone()).await;
        }
        let state: Value = serde_json::from_str(&left(&mut owner).await).unwrap();
        for (table, got) in state.as_object().unwrap() {
            let expected = &case.state[table];
            if by_value(got) != by_value(expected) {
                let what = format!("{} {table}", case.name);
                failed.push((what, format!("{got}\n   != {expected}")));
            }
        }
    }
    println!("{cases} cases: {here} steps answered here, {handed} handed on");
    assert_eq!((cases, here, handed), (79, 60, 85));
    // The race of that case is a trigger within the change itself. Here the row is locked before it is read: rust/db-tests/tests/own_listings.rs.
    failed.retain(|(what, _)| {
        !ON_PURPOSE.contains(&&**what) && !what.starts_with("sold race takedown ")
    });
    let failed: Vec<_> = failed
        .iter()
        .map(|(w, how)| format!("{w}: {how}"))
        .collect();
    assert!(failed.is_empty(), "{}\n{}", failed.len(), failed.join("\n"));
}

async fn left(owner: &mut PgConnection) -> String {
    sqlx::query_scalar(STATE).fetch_one(owner).await.unwrap()
}

type Words = (String, Option<String>, (u16, String), (u16, String));

#[tokio::test]
async fn a_refused_edit_reads_as_in_typescript() {
    async fn read(answer: Response) -> (u16, String) {
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 1 << 16).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }
    let cases = include_str!("../../tests/fixtures/one-listing-words.jsonl");
    let mut seen = 0;
    for line in cases.lines() {
        let (code, detail, edit, delete): Words = serde_json::from_str(line).unwrap();
        let refused = Refusal {
            code: 409,
            error: code.leak(),
            detail,
        };
        assert_eq!(read(edit_refusal(&refused)).await, edit, "{line}");
        let answer = removal(DeleteResult::Refused(refused));
        assert_eq!(read(answer).await, delete, "{line}");
        seen += 1;
    }
    assert_eq!(seen, 123);
}
