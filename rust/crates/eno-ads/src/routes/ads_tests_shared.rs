//! What the tests of the routes under `/api/ads/` need, here and in `eno-agents` (which reads this file by its path): the recording of
//! `oracle/run.ts` played again. In the recording the session check was mocked; here a token carries the same `sub`, and a server on this
//! machine stands in for the auth server.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{
    Db, DbConfig, DbTime, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use js_compat::{base64, date, json};
use regress::Regex;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{bank_config, bank_qr};

pub(super) const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Who has the shops s1 and s2 of the recordings, and somebody without one.
pub(super) fn person(at: usize) -> Uuid {
    Uuid::from_u128(0x4000_8000_0000_0000_0001 + at as u128)
}

/// The auth server: it knows every token, and says whose it is.
pub(super) fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let mut line = String::new();
            let mut id = Value::Null;
            while stream.read_line(&mut line).unwrap() > 2 {
                if let Some((_, token)) = line.trim_end().split_once("Bearer ") {
                    let claims = token.split('.').nth(1).unwrap();
                    let claims = String::from_utf8(base64::decode_lenient(claims)).unwrap();
                    id = json::parse(&claims).unwrap()["sub"].take();
                }
                line.clear();
            }
            // It has no account "x", and the client wants one.
            let known = id.as_str().is_some_and(|id| Uuid::try_parse(id).is_ok());
            let id = if known { id } else { json!(person(0)) };
            let body = json!({ "id": id }).to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            let _ = stream.get_mut().write_all(answer.as_bytes());
        }
    });
    base
}

/// Made here, so that no file holds text in the shape of a token.
pub(super) fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub });
    format!(
        "{}.{}.{}",
        part(json!({ "alg": "HS256" })),
        part(claims),
        part(json!("s"))
    )
}

pub(super) fn cx(database: &str, env: &Map<String, Value>) -> Cx {
    let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let text = |(name, value): (&String, &Value)| (name.clone(), value.as_str().unwrap().into());
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(env.iter().map(text))),
    }
}

pub(super) fn coded(text: &str) -> String {
    let code = |b: u8| match b {
        b if b.is_ascii_alphanumeric() || b"_-".contains(&b) => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    text.bytes().map(code).collect()
}

/// `None` for the empty id, which no address has.
pub(super) fn request(step: &Value, last: &str) -> Option<Request> {
    let id = step["id"].as_str().unwrap_or("-");
    let id = coded(&id.replace("$last", last));
    if id.is_empty() {
        return None;
    }
    let (method, path) = match step["ask"].as_str().unwrap() {
        "mine" => (Method::GET, "mine".to_owned()),
        "options" => (Method::GET, "options".to_owned()),
        "orders" => (Method::POST, "orders".to_owned()),
        "review" => (Method::POST, "review".to_owned()),
        "order" => (Method::GET, format!("orders/{id}")),
        "cancel" => (Method::POST, format!("orders/{id}/cancel")),
        "paid" => (Method::POST, format!("orders/{id}/paid")),
        "ucp" => (Method::GET, format!("ucp/{id}")),
        "ucp_order" => (Method::POST, format!("ucp/{id}/order")),
        other => panic!("{other}"),
    };
    let mut body = step["body"].as_str().unwrap_or_default().to_owned();
    body.push_str(&" ".repeat(step["pad"].as_u64().unwrap_or(0) as usize));
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/ads/{path}"));
    let request = match step["sub"].as_str() {
        Some(sub) => request.header(header::AUTHORIZATION, format!("Bearer {}", token(sub))),
        None => request,
    };
    let mut request = request.body(Body::from(body)).unwrap();
    let visitor = ClientIp("1.2.3.4".into());
    request.extensions_mut().insert(visitor);
    Some(request)
}

pub(super) async fn ask(
    routes: &Router<Cx>,
    cx: &Cx,
    request: Request,
) -> (u16, HeaderMap, String) {
    let service = any_service(routes.clone().with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1_000_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

fn replace(text: &str, pattern: &str, with: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut end) = (String::new(), 0);
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        let whole = &text[found.range()];
        out.push_str(&text[end..found.start()]);
        out.push_str(&with(whole).unwrap_or_else(|| whole.to_owned()));
        end = found.end();
    }
    out + &text[end..]
}

/// What is new in each run by its name, as `norm` in `oracle/run.ts`.
fn norm(text: &str) -> String {
    let text = replace(text, r"\bc[a-z0-9]{24}\b", |_| Some("{id}".to_owned()));
    let text = replace(&text, "ENOAD [A-Z2-9]{6}", |r| {
        (!r.starts_with("ENOAD SEED")).then(|| "{ref}".to_owned())
    });
    let now = DbTime::now().millis() as f64;
    let time = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z";
    let text = replace(&text, time, |t| {
        let hours = ((date::parse(t).unwrap() - now) / 3_600_000.0).round() as i64;
        let near = hours.abs() < 24 * 400 && !t.starts_with("2026-11-25T08:00:00");
        near.then(|| format!("{{{hours}h}}"))
    });
    replace(&text, r#""retryAfterSeconds":\d+"#, |_| {
        Some(r#""retryAfterSeconds":"N""#.to_owned())
    })
}

/// The code of an order: that it is the one of its amount and reference.
fn codes(cx: &Cx, text: &str) -> String {
    if !text.contains(r#""pay":{"#) {
        return text.to_owned();
    }
    let answer: Value = json::parse(text).unwrap();
    let order = answer
        .get("order")
        .unwrap_or_else(|| &answer["checkout"]["order"]);
    let account = bank_config(&|name| cx.config.get(name).map(str::to_owned)).unwrap();
    let amount = order["amount_vnd"].as_f64().unwrap() as i64;
    let own = bank_qr(&account, amount, order["reference"].as_str().unwrap()).unwrap();
    let own = json::stringify(&own.svg).unwrap();
    assert!(text.contains(&own), "another code: {text}");
    text.replace(&own, r#""{svg}""#)
}

/// Whether the answer needs no look at the database.
fn before_the_database(step: &Value) -> bool {
    let (status, kept) = (step["out"][0].as_u64().unwrap(), &step["out"][1]);
    [401, 413].contains(&status) || (status == 400 && kept.is_null()) || step["sub"] == "x"
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

pub(super) fn lines(file: &str) -> (Value, Vec<Value>) {
    let mut lines = file.lines().map(|line| json::parse(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

pub(super) fn settings(head: &Value, scenario: &Value) -> Map<String, Value> {
    let mut env = head["env"].as_object().unwrap().clone();
    env.extend(scenario["env"].as_object().cloned().unwrap_or_default());
    env
}

async fn plays(
    routes: &Router<Cx>,
    cx: &Cx,
    step: &Value,
    last: &mut String,
    name: &str,
) -> Option<()> {
    let (status, head, body) = ask(routes, cx, request(step, last)?).await;
    if status == 201 {
        let made: Value = json::parse(&body).unwrap();
        *last = made["order"]["id"].as_str().unwrap().to_owned();
    }
    let text = |name| head.get(name).map(|value| value.to_str().unwrap());
    let kind = text(header::CONTENT_TYPE).unwrap();
    assert!(kind.starts_with("application/json"), "{name}");
    let wait = text(header::RETRY_AFTER);
    if let Some(wait) = wait {
        let said: Value = json::parse(&body).unwrap();
        assert_eq!(said["retryAfterSeconds"].to_string(), wait, "{name}");
    }
    let body = norm(&codes(cx, &body));
    let got = json!([status, text(header::CACHE_CONTROL), wait.is_some(), body]);
    // Whose id is no account's: TypeScript fails, while `mine` asks the auth server first and finds nobody.
    let nobody = json!([401, null, false, r#"{"error":"auth_required"}"#]);
    let mine = step["ask"] == "mine" && step["sub"] == "x";
    let expected = if mine { &nobody } else { &step["out"] };
    assert_eq!(got.to_string(), expected.to_string(), "{name}");
    Some(())
}

/// The refusals that come first, of a service whose database is gone.
pub(super) async fn refusals_as_recorded(file: &str, routes: impl Fn(&Cx) -> Router<Cx>) -> usize {
    let (head, scenarios) = lines(file);
    let auth = auth_server();
    let mut played = 0;
    for scenario in &scenarios {
        let mut env = settings(&head, scenario);
        sign_in(&mut env, &auth);
        let cx = cx(NOWHERE, &env);
        let routes = routes(&cx);
        for step in scenario["steps"].as_array().unwrap() {
            // Without a database a limit lets everybody pass.
            if before_the_database(step) {
                let name = format!("{} {step}", scenario["name"]);
                let done = plays(&routes, &cx, step, &mut String::new(), &name).await;
                played += usize::from(done.is_some());
            }
        }
    }
    played
}

pub(super) fn sign_in(env: &mut Map<String, Value>, auth: &str) {
    env.insert("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.into());
    let key = "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned();
    env.insert(key, "k".into());
}

/// The database of `variable`, one of `fleetdb`: it is emptied. The lock goes with the first of the two.
pub(super) async fn database(
    variable: &str,
) -> (tokio::sync::MutexGuard<'static, ()>, String, PgConnection) {
    let guard = ONE_AT_A_TIME.lock().await;
    let url = std::env::var(variable).unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [
        "INSERT INTO auth.users (id) SELECT unnest($1::uuid[]) ON CONFLICT DO NOTHING",
        "INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM unnest($1::uuid[]) id ON CONFLICT DO NOTHING",
    ] {
        let people = sqlx::query(sql).bind([0, 1, 2].map(person));
        people.execute(&mut admin).await.unwrap();
    }
    (guard, url, admin)
}

pub(super) async fn run_all(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        run(admin, sql).await;
    }
}

async fn rows(admin: &mut PgConnection, head: &Value) -> Vec<Value> {
    let mut all: Vec<String> = Vec::new();
    for sql in head["state"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        // A table that the scenario took away has no rows.
        let rows: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(&mut *admin)
            .await
            .unwrap_or_default();
        all.extend(rows.iter().map(|row| norm(row)));
    }
    all.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    all.into_iter().map(Value::from).collect()
}

/// Every answer, and the rows after it. `asked`: what the review was asked since the last step.
pub(super) async fn answers_as_recorded(
    variable: &str,
    file: &str,
    routes: impl Fn(&Cx) -> Router<Cx>,
    asked: &Mutex<Vec<Value>>,
) -> usize {
    let (_guard, url, mut admin) = database(variable).await;
    let (head, scenarios) = lines(file);
    let auth = auth_server();
    run_all(&mut admin, &head["seed"]).await;
    let mut played = 0;
    for scenario in &scenarios {
        run_all(&mut admin, &head["reset"]).await;
        let mut env = settings(&head, scenario);
        sign_in(&mut env, &auth);
        let cx = cx(&url, &env);
        let routes = routes(&cx);
        let (mut last, mut before) = ("no".to_owned(), Vec::new());
        for step in scenario["steps"].as_array().unwrap() {
            run_all(&mut admin, &step["sql"]).await;
            asked.lock().unwrap().clear();
            let name = format!("{} {step}", scenario["name"]);
            let name = name.trim_matches('"').replacen('"', "", 1);
            if plays(&routes, &cx, step, &mut last, &name).await.is_none() {
                continue;
            }
            let reviews = step["reviews"].as_array().into_iter().flatten();
            let reviews = reviews.map(|text| json::parse(text.as_str().unwrap()).unwrap());
            let reviews: Vec<Value> = reviews.collect();
            let heard = json!(*asked.lock().unwrap());
            // As text: 1.0 is written as 1.
            let heard = json::stringify(&heard).unwrap();
            assert_eq!(heard, json::stringify(&reviews).unwrap(), "{name}");
            let now = rows(&mut admin, &head).await;
            if now == before {
                assert_eq!(step.get("rows"), None, "{name}");
            } else {
                assert_eq!(step.get("rows"), Some(&json!(now)), "{name}");
            }
            before = now;
            played += 1;
        }
        // The notes to the admins end before their rows are taken away.
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    }
    run_all(&mut admin, &head["reset"]).await;
    played
}
