//! `src/app/api/signup-prompt/route.ts`; unit `area:signup-prompt#1`, note `area-signup-prompt-1.md`.
//!
//! One anonymous +1 on today's total for a "Join eno" prompt event, a sign-in gate's action or a step of the teacher form. Always a
//! bodyless 204, whatever happens: it is a beacon, and nobody reads the reply.

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
};
use eno_base::{
    bot_ua::is_bot_user_agent,
    consent_value::is_production_eno_host,
    edition::Edition,
    log::{ErrorInfo, log_error},
    signup_prompt::ContextClass,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{ClientIp, RateLimiter, exports, read_bytes};
use js_compat::{number::from_text, text::utf16_len};
use serde_json::{Map, Value};

use crate::signup_prompt_counter::{
    Chosen, LIMIT, LISTS, Lists, add, choose, counter_key_for, event, log_op, parse_body,
    same_origin,
};

/// UTF-16 units of the text, and bytes where the request names its length.
const MAX_BODY: usize = 256;
/// A body with more bytes is over [`MAX_BODY`] units whatever it holds: three bytes a unit at most, and a byte-order mark.
const MOST_BYTES: usize = MAX_BODY * 3 + 3;
/// TypeScript counts only in a production build. A local run of this service may be wired to the live database, so only the live
/// container has this setting, with the value `true`; the `Host` check alone would not keep a local run out of the totals.
const LIVE: &str = "ENO_RS_COUNT_BEACONS";

type Answer = (StatusCode, [(HeaderName, &'static str); 1]);

const NO_CONTENT: Answer = (
    StatusCode::NO_CONTENT,
    [(header::CACHE_CONTROL, "no-store")],
);

/// What the route takes from units of `eno_base`.
#[derive(Clone, Copy)]
struct Shared {
    host: fn(Option<&str>) -> bool,
    bot: fn(&str) -> bool,
    lists: Lists,
    /// The key of the total, built after the limiter answered: the day is that of this moment.
    key: fn(Chosen<'_>, Option<&Value>, Edition, i64) -> Option<String>,
    log: fn(ErrorInfo, Map<String, Value>),
}

const SHARED: Shared = Shared {
    host: is_production_eno_host,
    bot: is_bot_user_agent,
    lists: LISTS,
    key,
    log: log_error,
};

fn key(chosen: Chosen<'_>, class: Option<&Value>, site: Edition, now_ms: i64) -> Option<String> {
    let event = event(chosen)?;
    Some(counter_key_for(
        event,
        &ContextClass::parse(class),
        site,
        now_ms,
    ))
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/signup-prompt", exports().post(record).done())
}

async fn record(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> Answer {
    let live = cx.config.get(LIVE) == Some("true");
    // As `edition.ts`: every word but this one is the services edition.
    let site = if cx.config.get("NEXT_PUBLIC_ENO_EDITION") == Some("marketplace") {
        Edition::Marketplace
    } else {
        Edition::Services
    };
    if live {
        serve(SHARED, &cx.db, site, &ip, request).await;
    }
    NO_CONTENT
}

/// A header as TypeScript reads it: a byte is a character. Of a repeated header `node:http` keeps the first line, as it does for `Host`,
/// `User-Agent` and `Content-Length`; `Origin` is not among those, and its lines are joined.
fn read_header(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let lines = if name == header::ORIGIN {
        usize::MAX
    } else {
        1
    };
    let mut all = headers
        .get_all(name)
        .iter()
        .take(lines)
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect());
    let first: String = all.next()?;
    Some(all.fold(first, |joined, next: String| joined + ", " + &next))
}

/// The checks that need only the headers, in the order of TypeScript.
fn admitted(shared: &Shared, headers: &HeaderMap) -> bool {
    let host = read_header(headers, header::HOST);
    if !(shared.host)(host.as_deref()) {
        return false;
    }
    let origin = read_header(headers, header::ORIGIN);
    if !same_origin(origin.as_deref(), host.as_deref().unwrap_or_default()) {
        return false;
    }
    // A missing User-Agent is not a bot here.
    if (shared.bot)(&read_header(headers, header::USER_AGENT).unwrap_or_default()) {
        return false;
    }
    // What is not a number is NaN, which is not more than anything.
    let length = read_header(headers, header::CONTENT_LENGTH);
    !length.is_some_and(|length| from_text(&length) > MAX_BODY as f64)
}

/// The body of an admitted request as JSON. The content type is not looked at.
async fn body(request: Request) -> Option<Value> {
    let bytes = read_bytes(request, MOST_BYTES).await.ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // `Request.text()` drops one byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if utf16_len(text) > MAX_BODY {
        return None;
    }
    parse_body(text)
}

/// Everything after the production check. Only an event that names a counter reaches the limiter, so junk uses no budget.
async fn serve(shared: Shared, db: &Db, site: Edition, ip: &str, request: Request) {
    if !admitted(&shared, request.headers()) {
        return;
    }
    let Some(body) = body(request).await else {
        return;
    };
    if choose(&body, &shared.lists).is_none() {
        return;
    }
    let counted = tally(shared, db.clone(), site, ip.to_owned(), body);
    // A beacon's sender has often left by now; the count is written all the same.
    if let Err(error) = db.run_to_end(counted).await {
        tracing::error!(%error, "signup-prompt: the count was lost");
    }
}

/// One attempt at the limiter, then one increment. The limiter passes what it cannot count, and a failed increment only goes to the log.
async fn tally(
    shared: Shared,
    db: Db,
    site: Edition,
    ip: String,
    body: Value,
) -> Result<(), DbError> {
    if !db.check(&LIMIT, &ip).await.allowed {
        return Ok(());
    }
    let Some(chosen) = choose(&body, &shared.lists) else {
        return Ok(());
    };
    let now_ms = (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
    let Some(key) = (shared.key)(chosen, body.get("c"), site, now_ms) else {
        return Ok(());
    };
    if let Err(error) = add(&db, &key).await {
        let error = ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        };
        let op = Value::String(log_op(chosen).to_owned());
        (shared.log)(error, Map::from_iter([("op".to_owned(), op)]));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        collections::HashMap,
        future::Future,
        sync::{Arc, LazyLock, Mutex},
    };

    use axum::{
        body::Body,
        http::{HeaderValue, Method},
    };
    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde::Deserialize;
    use sqlx::{Connection, PgConnection, Row};

    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/area-signup-prompt-1.jsonl");

    /// What TypeScript answered for the units this route asks, and its lists.
    #[derive(Deserialize)]
    struct Head {
        day: String,
        ua: String,
        host: HashMap<String, bool>,
        bot: HashMap<String, bool>,
        prompt: Vec<String>,
        gates: Vec<String>,
        actions: Vec<String>,
        teacher: Vec<String>,
        classes: Vec<String>,
    }

    static HEAD: LazyLock<Head> =
        LazyLock::new(|| serde_json::from_str(FIXTURE.lines().next().unwrap()).unwrap());

    #[derive(Deserialize)]
    struct Case {
        h: Option<Vec<(String, String)>>,
        s: Option<String>,
        x: Option<Vec<u8>>,
        key: Option<String>,
    }

    fn listed(list: &[String], value: &Value) -> bool {
        value
            .as_str()
            .is_some_and(|word| list.iter().any(|one| one == word))
    }

    /// Stands for the key of `signup-prompt.ts` without the day and the edition, as the fixture writes it.
    fn test_key(chosen: Chosen<'_>, class: Option<&Value>, _: Edition, _: i64) -> Option<String> {
        let class = class.filter(|class| listed(&HEAD.classes, class));
        let class = class.and_then(Value::as_str).unwrap_or("unknown");
        let word = |value: &Value| value.as_str().map(str::to_owned);
        Some(match chosen {
            Chosen::Prompt(e) => format!("signup-prompt~{}:{class}", word(e)?),
            Chosen::Gate(g, a) => format!("signin-gate~{}:{}:{class}", word(g)?, word(a)?),
            Chosen::Teacher(t) => format!("teacher-form~{}:{class}", word(t)?),
        })
    }

    static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn test_log(_: ErrorInfo, context: Map<String, Value>) {
        LOGGED
            .lock()
            .unwrap()
            .push(Value::Object(context).to_string());
    }

    const TEST: Shared = Shared {
        host: |host| HEAD.host[host.unwrap_or("\0none")],
        bot: |ua| HEAD.bot[ua],
        lists: Lists {
            prompt: |v| listed(&HEAD.prompt, v),
            counted_gate: |v| listed(&HEAD.gates, v) && v != "timed",
            action: |v| listed(&HEAD.actions, v),
            teacher: |v| listed(&HEAD.teacher, v),
        },
        key: test_key,
        log: test_log,
    };

    fn request(headers: &[(String, String)], body: impl Into<Body>) -> Request {
        let mut request = Request::builder().method(Method::POST);
        for (name, value) in headers {
            // The fixture has a character for each byte of a header.
            let value = if value == "@" { &HEAD.ua } else { value };
            let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
            request = request.header(name, HeaderValue::from_bytes(&bytes).unwrap());
        }
        request.body(body.into()).unwrap()
    }

    fn usual() -> Vec<(String, String)> {
        [
            ("host", "eno.vn"),
            ("origin", "https://eno.vn"),
            ("user-agent", "@"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec()
    }

    fn run<T>(work: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(work)
    }

    /// Every case of the fixture: the key TypeScript counted, or none.
    async fn replay(shared: Shared, key_of: fn(&str) -> String) -> (usize, Vec<String>) {
        let mut cases = 0;
        let mut wrong = Vec::new();
        for line in FIXTURE.lines().skip(1) {
            let case: Case = serde_json::from_str(line).unwrap();
            cases += 1;
            let headers = case.h.unwrap_or_else(usual);
            let body = case.s.map_or_else(|| case.x.unwrap(), String::into_bytes);
            let request = request(&headers, body);
            let got = if admitted(&shared, request.headers()) {
                super::body(request).await.and_then(|body| {
                    let chosen = choose(&body, &shared.lists)?;
                    (shared.key)(
                        chosen,
                        body.get("c"),
                        Edition::Marketplace,
                        1_790_874_000_000,
                    )
                })
            } else {
                None
            };
            let expected = case.key.as_deref().map(key_of);
            if got != expected {
                wrong.push(format!("{line} => {got:?}"));
            }
        }
        (cases, wrong)
    }

    #[test]
    fn what_is_counted_is_what_typescript_counts() {
        let (cases, wrong) = run(replay(TEST, str::to_owned));
        assert!(cases > 300, "{cases}");
        assert!(
            wrong.is_empty(),
            "{} wrong: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    /// The same through `eno_base`, keys with their day and edition included.
    #[test]
    fn what_is_counted_through_eno_base_is_what_typescript_counts() {
        let full = |key: &str| key.replace('~', &format!(":{}:marketplace:", HEAD.day));
        let (_, wrong) = run(replay(SHARED, full));
        assert!(
            wrong.is_empty(),
            "{} wrong: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    #[test]
    fn headers_are_read_as_fetch_reads_them() {
        let mut headers = HeaderMap::new();
        assert_eq!(read_header(&headers, header::ORIGIN), None);
        for value in [b"a".as_slice(), b"\xe9"] {
            headers.append(header::ORIGIN, HeaderValue::from_bytes(value).unwrap());
        }
        assert_eq!(read_header(&headers, header::ORIGIN).unwrap(), "a, é");
    }

    /// The answers of `oracle/headers.mjs`: `node:http` keeps the first line of these and joins only `Origin` (Node refuses a
    /// second `Content-Length`, Bun keeps the first).
    #[test]
    fn of_a_repeated_header_the_first_line_counts() {
        let shared = Shared {
            host: |host| host == Some("eno.vn"),
            bot: |ua| ua.contains("Googlebot"),
            ..TEST
        };
        let cases: [(&[(&str, &str)], bool); 8] = [
            (&[("user-agent", "X"), ("user-agent", "Googlebot")], true),
            (&[("user-agent", "Googlebot"), ("user-agent", "X")], false),
            (&[("user-agent", ""), ("user-agent", "Googlebot")], true),
            (&[("host", "eno.vn"), ("host", "b")], true),
            (&[("host", "b"), ("host", "eno.vn")], false),
            (
                &[("content-length", "300"), ("content-length", "300")],
                false,
            ),
            (&[("origin", "https://eno.vn")], true),
            (
                &[("origin", "https://eno.vn"), ("origin", "https://eno.vn")],
                false,
            ),
        ];
        for (lines, expected) in cases {
            let mut headers = HeaderMap::new();
            if lines[0].0 != "host" {
                headers.insert(header::HOST, HeaderValue::from_static("eno.vn"));
            }
            for (name, value) in lines {
                headers.append(*name, HeaderValue::from_static(value));
            }
            assert_eq!(admitted(&shared, &headers), expected, "{lines:?}");
        }
    }

    fn cx(database: &str, values: &[(&str, &str)]) -> Cx {
        let values = values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
        Cx {
            db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(values)),
        }
    }

    /// Without the live setting nothing is looked at: the functions of `eno_base` and the database, which here is nowhere, are not asked.
    #[test]
    fn a_service_that_is_not_live_counts_nothing() {
        run(async {
            for values in [&[][..], &[(LIVE, "1")], &[(LIVE, "TRUE")]] {
                let cx = cx("postgresql://postgres@127.0.0.1:9/none", values);
                let ip = Extension(ClientIp("203.0.113.7".into()));
                let request = request(&usual(), r#"{"e":"shown"}"#);
                let (status, headers) = record(State(cx), ip, request).await;
                assert_eq!(status, StatusCode::NO_CONTENT);
                assert_eq!(headers, [(header::CACHE_CONTROL, "no-store")]);
            }
        });
    }

    async fn rows(sql: &mut PgConnection, query: &'static str) -> Vec<String> {
        let rows = sqlx::query(query).fetch_all(sql).await.unwrap();
        rows.iter().map(|row| row.get(0)).collect()
    }

    #[test]
    #[ignore = "needs a throwaway database"]
    fn the_rows_left_behind() {
        let url = std::env::var("SIGNUP_PROMPT_DB").unwrap();
        assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
        run(async {
            let db = cx(&url, &[]).db;
            let mut sql = PgConnection::connect(&url).await.unwrap();
            let send = async |ip: &str, body: &'static str| {
                let request = request(&usual(), body);
                serve(TEST, &db, Edition::Marketplace, ip, request).await;
            };
            let total = "SELECT key || '=' || value::text FROM kv_store ORDER BY key";
            // Junk uses no budget; then 60 of 61 are counted, a number in JSON, for 400 days.
            for _ in 0..70 {
                send("203.0.113.7", r#"{"e":"hacked"}"#).await;
            }
            for _ in 0..61 {
                send("203.0.113.7", r#"{"e":"shown"}"#).await;
            }
            assert_eq!(
                rows(&mut sql, total).await,
                ["signup-prompt~shown:unknown=60"]
            );
            let ttl =
                "SELECT round(extract(epoch FROM expires_at - now()) / 86400)::text FROM kv_store";
            assert_eq!(rows(&mut sql, ttl).await, ["400"]);
            let spent = "SELECT name || ' ' || key || ' ' || sum(count)::text FROM rl_window GROUP BY name, key";
            assert_eq!(
                rows(&mut sql, spent).await,
                ["signup-prompt 203.0.113.7 61"]
            );
            // Two addresses of one /64 have two budgets: the key is the whole address.
            send("2001:db8::1", r#"{"t":"published"}"#).await;
            send("2001:db8::2", r#"{"t":"published"}"#).await;
            let keys = "SELECT key FROM rl_window ORDER BY key";
            assert_eq!(
                rows(&mut sql, keys).await,
                ["2001:db8::1", "2001:db8::2", "203.0.113.7"]
            );

            // The sender leaves while the count is under way.
            {
                let mut gone = std::pin::pin!(send("198.51.100.1", r#"{"g":"chat","a":"open"}"#));
                let left = std::future::poll_fn(|cx| {
                    let _ = gone.as_mut().poll(cx);
                    std::task::Poll::Ready(())
                });
                left.await;
            }
            let gate =
                "SELECT value::text FROM kv_store WHERE key = 'signin-gate~chat:open:unknown'";
            for _ in 0..200 {
                if !rows(&mut sql, gate).await.is_empty() {
                    break;
                }
                tokio::task::yield_now().await;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(rows(&mut sql, gate).await, ["1"]);

            // A value that is not a number makes the increment fail: one line in the log, with the op of its counter.
            assert!(LOGGED.lock().unwrap().is_empty());
            sqlx::query(
                "UPDATE kv_store SET value = '\"x\"' WHERE key = 'signin-gate~chat:open:unknown'",
            )
            .execute(&mut sql)
            .await
            .unwrap();
            send("198.51.100.2", r#"{"g":"chat","a":"open"}"#).await;
            assert_eq!(*LOGGED.lock().unwrap(), [r#"{"op":"signin-gate.count"}"#]);

            // A broken limiter does not stop the count.
            sqlx::query("ALTER TABLE rl_window RENAME TO rl_window_away")
                .execute(&mut sql)
                .await
                .unwrap();
            send("203.0.113.7", r#"{"e":"shown"}"#).await;
            assert_eq!(
                rows(&mut sql, total).await[1],
                "signup-prompt~shown:unknown=61"
            );
        });
    }
}
