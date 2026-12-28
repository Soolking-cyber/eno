//! What `oracle/routes.ts` recorded: the six routes of TypeScript with the real `@supabase/ssr`, `auth-js` and cookie store of Next. The auth
//! server is a stand-in on both sides; what a route asks of others comes from the case.
//!
//! `AREA_PAGE_LANG_1_FULL=<file>`: the whole recording, unpacked, in the place of the fixtures.
#![warn(unused, clippy::all, clippy::todo)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderName, HeaderValue},
    response::Response,
};
use eno_base::log::Severity;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use js_compat::{base64, json, url::decode_component, value::to_number};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use crate::{
    facebook_connect::{hex, pkce_challenge},
    link_signature::tests::{TEST_KEY, key},
    native_auth::http_date,
};

const KEY: &str = "sb_publishable_test";
const SESSION: &str = "sb-127-auth-token";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

pub(crate) type Events = Arc<Mutex<Vec<Value>>>;

thread_local! {
    static SAID: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

/// A line for the log, as the recording has it. The words for a failure are not TypeScript's.
pub(crate) fn said(severity: Severity, message: &str, context: &Map<String, Value>) {
    let line = if let Some(op) = context.get("op") {
        json!(["error", op, {}])
    } else {
        let level = match severity {
            Severity::Info => "info",
            Severity::Warning => "warn",
            Severity::Error => "error",
        };
        let mut context = context.clone();
        context.shift_remove("why");
        // There TypeScript writes the message as a text.
        if message.starts_with("[auth/confirm]") || message.starts_with("[auth] google") {
            context.clear();
        }
        json!([level, message, context])
    };
    SAID.with_borrow_mut(|said| said.push(line));
}

fn seconds() -> i64 {
    DbTime::now().millis() / 1000
}

pub(crate) struct Case {
    pub(crate) world: Value,
    pub(crate) events: Events,
    pub(crate) cx: Cx,
    pub(crate) request: Request,
}

pub(crate) fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// The auth server: by the grant or the last part of the path one answer after another, the last one again and again.
pub(crate) async fn auth_server(answers: Value, facebook_on: bool, events: Events) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let given = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (answers, events, given) = (answers.clone(), events.clone(), given.clone());
            tokio::spawn(async move {
                let (mut got, mut piece) = (Vec::new(), [0; 16384]);
                let (head, body) = loop {
                    let size = stream.read(&mut piece).await.unwrap();
                    got.extend_from_slice(&piece[..size]);
                    let whole = String::from_utf8_lossy(&got).into_owned();
                    if let Some((head, body)) = whole.split_once("\r\n\r\n") {
                        let size = header(head, "content-length").map_or(0, |n| n.parse().unwrap());
                        if body.len() >= size {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                    assert!(size > 0, "a question that broke off");
                };
                let mut first = head.split(' ');
                let (method, url) = (first.next().unwrap(), first.next().unwrap());
                let path = url.strip_prefix("/auth/v1").unwrap();
                let (status, body) = if path == "/settings" {
                    (
                        200,
                        json!({ "external": { "facebook": facebook_on } }).to_string(),
                    )
                } else {
                    assert_eq!(header(&head, "apikey").as_deref(), Some(KEY));
                    if method == "POST" {
                        let kind = header(&head, "content-type");
                        assert_eq!(kind.as_deref(), Some("application/json;charset=UTF-8"));
                    }
                    let bearer = header(&head, "authorization").unwrap();
                    let bearer = bearer.strip_prefix("Bearer ").unwrap();
                    let bearer = if bearer == KEY { "key" } else { bearer };
                    let body = Some(body).filter(|body| !body.is_empty());
                    events
                        .lock()
                        .unwrap()
                        .push(json!([method, path, bearer, body]));
                    let what = path.split_once("grant_type=").map(|(_, grant)| grant);
                    let what = what
                        .unwrap_or_else(|| path.split('?').next().unwrap().trim_start_matches('/'));
                    match answers[what].as_array() {
                        None => (404, "{}".to_owned()),
                        Some(answers) => {
                            let mut given = given.lock().unwrap();
                            let at = given.entry(what.to_owned()).or_default();
                            let answer = &answers[(*at).min(answers.len() - 1)];
                            *at += 1;
                            (answer[0].as_u64().unwrap(), text(&answer[1]).unwrap())
                        }
                    }
                };
                if status == 0 {
                    return;
                }
                let size = body.len();
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nx-supabase-api-version: 2024-01-01\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{body}"
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        let found = key.eq_ignore_ascii_case(name);
        found.then(|| value.trim().to_owned())
    })
}

/// The link as our mail has it.
pub(crate) fn signed(link: &str) -> String {
    let url = url::Url::parse(&format!("https://eno.vn{link}")).unwrap();
    let get = |name| url.query_pairs().find(|(key, _)| key == name);
    let (Some((_, hash)), Some((_, kind))) = (get("token_hash"), get("type")) else {
        return link.to_owned();
    };
    match key(Some(TEST_KEY.1)).sign(&hash, &kind) {
        Some(signature) => format!("{link}&sig={signature}"),
        None => link.to_owned(),
    }
}

/// `database`: an address, or [`NOWHERE`] for a profile that cannot be made.
pub(crate) async fn context(
    answers: Value,
    facebook_on: bool,
    env: &Value,
    events: &Events,
    database: Option<&str>,
    next: Option<&str>,
) -> Cx {
    let base = auth_server(answers, facebook_on, events.clone()).await;
    let mut settings: HashMap<String, String> = [
        ("NODE_ENV", "production"),
        ("NEXT_PUBLIC_SUPABASE_URL", &*base),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", KEY),
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("ADMIN_EMAILS", "boss@x.example"),
        ("NEXT_PUBLIC_GOOGLE_CLIENT_ID", "g-id"),
        ("GOOGLE_CLIENT_SECRET", "g-word"),
        ("FACEBOOK_APP_ID", "f-id"),
        ("FACEBOOK_APP_SECRET", "f-word"),
        ("IDENTITY_HASH_PEPPER", "pepper"),
        TEST_KEY,
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    for (name, value) in env.as_object().into_iter().flatten() {
        settings.insert(name.clone(), text(value).unwrap());
    }
    let config = DbConfig::new(database.unwrap_or(NOWHERE))
        .unwrap()
        .role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&base]).unwrap(),
        bridge: Bridge::new(next.unwrap_or("http://127.0.0.1:1"), &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// What the auth server would sign. The recording holds only the payload.
fn token(payload: &Value) -> String {
    let coded = |text: &str| base64::encode_url(text.as_bytes());
    let head = coded(r#"{"alg":"HS256","typ":"JWT"}"#);
    format!(
        "{head}.{}.{}",
        coded(payload.as_str().unwrap()),
        coded("sig")
    )
}

fn expanded(line: &str, tokens: &[String]) -> Value {
    let mut line = line.to_owned();
    for (at, token) in tokens.iter().enumerate() {
        line = line.replace(&format!("~J{at}~"), token);
    }
    let mut case = serde_json::from_str(&line).unwrap();
    encode(&mut case);
    case
}

/// `«text»` stands for its base64url.
fn encode(value: &mut Value) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(encode),
        Value::Object(all) => all.values_mut().for_each(encode),
        Value::String(text) => {
            while let Some((before, rest)) = text.split_once('«') {
                let (inner, after) = rest.split_once('»').unwrap();
                *text = format!("{before}{}{after}", base64::encode_url(inner.as_bytes()));
            }
        }
        _ => {}
    }
}

/// Every case of `route`, answered by `ask`.
pub(crate) async fn compare(
    route: &str,
    fixture: &str,
    least: usize,
    ask: impl AsyncFn(Case) -> Response,
) {
    let full = std::env::var("AREA_PAGE_LANG_1_FULL").ok();
    let recorded = full.map_or_else(
        || fixture.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let (mut count, mut wrong) = (0, Vec::new());
    let mut lines = recorded.lines();
    let first: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let tokens: Vec<_> = first["payloads"]
        .as_array()
        .unwrap()
        .iter()
        .map(token)
        .collect();
    for line in lines {
        let mut case = expanded(line, &tokens);
        if case["route"] != route {
            continue;
        }
        count += 1;
        let events = Events::default();
        let world = case["world"].clone();
        let on = world["facebookOn"] == true;
        let cx = context(
            case["gotrue"].clone(),
            on,
            &case["env"],
            &events,
            None,
            None,
        )
        .await;
        let mut uri = format!("/auth/{route}{}", text(&case["query"]).unwrap());
        // The recording is older than the signature.
        if route == "confirm" {
            uri = signed(&uri);
        }
        let mut request = Request::builder().uri(uri);
        for (name, value) in case["headers"].as_object().unwrap() {
            let mut value = text(value).unwrap();
            if let Some((before, rest)) =
                value.split_once('@').filter(|(_, rest)| rest.contains('@'))
            {
                let (offset, after) = rest.split_once('@').unwrap();
                value = format!(
                    "{before}{}{after}",
                    seconds() + offset.parse::<i64>().unwrap()
                );
            }
            let name: HeaderName = name.parse().unwrap();
            // One character for each byte.
            let value: Vec<u8> = value.chars().map(|c| c.try_into().unwrap()).collect();
            request = request.header(name, HeaderValue::from_bytes(&value).unwrap());
        }
        SAID.take();
        let start = seconds();
        let answer = ask(Case {
            world,
            events: events.clone(),
            cx,
            request: request.body(Body::empty()).unwrap(),
        })
        .await;
        let mut got = shown(answer, start).await;
        got["events"] = json!(events.lock().unwrap().clone());
        got["logs"] = json!(SAID.take());
        if case["out"]["session"]
            .as_str()
            .is_some_and(|text| text.starts_with("sha256:"))
            && let Some(session) = text(&got["session"])
        {
            got["session"] = json!(format!("sha256:{}", hex(&Sha256::digest(session))));
        }
        // TypeScript asks for the claims and for the person at once, so it hears twice that the session was ended.
        if route == "facebook/connect/callback" && case["name"] == "a session: ended" {
            let asked = case["out"]["events"].as_array_mut().unwrap();
            assert_eq!((asked.len(), asked.pop()), (2, asked.first().cloned()));
        }
        // ⚠️ On purpose: a refresh token goes out once, also when the auth server is down (DECISIONS-2, 50), and a new sign-in does not
        // spend the one of the old session.
        let most = match case["name"].as_str().unwrap() {
            "a session: over, down" | "a session: soon, down" => Some(1),
            "an old session, renewed" | "an old session, refused" => Some(0),
            _ => None,
        };
        if let Some(most) = most {
            let renewal = "/token?grant_type=refresh_token";
            let asked = case["out"]["events"].as_array_mut().unwrap();
            let mut seen = 0;
            asked.retain(|event| {
                seen += usize::from(event[1] == renewal);
                event[1] != renewal || seen <= most
            });
            assert!(seen > most, "{}: {seen}", case["name"]);
        }
        if got != case["out"] {
            wrong.push(format!(
                "{} {}\n  ours {got}\n  want {}",
                case["name"], case["query"], case["out"]
            ));
        }
    }
    let few = wrong
        .iter()
        .take(12)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{few}",
        wrong.len()
    );
    assert!(count >= least, "{count}");
}

/// As `shown` of `oracle/routes.ts`. `start`: when the request came.
async fn shown(answer: Response, start: i64) -> Value {
    let status = answer.status().as_u16();
    let headers = answer.headers().clone();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let mut body = String::from_utf8(body.to_vec()).unwrap();
    let one = |name: &str| {
        headers
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    };
    let mut location = one("location");
    let whole = location.clone().unwrap_or_else(|| body.clone());
    let (mut cookies, mut pieces, mut names) = (Vec::new(), Vec::new(), Vec::new());
    for line in headers.get_all("set-cookie") {
        let line = line.to_str().unwrap();
        let (name, rest) = line.split_once('=').unwrap();
        assert!(!names.contains(&name.to_owned()), "two lines for {name}");
        names.push(name.to_owned());
        let value = rest.split(';').next().unwrap();
        let mut line = with_expires_hidden(line, start);
        let is_session = name
            .strip_prefix(SESSION)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        if is_session && !value.is_empty() {
            let at: u32 = name.rsplit_once('.').map_or(0, |(_, n)| n.parse().unwrap());
            pieces.push((at, value.to_owned()));
            line = line.replacen(value, "*", 1);
        }
        if name.starts_with("eno_handoff") {
            line = line.replacen(value, &format!("<{}>", value.len()), 1);
        }
        let transaction = ["eno_g_", "eno_fbc_"]
            .into_iter()
            .find(|start| name.starts_with(start));
        if let Some(kind) = transaction.filter(|_| !value.is_empty()) {
            let shown = transaction_shown(
                &decode_component(value).unwrap(),
                &whole,
                name.strip_prefix(kind).unwrap(),
            );
            line = line
                .replacen(name, &format!("{kind}<12>"), 1)
                .replacen(value, &shown, 1);
        }
        cookies.push(line);
    }
    cookies.sort_unstable();
    pieces.sort_unstable();
    let session = (!pieces.is_empty()).then(|| {
        let coded: String = pieces.into_iter().map(|(_, piece)| piece).collect();
        let bytes = base64::decode_lenient(coded.strip_prefix("base64-").unwrap());
        let mut session = json::parse_bytes(&bytes).unwrap();
        // Counted from now.
        if session["expires_in"].as_f64().unwrap() > 1e6 {
            session["expires_in"] = json!(0);
        }
        let left = to_number(session.get("expires_at")) - seconds() as f64;
        if (left - 3600.0).abs() < 20.0 {
            session["expires_at"] = json!("soon");
        }
        json::stringify(&session).unwrap()
    });
    if whole.contains("accounts.google") || whole.contains("facebook.com/") {
        location = location.map(|to| random_hidden(&to));
        body = random_hidden(&body);
    }
    json!({
        "status": status, "location": location, "cache": one("cache-control"), "type": one("content-type"), "body": body,
        "cookies": cookies, "session": session,
    })
}

fn with_expires_hidden(line: &str, start: i64) -> String {
    let Some((before, rest)) = line.split_once("Expires=") else {
        return line.to_owned();
    };
    let (date, after) = rest.split_once(';').unwrap();
    let life = line
        .split_once("Max-Age=")
        .unwrap()
        .1
        .split(';')
        .next()
        .unwrap();
    let life: i64 = life.parse().unwrap();
    // Another second may have begun since: any from the request's on will do.
    let right = (start..=seconds()).any(|now| date == http_date((now + life) * 1000));
    assert!(right, "{line}");
    format!("{before}Expires=*;{after}")
}

/// What must agree in a cookie and the address that goes with it.
fn transaction_shown(cookie: &str, to: &str, name: &str) -> String {
    let mut tx: Value = serde_json::from_str(cookie).unwrap();
    let (state, verifier) = (text(&tx["s"]).unwrap(), text(&tx["v"]).unwrap());
    assert!(to.contains(&format!("&state={state}&")), "{to}");
    assert!(to.contains(&format!("&code_challenge={}&", pkce_challenge(&verifier))));
    assert_eq!(state.strip_prefix("n.").unwrap_or(&state)[..12], *name);
    if let Some(nonce) = tx["n"].as_str() {
        assert!(to.contains(&format!("&nonce={}&", hex(&Sha256::digest(nonce)))));
    }
    for name in ["s", "n", "v"] {
        if let Some(value) = tx[name].as_str() {
            tx[name] = json!(format!("<{}>", value.len()));
        }
    }
    tx.to_string()
}

fn random_hidden(to: &str) -> String {
    let parts = to.split('&').map(|part| match part.split_once('=') {
        Some((name @ ("state" | "nonce" | "code_challenge"), value)) => {
            let random = value.strip_prefix("n.").unwrap_or(value);
            let mark = &value[..value.len() - random.len()];
            format!("{name}={mark}<{}>", random.len())
        }
        _ => part.to_owned(),
    });
    parts.collect::<Vec<_>>().join("&")
}
