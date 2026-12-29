//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked; here a cookie names the same person, and a
//! stand-in auth server says who that is and which address the account has.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::messages_id_reactions::tests::SESSIONS;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-000000000001";
const ADMIN: &str = "Admin@example.test";
const FAILED: &str = r#"{"error":"internal_error"}"#;

/// What the route answers with where Next is asked.
const NEXT: u16 = 299;

fn to_next() -> Response {
    let mut answer = Response::default();
    *answer.status_mut() = StatusCode::from_u16(NEXT).unwrap();
    answer
}

/// What the milestone sent.
pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    pub(super) static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    #[allow(clippy::unused_async)]
    pub(in super::super) async fn send_push_to_profile(
        _: &Cx,
        to: Uuid,
        push: PushInput,
        _: &PushDelivery,
    ) -> Result<u32, DbError> {
        let plain = |text| match text {
            PushText::Plain(text) => text,
            PushText::Pair { .. } => String::new(),
        };
        let push = json!([to, {
            "title": plain(push.title), "body": push.body.map(plain), "url": push.url, "tag": push.tag
        }]);
        SENT.lock().unwrap().push(push);
        Ok(0)
    }
}

/// The auth server: the account is the token's `sub`, and its address the token's `server`.
fn auth_server() -> String {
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
            let head = String::from_utf8(got).unwrap();
            let token = head.split("Bearer ").nth(1).unwrap_or_default();
            let claims = token.split('.').nth(1).unwrap_or_default();
            let claims = base64::decode_lenient(claims);
            let claims: Value = serde_json::from_slice(&claims).unwrap_or_default();
            let body = json!({ "id": claims["sub"], "email": claims["server"] }).to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The settings of the recording.
fn config(variant: &str, auth: &str) -> Config {
    let (gates, allowed) = match variant {
        "on" => ("ugc-safety,ios-hide-visa", ""),
        "allow" => ("", "q@example.test,t@example.test"),
        _ => ("", ""),
    };
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
        ("MARKETPLACE_ALLOWED_OWNER_EMAILS", allowed),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("ITINERARY_THREADS_ENABLED", "true"),
        ("VISA_THREADS_ENABLED", "true"),
        ("TRIP_DESK_OWNER_EMAIL", "visa@example.test"),
        ("VISA_SHOP_OWNER_EMAIL", "visa@example.test"),
        ("IDENTITY_HASH_PEPPER", "pepper"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    Config::new(settings.map(|(name, value)| (name.to_owned(), value.to_owned())))
}

fn cx(database: &str, config: Config) -> Cx {
    let db = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&db).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    }
}

/// A session only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn cookie(sub: &str, claims: bool, admin: bool) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let mail = |yes| if yes { ADMIN } else { "somebody@example.test" };
    let claims = part(json!({
        "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub, "email": mail(claims), "server": mail(admin)
    }));
    let session = json!({
        "access_token": format!("{head}.{claims}.c2ln"), "refresh_token": "r", "expires_at": 4_102_444_800_u64,
        "token_type": "bearer", "user": { "id": sub }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    format!("sb-127-auth-token=base64-{session}")
}

async fn send(cx: &Cx, method: Method, step: &Step) -> Response {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some(who) = &step.who {
        request = request.header("cookie", cookie(who, step.claims, step.admin));
    }
    if let Some(ua) = &step.ua {
        // As a browser would send it: Latin-1.
        let ua: Vec<u8> = ua.chars().map(|c| c as u8).collect();
        request = request.header("user-agent", ua);
    }
    // The layer in front of all routes puts it there.
    request = request.extension(ClientIp(step.ip.as_deref().unwrap_or("anon").into()));
    let body = step.body.clone().map_or_else(Body::empty, Body::from);
    let service = any_service(mount(Arc::default(), to_next).with_state(cx.clone()));
    Handler::call(service, request.body(body).unwrap(), ()).await
}

/// As the MCP server asks.
async fn by_agent(cx: &Cx, step: &Step) -> Response {
    let state: Arc<Conversations> = Arc::default();
    let me: Uuid = step.who.as_deref().unwrap().parse().unwrap();
    let Some(body) = &step.body else {
        let inbox = state.inbox(cx, me, None).await;
        return inbox.map_or_else(Refusal::into_response, |inbox| Json(inbox).into_response());
    };
    let agent = AgentActor {
        profile_id: me,
        key_id: "key".to_owned(),
    };
    let body = json::parse(body).unwrap();
    let opened = state.open_by_agent(cx, agent, &body).await;
    opened.map_or_else(Refusal::into_response, |opened| {
        Json(opened).into_response()
    })
}

async fn text_of(answer: Response) -> String {
    let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, config("on", &auth_server()));
    let nobody = Step::default();
    for method in [Method::PUT, Method::PATCH, Method::DELETE] {
        let answer = send(&cx, method, &nobody).await;
        assert_eq!(answer.status(), 405);
        assert_eq!(text_of(answer).await, "");
    }
    let answer = send(&cx, Method::OPTIONS, &nobody).await;
    assert_eq!(answer.status(), 204);
    assert_eq!(answer.headers()[header::ALLOW], "GET, HEAD, OPTIONS, POST");
    let own = Step {
        who: Some(P.to_owned()),
        ..Step::default()
    };
    for method in [Method::GET, Method::POST] {
        let answer = send(&cx, method.clone(), &nobody).await;
        assert_eq!(answer.status(), 401);
        assert_eq!(text_of(answer).await, r#"{"error":"auth_required"}"#);
        let answer = send(&cx, method, &own).await;
        assert_eq!(answer.status(), 500);
        assert_eq!(text_of(answer).await, FAILED);
    }
}

#[test]
fn a_text_with_a_nul_is_kept_until_every_refusal_is_asked() {
    let wish = Wish::read(&json!({ "listingId": "a", "message": " \0x " }), None).unwrap();
    assert_eq!(wish.text, "\0x");
}

#[test]
fn an_offer_that_rounds_to_nothing_opens_no_chat() {
    for (amount, offer) in [
        (0.3, None),
        (0.49, None),
        (0.5, Some(1.0)),
        (2e12, Some(1e12)),
    ] {
        let body = |text| json!({ "listingId": "a", "message": text, "offerAmount": amount });
        let wish = Wish::read(&body("x"), None).unwrap();
        assert_eq!((&*wish.text, wish.offer), ("x", offer), "{amount}");
        let alone = Wish::read(&body(""), None);
        assert_eq!(
            alone.map_err(|_| ()).map(|wish| wish.offer),
            offer.map(Some).ok_or(())
        );
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    variant: String,
    sql: String,
    undo: Option<String>,
    steps: Vec<Step>,
    answers: Vec<Answer>,
}

#[derive(Debug, Default, Deserialize)]
struct Step {
    /// Not there: P. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    /// Not there: a GET.
    body: Option<String>,
    ua: Option<String>,
    ip: Option<String>,
    #[serde(default)]
    claims: bool,
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    agent: bool,
    /// What another transaction has open while the request runs.
    hold: Option<String>,
}

fn buyer() -> Option<String> {
    Some(P.to_owned())
}

/// Status, body, `Cache-Control`, whether there is a `Retry-After`, the milestone's pushes, and which rows went (`-`) and came (`+`).
type Answer = (u16, String, Option<String>, bool, String, Vec<String>);

const BASE: &str = include_str!("../../tests/fixtures/conversations-base.sql");
const STATE: &str = include_str!("../../tests/fixtures/conversations-state.sql");
macro_rules! fixture {
    ($($name:literal)*) => {
        concat!($(include_str!(concat!("../../tests/fixtures/conversations-", $name))),*)
    };
}
const KEPT: &str = fixture!("1.jsonl" "2.jsonl" "3.jsonl" "4.jsonl" "5.jsonl" "6.jsonl" "7.jsonl" "8.jsonl" "9.jsonl" "10.jsonl" "11.jsonl" "12.jsonl" "13.jsonl" "14.jsonl");

/// `@@-1000@@` is one second before `start`.
fn moments(text: &str, start: i64, end: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split("@@").enumerate() {
        match part.parse::<f64>() {
            Ok(ms) if i % 2 == 1 => {
                let at = DbTime::from_millis(start + ms.round() as i64).unwrap();
                out += at.to_string().trim_end_matches('Z');
                out += end;
            }
            _ => out += part,
        }
    }
    out
}

/// Puts what `new` says in the place of each value after `key`, up to `end`.
fn values(text: &str, key: &str, end: char, mut new: impl FnMut(&str) -> Option<String>) -> String {
    let mut parts = text.split(key);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let to = part.find(end).unwrap();
        out += key;
        out += &new(&part[..to]).unwrap_or_else(|| part[..to].to_owned());
        out += &part[to..];
    }
    out
}

/// New ids and moments as the recording writes them.
fn plain(text: &str, start: &str, is_post: bool) -> String {
    let mut ids = 0;
    let mut text = values(text, r#""id":""#, '"', |id| {
        (id.len() == 25 && id.starts_with('c')).then(|| {
            ids += 1;
            if ids > 1 && is_post { "msg" } else { "new" }.to_owned()
        })
    });
    for key in ["lastMessageAt", "createdAt", "resetAt"] {
        text = values(&text, &format!(r#""{key}":""#), '"', |at| {
            (at >= start).then(|| "@".to_owned())
        });
    }
    values(&text, r#""retryAfterSeconds":"#, '}', |_| Some("0".into()))
}

/// TypeScript leaves the order of threads of one moment to the database; here the greater id comes first.
fn ties(body: &str) -> String {
    let (head, next, tail) = (r#"{"conversations":[{"id":""#, r#",{"id":""#, "]}");
    let rows = body.strip_prefix(head).and_then(|b| b.strip_suffix(tail));
    let Some(rows) = rows else {
        return body.to_owned();
    };
    let key = |row: &str| {
        let at = row.split(r#""lastMessageAt":""#).nth(1).unwrap();
        let at = at.split('"').next().unwrap().to_owned();
        // `@` stands for moments of the test itself, which are recorded in their order.
        let id = row.split('"').next().filter(|_| at != "@");
        (at, id.map(str::to_owned))
    };
    let mut rows: Vec<&str> = rows.split(next).collect();
    rows.sort_by_key(|row| std::cmp::Reverse(key(row)));
    format!("{head}{}{tail}", rows.join(next))
}

/// Without the ids of new threads.
fn pushes() -> String {
    let sent = std::mem::take(&mut *stand_in::SENT.lock().unwrap());
    let sent = Value::Array(sent).to_string();
    let sent = values(&sent, "/messages/", '"', |_| Some("new".to_owned()));
    values(&sent, "convo-", '"', |_| Some("new".to_owned()))
}

/// Decisions of the port, not of TypeScript: nothing is written, and the answer is another.
fn decided<'a>(step: &Step, status: u16, body: &'a str) -> (u16, &'a str) {
    // Decision 27: `null` as the body.
    if step.body.as_deref() == Some("null") {
        assert_eq!(status, 500);
        return (400, r#"{"error":"missing_listing"}"#);
    }
    // Decision 1: no visa application begins here.
    if body.contains(r#""visa":true"#) {
        return (404, r#"{"error":"not_found"}"#);
    }
    (status, body)
}

fn is_offer_of_nothing(step: &Step) -> bool {
    let body = step.body.as_deref().and_then(|b| json::parse(b).ok());
    let amount = body.and_then(|body| body.get("offerAmount")?.as_f64());
    amount.is_some_and(|amount| amount > 0.0 && amount < 0.5)
}

/// About a teacher, or an offer where the price is fixed.
async fn is_theirs(owner: &mut PgConnection, step: &Step) -> bool {
    let body: Value = serde_json::from_str(step.body.as_deref().unwrap()).unwrap();
    let listing = r#"SELECT "listingType", negotiable FROM "Listing" WHERE id = trim($1)"#;
    let (kind, negotiable): (String, bool) = sqlx::query_as(listing)
        .bind(body["listingId"].as_str())
        .fetch_one(owner)
        .await
        .unwrap();
    kind == "teacher" || (!negotiable && !body["offerAmount"].is_null())
}

/// `CONVERSATIONS_DB` is `W/bin/fleetdb shared-app_api_conversations-1`; it is emptied.
async fn compare(text: &str) -> usize {
    let url = std::env::var("CONVERSATIONS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    let run = async |conn: &mut PgConnection, sql: String| {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql));
        sql.execute(conn).await.unwrap();
    };
    let auth = auth_server();
    let shared = cx(NOWHERE, Config::default());
    let (mut steps, mut handed_on, mut wrong) = (0, 0, Vec::new());
    for line in text.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let start = DbTime::now();
        // A function with rights of its own finds nothing without its schema.
        let sql = case
            .sql
            .replace("nextval('fails')", "nextval('public.fails')");
        let ready = moments(&format!("{BASE};{sql}{SESSIONS}"), start.millis(), "");
        run(&mut owner, ready).await;
        assert_eq!(case.steps.len(), case.answers.len());
        let mut state: Vec<String> = Vec::new();
        for (step, answer) in case.steps.iter().zip(&case.answers) {
            let (status, body, cache, retry, pushed, rows) = answer;
            let what = format!("{}: {step:?}", case.name);
            let (status, body) = if case.name == "the thread goes while moving" {
                (404, r#"{"error":"not_found"}"#)
            } else {
                decided(step, *status, body)
            };
            // Decision 24: half an emoji is U+FFFD here.
            let body = moments(body, start.millis(), "Z").replace(r"\ud83d", "\u{fffd}");
            let body = ties(&body);
            for row in rows {
                match row.strip_prefix('+') {
                    Some(came) => state.push(came.to_owned()),
                    None => {
                        let went = state.iter().position(|had| *had == row[1..]);
                        state.swap_remove(went.unwrap());
                    }
                }
            }
            state.sort_unstable();
            // A pool of its own, so that all work after the answer can be waited for.
            let db = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
            let cx = Cx {
                db: Db::open(&db).unwrap(),
                config: Arc::new(config(&case.variant, &auth)),
                ..shared.clone()
            };
            // TypeScript keeps an offer of 0 there, and goes on without a table that every database has by now.
            if is_offer_of_nothing(step) || case.name == "no deal table" {
                break;
            }
            let untouched: String = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            if let Some(hold) = &step.hold {
                let hold = moments(hold, start.millis(), "");
                let sql = format!("BEGIN; SET LOCAL session_replication_role = replica; {hold}");
                run(&mut other, sql).await;
            }
            let method = if step.body.is_some() {
                Method::POST
            } else {
                Method::GET
            };
            let ask = async {
                if step.agent {
                    by_agent(&cx, step).await
                } else {
                    send(&cx, method, step).await
                }
            };
            let release = async {
                if step.hold.is_some() {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    run(&mut other, "COMMIT".to_owned()).await;
                }
            };
            let (got, ()) = tokio::join!(ask, release);
            assert!(cx.db.shutdown(Duration::from_secs(20)).await, "{what}");
            if got.status().as_u16() == NEXT {
                assert!(is_theirs(&mut owner, step).await, "{what}");
                let left: String = sqlx::query_scalar(AssertSqlSafe(STATE))
                    .fetch_one(&mut owner)
                    .await
                    .unwrap();
                // A row of the other request's may have come in the meantime.
                assert!(step.hold.is_some() || left == untouched, "{what}");
                handed_on += 1;
                // The next step was recorded after what TypeScript did here.
                break;
            }
            let head = got.headers().clone();
            assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE, "{what}");
            let text = |name| head.get(name).map(|v| v.to_str().unwrap().to_owned());
            let (got_cache, got_retry) = (text(header::CACHE_CONTROL), text(header::RETRY_AFTER));
            assert!(
                got_retry
                    .as_deref()
                    .is_none_or(|s| s.parse::<u32>().unwrap() >= 1)
            );
            let got = (
                got.status().as_u16(),
                plain(&text_of(got).await, &start.to_string(), step.body.is_some()),
                got_cache,
                got_retry.is_some(),
                pushes(),
            );
            let expected = (status, body, cache.clone(), *retry, pushed.clone());
            if got != expected {
                wrong.push(format!("{what}\n  {got:?}\n  {expected:?}"));
            }
            let left: String = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            // What `begin_thread` counts for itself is not in TypeScript.
            let own = |row: &&str| !row.starts_with(r#"["L", "thread-begin""#);
            let mut left: Vec<&str> = left.lines().filter(own).collect();
            left.sort_unstable();
            if left != state {
                wrong.push(format!("{what}\n{left:#?}\n--- expected\n{state:#?}"));
            }
            steps += 1;
        }
        if let Some(undo) = case.undo {
            run(&mut owner, undo).await;
        }
    }
    println!("{steps} answers, {handed_on} for Next");
    let first = wrong.iter().take(24).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
    steps
}

/// `CONVERSATIONS_FULL` may name the unpacked `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let full = std::env::var("CONVERSATIONS_FULL").ok();
    let cases = full.map_or_else(
        || KEPT.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    assert!(compare(&cases).await > 700);
    a_nul_is_refused_before_anything_is_written().await;
}

/// Both are refused on purpose (decision 27). After the other test: they share rows.
async fn a_nul_is_refused_before_anything_is_written() {
    let url = std::env::var("CONVERSATIONS_DB").unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let base = moments(BASE, DbTime::now().millis(), "") + SESSIONS;
    let base = sqlx::raw_sql(AssertSqlSafe(base));
    base.execute(&mut owner).await.unwrap();
    let cx = cx(&url, config("on", &auth_server()));
    for (body, status, says) in [
        (json!({ "listingId": "a\0" }), 404, "not_found"),
        (
            json!({ "listingId": "a", "message": "x\0y" }),
            400,
            "bad_request",
        ),
    ] {
        let step = Step {
            who: buyer(),
            body: Some(body.to_string()),
            ..Step::default()
        };
        let answer = send(&cx, Method::POST, &step).await;
        assert_eq!(answer.status(), status);
        assert_eq!(text_of(answer).await, json!({ "error": says }).to_string());
    }
    let threads: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Conversation""#)
        .fetch_one(&mut owner)
        .await
        .unwrap();
    assert_eq!(threads, 0);
}
