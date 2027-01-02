//! The small reads as the server mounts them: every address answers, and on equal rows as the TypeScript route answered
//! (`w/small-reads/oracle/live.ts`).
#![allow(clippy::unwrap_used)]

use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, header},
};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_guard::Guard;
use js_compat::base64;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex,
};
use tower::ServiceExt;

const SEED: &str = include_str!("../../eno-concierge/tests/fixtures/area-concierge-5-seed.sql");
/// Pictures, reviews, a verified business, chats and sessions on top.
const MORE: &str = include_str!("fixtures/small-reads-seed.sql");
const FUNCTIONS: &str = include_str!("../../../../scripts/rust-login-small-reads.sql");
/// The shelves in Korean, as the recording has them.
const NAMES: &str = include_str!("../../eno-concierge/tests/fixtures/small-reads-names.json");
const UI_STRINGS: &str = include_str!("../../../contract/ui-strings.json");
/// `w/small-reads/oracle/signed.ts`: `{part, who, path, body, status, cache, answer}`, and after each part `{part, state, sql, rows}`.
const SIGNED: &str = include_str!("fixtures/small-reads-signed.jsonl");
/// `{method, path, ip, body, status, cache, json, text}` a line.
const WANT: [&str; 2] = [
    include_str!("fixtures/small-reads-talk.jsonl"),
    include_str!("fixtures/small-reads-live.jsonl"),
];
const EDGE: &str = "a-made-up-edge-secret-for-this-test-only-0123456789";

fn env(auth: &str, name: &str) -> Option<String> {
    let value = match name {
        "EDGE_SECRET" => EDGE,
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "ugc-safety",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        "HIDDEN_DESK_OWNER_EMAILS" | "VISA_SHOP_OWNER_EMAIL" => "desk@example.test",
        "ADMIN_EMAILS" => "admin@example.test",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_SUPABASE_URL" => auth,
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "a-made-up-publishable-key",
        "ENO_NEXT_URL" => "http://127.0.0.1:9",
        "ENO_INTERNAL_SECRET" => "a-made-up-internal-secret-for-this-test-only-0123456789",
        "ENO_RS_COUNT_BEACONS" => "true",
        "NODE_ENV" => "production",
        _ => return None,
    };
    Some(value.to_owned())
}

/// Both tests empty the same database.
static ONE: Mutex<()> = Mutex::const_new(());

fn database() -> String {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    url
}

/// The rows stand, and the server reads them with the login of `ENO_SMALL_READS_LOGIN`: today's rights of the service and those the script gives
/// (`w/small-reads/oracle/role.sh`). Without one, with every right.
async fn server(auth: &str) -> (Router, PgConnection) {
    let url = database();
    let login = std::env::var("ENO_SMALL_READS_LOGIN").unwrap_or_else(|_| url.clone());
    let database = |url: &str| url.split_once('@').unwrap().1.to_owned();
    assert_eq!(database(&login), database(&url));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [FUNCTIONS, SEED, MORE] {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let db = Db::open(&DbConfig::new(&login).unwrap().role_check(RoleCheck::Off)).unwrap();
    let env = |name: &str| env(auth, name);
    let guard = Guard::new(eno_server::settings(env).unwrap()).unwrap();
    let app = eno_server::app(guard, eno_server::pilot(env).unwrap(), Some(db)).unwrap();
    (app, admin)
}

/// Korean for six texts of ten and for every shelf but the motorbikes, which the folder's own files name.
async fn translate(admin: &mut PgConnection) {
    let all: Vec<String> = serde_json::from_str(UI_STRINGS).unwrap();
    let names: HashMap<String, String> = serde_json::from_str(NAMES).unwrap();
    let most = (all.len() * 6).div_ceil(10);
    let texts: BTreeSet<&String> = all[..most]
        .iter()
        .chain(names.keys())
        .filter(|t| *t != "Motorbike")
        .collect();
    let hashes: Vec<String> = texts.iter().map(|t| eno_ai::translate::hash(t)).collect();
    let values: Vec<String> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| names.get(*t).cloned().unwrap_or_else(|| format!("글 {i}")))
        .collect();
    sqlx::query(
        r#"INSERT INTO "Translation"(id, hash, target, value) SELECT 'ko-' || n, hash, 'ko', value
           FROM unnest($1::text[], $2::text[]) WITH ORDINALITY AS t(hash, value, n)"#,
    )
    .bind(hashes)
    .bind(values)
    .execute(admin)
    .await
    .unwrap();
}

/// The answer of `/api/agent-search` without its guides, which change with every one that is published. `ENO_SMALL_READS_GUIDES=1`, with
/// `contract/guides.json` written on the day of the recording: whole.
fn without_guides(answer: &str) -> String {
    let (mut kept, mut block): (Vec<&str>, usize) = (Vec::new(), 0);
    for line in answer.lines() {
        if line.starts_with("## ") {
            block = kept.len();
        }
        kept.push(line);
        if line.starts_with("- Source: https://eno.vn/") && !line.contains("/listings/") {
            kept.truncate(block);
        }
    }
    kept.join("\n")
}

/// The newest year a vehicle can have is next year's: of the clock, on both sides.
fn any_year(mut answer: Value) -> Value {
    let categories = answer.get_mut("categories").and_then(Value::as_array_mut);
    for category in categories.into_iter().flatten() {
        for facet in category["facets"].as_array_mut().into_iter().flatten() {
            if facet["range"]["column"] == "year" {
                let newest = facet["range"]["max"].as_i64().unwrap();
                assert!((2027..2100).contains(&newest), "{newest}");
                facet["range"]["max"] = json!("next year");
            }
        }
    }
    answer
}

async fn ask(
    app: &Router,
    method: &str,
    path: &str,
    ip: &str,
    body: Option<&str>,
) -> (u16, Option<String>, String) {
    ask_as(app, None, method, path, ip, body).await
}

async fn ask_as(
    app: &Router,
    who: Option<&str>,
    method: &str,
    path: &str,
    ip: &str,
    body: Option<&str>,
) -> (u16, Option<String>, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "eno.vn")
        .header("x-eno-edge", EDGE)
        .header("cf-connecting-ip", ip);
    if let Some(who) = who {
        request = request.header(header::AUTHORIZATION, bearer(who));
    }
    if method != "GET" {
        request = request.header(header::ORIGIN, "https://eno.vn");
    }
    if let Some(body) = body {
        request = request
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, body.len());
    }
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_owned()));
    let answer = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = answer.status().as_u16();
    let cache = answer
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(answer.into_body(), 4 << 20).await.unwrap();
    (status, cache, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_addresses_answer_as_type_script() {
    let _one = ONE.lock().await;
    let (app, mut admin) = server("http://127.0.0.1:9").await;
    translate(&mut admin).await;
    let (mut wrong, mut n) = (Vec::new(), 0);
    for line in WANT.iter().flat_map(|part| part.lines()) {
        let want: Value = serde_json::from_str(line).unwrap();
        let text = |k: &str| want[k].as_str().unwrap_or_default();
        let body = want["body"].as_str();
        // As in the recording: the first time warms what the route keeps, and the answer counts that found every number in time.
        let mut asked = 0;
        let (status, cache, answer, ours) = loop {
            let (status, cache, answer) =
                ask(&app, text("method"), text("path"), text("ip"), body).await;
            let ours: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
            let late = ours.get("total").is_some_and(Value::is_null);
            asked += 1;
            if asked > 1 && !late || asked == 15 {
                break (status, cache, answer, ours);
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        };
        n += 1;
        let body_same = if want["json"].is_null() {
            let guides = !text("path").starts_with("/api/agent-search")
                || std::env::var("ENO_SMALL_READS_GUIDES").is_ok();
            let same = if guides {
                answer == text("text")
            } else {
                without_guides(&answer) == without_guides(text("text"))
            };
            want["text"].is_null() || same
        } else {
            any_year(ours.clone()) == any_year(want["json"].clone())
        };
        // Only what the TypeScript route set itself: the rest is the header rules of `next.config.ts`.
        let cache_same = want["cache"].is_null() || cache.as_deref() == want["cache"].as_str();
        if u64::from(status) != want["status"].as_u64().unwrap() || !body_same || !cache_same {
            wrong.push(format!(
                "{} {} {body:?}\n  ts   {} {} {} {}\n  rust {status} {cache:?} {answer}",
                text("method"),
                text("path"),
                want["status"],
                want["cache"],
                want["json"],
                want["text"]
            ));
        }
    }
    println!("{n} requests");
    assert!(
        wrong.is_empty(),
        "{} of {n} differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );

    // Signed out, and the beacon.
    for (path, body) in [
        ("/api/webmcp", Some(r#"{"tool":"list_my_chats"}"#)),
        ("/api/availability/skip", None),
    ] {
        let (status, _, answer) = ask(&app, "POST", path, "203.0.113.9", body).await;
        assert_eq!(
            (status, answer.as_str()),
            (401, r#"{"error":"auth_required"}"#),
            "{path}"
        );
    }
    let beacon = r#"{"tool":"search_listings"}"#;
    let (status, cache, _) = ask(
        &app,
        "POST",
        "/api/webmcp/used",
        "203.0.113.9",
        Some(beacon),
    )
    .await;
    assert_eq!((status, cache.as_deref()), (204, Some("no-store")));
    // It is written with the others, a few seconds later.
    let mut used: Option<i64> = None;
    for _ in 0..100 {
        used = sqlx::query_scalar(
            "SELECT sum(n)::bigint FROM rum_daily WHERE family = 'webmcp' AND dims = 'search_listings'",
        )
        .fetch_one(&mut admin)
        .await
        .unwrap();
        if used.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(used, Some(1));
}

/// An auth server on this machine: the user of a token is its `sub`.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut got = Vec::new();
                while !got.ends_with(b"\r\n\r\n") {
                    got.push(stream.read_u8().await.unwrap());
                }
                let head = String::from_utf8_lossy(&got).into_owned();
                let claims = head
                    .split_once("earer ")
                    .and_then(|(_, rest)| rest.split('.').nth(1))
                    .map(base64::decode_lenient)
                    .unwrap();
                let claims: Value = serde_json::from_slice(&claims).unwrap();
                let user = json!({ "id": claims["sub"], "email": "a@example.test" }).to_string();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{user}",
                    user.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

/// A token only the auth server can judge, made here so that no key-shaped text is kept in a file. A person's session has the person's id.
fn bearer(who: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "sub": who, "session_id": who, "exp": 4_102_444_800_u64 });
    let head = json!({ "alg": "HS256" });
    format!("Bearer {}.{}.c2ln", part(head), part(claims))
}

/// Made ids and the times of this run are each side's own; numbers count by their value.
fn plain(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(all) => all.iter().map(plain).collect(),
        Value::Object(all) => all.iter().map(|(k, v)| (k.clone(), plain(v))).collect(),
        Value::String(s) => {
            let made =
                s.len() == 25 && s.starts_with('c') && s.bytes().all(|b| b.is_ascii_alphanumeric());
            let now =
                s.len() == 24 && s.ends_with('Z') && s.as_str() > "2026-12" && s.as_str() < "2098";
            Value::String(if made {
                "<id>".to_owned()
            } else if now {
                "<now>".to_owned()
            } else {
                s.clone()
            })
        }
        other => other.clone(),
    }
}

/// `ENO_SMALL_READS_WRITES=1`: the part that saves a listing too. The service's login has no right to that before the listings have moved.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_signed_in_person_gets_what_type_script_gives() {
    let _one = ONE.lock().await;
    let (app, mut admin) = server(&auth_server().await).await;
    let writes = std::env::var("ENO_SMALL_READS_WRITES").is_ok();
    let (mut wrong, mut n) = (Vec::new(), 0);
    for line in SIGNED.lines() {
        let want: Value = serde_json::from_str(line).unwrap();
        if want["part"] == "writes" && !writes {
            continue;
        }
        n += 1;
        if let Some(sql) = want["sql"].as_str() {
            let rows: String = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            let rows: Value = serde_json::from_str(&rows).unwrap();
            if plain(&rows) != plain(&want["rows"]) {
                wrong.push(format!(
                    "{}\n  ts   {}\n  rust {rows}",
                    want["state"], want["rows"]
                ));
            }
            continue;
        }
        // Thirty calls a minute, however fast this machine is.
        sqlx::raw_sql("DELETE FROM rl_window WHERE name = 'webmcp-tool'")
            .execute(&mut admin)
            .await
            .unwrap();
        let text = |k: &str| want[k].as_str().unwrap();
        let (who, path, body) = (text("who"), text("path"), text("body"));
        let (status, cache, answer) =
            ask_as(&app, Some(who), "POST", path, "203.0.113.9", Some(body)).await;
        let ours: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
        let cache_same = want["cache"].is_null() || cache.as_deref() == want["cache"].as_str();
        if u64::from(status) != want["status"].as_u64().unwrap()
            || plain(&ours) != plain(&want["answer"])
            || !cache_same
        {
            wrong.push(format!(
                "{who} {path} {body}\n  ts   {} {}\n  rust {status} {answer}",
                want["status"], want["answer"]
            ));
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    println!("{n} steps");
    assert!(
        wrong.is_empty(),
        "{} of {n} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );

    // With the session gone from the auth server's table no chat opens, whatever the token says.
    sqlx::raw_sql("DELETE FROM auth.sessions")
        .execute(&mut admin)
        .await
        .unwrap();
    let who = "00000000-0000-4000-8000-000000000001";
    let body = r#"{"tool":"read_chat","input":{"chat_id":"chat-one"}}"#;
    let (status, _, answer) = ask_as(
        &app,
        Some(who),
        "POST",
        "/api/webmcp",
        "203.0.113.9",
        Some(body),
    )
    .await;
    assert!(
        status != 200 && !answer.contains("phone"),
        "{status} {answer}"
    );
}
