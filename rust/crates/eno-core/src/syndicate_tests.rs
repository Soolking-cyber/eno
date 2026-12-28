//! Against what the TypeScript did: `w/shared-lib-56/oracle/pure.ts` and `db.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

use eno_base::edition::EditionConfig;
use eno_db::DbConfig;
use eno_fetch::HangUp;
use js_compat::intl::{Locale, format_number};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

use super::*;

const PRICES: &str = include_str!("../tests/fixtures/syndicate_price.jsonl");
const FLOWS: [&str; 2] = [
    include_str!("../tests/fixtures/syndicate_flow_1.jsonl"),
    include_str!("../tests/fixtures/syndicate_flow_2.jsonl"),
];

/// `formatMoneyFull(price, currency, 'vi')`, for as long as `eno_base::vnd` has no body.
fn money(price: f64, currency: &str) -> String {
    let amount = format_number(js_compat::number::round(price), Locale::Vi, 0, 3);
    if currency == "₫" {
        format!("{amount} đ")
    } else {
        format!("{currency}{amount}")
    }
}

fn price_lines(money: Money) {
    let mut lines = 0;
    for line in PRICES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let price = case["price"].as_str().unwrap().parse().unwrap();
        let got = price_line_with(
            money,
            price,
            case["currency"].as_str().unwrap(),
            case["type"].as_str(),
            case["unit"].as_str(),
        );
        assert_eq!(got, case["out"], "{line}");
        lines += 1;
    }
    assert!(lines > 500, "{lines}");
}

#[test]
fn the_money_lines_of_the_typescript() {
    price_lines(money);
}

#[test]
fn the_money_lines_with_the_shared_format() {
    price_lines(money_vi);
}

#[derive(Clone, Default)]
struct Services {
    /// The answers of the two services for the case that runs: a status, or `"close"`.
    replies: Arc<Mutex<(Value, Value)>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

/// Telegram and Facebook on this machine.
fn services() -> (String, Services) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Services::default();
    let shared = state.clone();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut piece = [0; 4096];
                let (head, body) = loop {
                    let size = stream.read(&mut piece).unwrap();
                    assert!(size > 0);
                    got.extend_from_slice(&piece[..size]);
                    let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8(got[..end].to_vec()).unwrap();
                    let size: usize = head
                        .to_ascii_lowercase()
                        .split("content-length: ")
                        .nth(1)
                        .and_then(|rest| rest.lines().next()?.parse().ok())
                        .unwrap();
                    if got.len() >= end + 4 + size {
                        break (head, String::from_utf8(got[end + 4..].to_vec()).unwrap());
                    }
                };
                let mut first = head.split(' ');
                let (method, path) = (first.next().unwrap(), first.next().unwrap());
                let kind = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(": ")?;
                        name.eq_ignore_ascii_case("content-type").then_some(value)
                    })
                    .unwrap();
                let telegram = path.starts_with("/tg/");
                let real = if telegram {
                    path.replacen("/tg", "https://api.telegram.org", 1)
                } else {
                    path.replacen("/fb", "https://graph.facebook.com/v21.0", 1)
                };
                shared
                    .asked
                    .lock()
                    .unwrap()
                    .push(json!({ "url": real, "method": method, "type": kind, "body": body }));
                let replies = shared.replies.lock().unwrap().clone();
                let reply = if telegram { replies.0 } else { replies.1 };
                if let Some(status) = reply.as_u64() {
                    let _ = stream.write_all(
                        format!("HTTP/1.1 {status} X\r\ncontent-length: 11\r\nconnection: close\r\n\r\n{{\"ok\":true}}")
                            .as_bytes(),
                    );
                }
            });
        }
    });
    (url, state)
}

impl Services {
    fn expect(&self, case: &Value) {
        *self.replies.lock().unwrap() = (case["telegram"].clone(), case["facebook"].clone());
        self.asked.lock().unwrap().clear();
    }

    fn asked(&self) -> Value {
        let mut asked = self.asked.lock().unwrap().clone();
        asked.sort_by_key(|r| r["url"].as_str().unwrap().to_owned());
        Value::Array(asked)
    }
}

fn config(env: &Value) -> Config {
    Config::new(
        env.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned())),
    )
}

fn outlets(url: &str, env: &Value) -> Outlets {
    Outlets {
        fetch: Fetch::inside(HangUp::Fails, &[url]).unwrap(),
        config: SyndicateConfig::new(&config(env)),
        telegram_api: format!("{url}/tg"),
        graph_api: format!("{url}/fb"),
        money,
    }
}

fn input(v: &Value) -> SyndicationInput {
    let text = |key: &str| v[key].as_str().map(str::to_owned);
    SyndicationInput {
        id: text("id").unwrap(),
        title: text("title").unwrap(),
        price: v["price"].as_f64().unwrap(),
        currency: text("currency").unwrap(),
        listing_type: text("listingType"),
        price_unit: text("priceUnit"),
        location: text("location").unwrap(),
        district: text("district"),
        image: text("image"),
        category_name: text("categoryName").unwrap(),
    }
}

fn blocks() -> Vec<Value> {
    FLOWS
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The questions to the two services, byte for byte, and whether the Page counts as posted. No database.
#[tokio::test]
async fn the_channels_are_asked_as_the_typescript_asks_them() {
    let (url, services) = services();
    let mut env = Value::Null;
    let mut cases = 0;
    for case in blocks() {
        if case.get("env").is_some() {
            env = case["env"].clone();
            continue;
        }
        if case["requests"] == json!([]) {
            continue;
        }
        let out = outlets(&url, &env);
        let l = input(&case["input"]);
        let text = out.caption(&l);
        services.expect(&case);
        let ((), posted) =
            futures_util::future::join(out.post_telegram(&l, &text), out.post_facebook(&l, &text))
                .await;
        assert_eq!(services.asked(), case["requests"], "{env} {case}");
        assert_eq!(posted, case["posts"] != json!([]), "{env} {case}");
        cases += 1;
    }
    assert!(cases > 40, "{cases}");
}

/// Takes every question and never answers; says when one has come.
async fn silent() -> (String, tokio::sync::mpsc::UnboundedReceiver<()>) {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (heard, asked) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            assert!(stream.read(&mut [0; 4096]).await.unwrap() > 0);
            open.push(stream);
            let _ = heard.send(());
        }
    });
    (url, asked)
}

fn page_only() -> Value {
    json!({ "NEXT_PUBLIC_ENO_EDITION": "marketplace", "FB_PAGE_ID": "page0", "FB_PAGE_TOKEN": "tok" })
}

fn a_posted_input() -> SyndicationInput {
    let case = blocks()
        .into_iter()
        .find(|c| c.get("env").is_none() && c["posts"] != json!([]))
        .unwrap();
    input(&case["input"])
}

/// The Page has the question and may have published the post, so it counts as posted (TypeScript waits for the answer).
#[tokio::test]
async fn a_page_that_does_not_answer_in_time_may_have_posted() {
    let (url, mut asked) = silent().await;
    let out = outlets(&url, &page_only());
    let l = a_posted_input();
    let post = tokio::spawn(async move { out.post_facebook(&l, "text").await });
    asked.recv().await.unwrap();
    // From here the clock runs only to the next deadline.
    tokio::time::pause();
    let sent = tokio::time::Instant::now();
    assert!(post.await.unwrap());
    let waited = sent.elapsed();
    assert!(
        waited > Duration::from_secs(19) && waited < Duration::from_secs(21),
        "{waited:?}"
    );
}

#[tokio::test]
async fn a_page_that_is_not_reached_has_not_posted() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let out = outlets(&url, &page_only());
    assert!(!out.post_facebook(&a_posted_input(), "text").await);
}

#[test]
fn no_key_is_printed() {
    let env = json!({ "TELEGRAM_BOT_TOKEN": "word1", "TELEGRAM_CHAT_ID": "c", "FB_PAGE_ID": "p", "FB_PAGE_TOKEN": "word2" });
    let printed = format!("{:?}", SyndicateConfig::new(&config(&env)));
    assert!(!printed.contains("word"), "{printed}");
    let logged = outlets("http://127.0.0.1:9", &env).without_tokens("bad word1, bad word2".into());
    assert_eq!(logged, "bad [token], bad [token]");
}

/// `SYNDICATE_DB="$(fleetdb shared-lib-56)"`; the tables it uses are emptied. The functions run with the rights of
/// `oracle/grants.toml` and no more; `role.mjs --apply` made the login.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_posts_and_rows_as_the_typescript() {
    let url = std::env::var("SYNDICATE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let login = url.replace("//postgres@", "//eno_rust_lib_56@");
    assert_ne!(login, url);
    let db = Db::connect(&DbConfig::new(&login).unwrap()).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (server, services) = services();
    let mut cx: Option<SyndicateCx> = None;
    let mut cases = 0;
    for case in blocks() {
        if let Some(env) = case.get("env") {
            for sql in case["seed"].as_array().unwrap() {
                let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
                sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
            }
            let edition = EditionConfig::from_env(|key| {
                env.get(key).and_then(Value::as_str).map(str::to_owned)
            })
            .unwrap();
            cx = Some(SyndicateCx {
                db: db.clone(),
                scope: EditionScope::new(db.clone(), &edition),
                out: outlets(&server, env),
            });
            continue;
        }
        let cx = cx.as_ref().unwrap();
        sqlx::query("TRUNCATE social_posts, rl_window")
            .execute(&mut admin)
            .await
            .unwrap();
        let prior = case["prior"].as_i64().unwrap();
        if prior > 0 {
            sqlx::query(
                "INSERT INTO rl_window (name, key, window_start, count, expires_at) VALUES ('syndicate', \
                 $1 || ':' || to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD'), \
                 to_timestamp(floor(extract(epoch FROM now()) / 86400) * 86400), $2::int, now() + interval '2 days')",
            )
            .bind(&cx.out.config.dest)
            .bind(prior)
            .execute(&mut admin)
            .await
            .unwrap();
        }
        services.expect(&case);
        syndicate_listing_if_public(cx, input(&case["input"])).await;
        assert_eq!(services.asked(), case["requests"], "{case}");

        let posts = sqlx::query(
            "SELECT listing_id, channel, status FROM social_posts ORDER BY listing_id, channel",
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let posts: Vec<Value> = posts
            .iter()
            .map(|r| {
                json!({ "listing_id": r.get::<String, _>(0), "channel": r.get::<String, _>(1), "status": r.get::<String, _>(2) })
            })
            .collect();
        assert_eq!(json!(posts), case["posts"], "{case}");
        let quota = sqlx::query(
            "SELECT regexp_replace(key, '\\d{4}-\\d\\d-\\d\\d$', 'DAY'), count::int FROM rl_window \
             WHERE name = 'syndicate' ORDER BY key",
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let quota: Vec<Value> = quota
            .iter()
            .map(|r| json!([r.get::<String, _>(0), r.get::<i32, _>(1)]))
            .collect();
        assert_eq!(json!(quota), case["quota"], "{case}");
        cases += 1;
    }
    assert!(cases > 150, "{cases}");

    // No answer in time (20 s of real time): the row is there, so the daily job leaves the listing alone.
    sqlx::query("TRUNCATE social_posts, rl_window")
        .execute(&mut admin)
        .await
        .unwrap();
    let env = page_only();
    let edition =
        EditionConfig::from_env(|key| env.get(key).and_then(Value::as_str).map(str::to_owned))
            .unwrap();
    let (server, _asked) = silent().await;
    let cx = SyndicateCx {
        db: db.clone(),
        scope: EditionScope::new(db, &edition),
        out: outlets(&server, &env),
    };
    let l = a_posted_input();
    let id = l.id.clone();
    syndicate_listing_if_public(&cx, l).await;
    let posted: Vec<String> =
        sqlx::query_scalar("SELECT listing_id FROM social_posts WHERE channel = 'facebook'")
            .fetch_all(&mut admin)
            .await
            .unwrap();
    assert_eq!(posted, [id]);
}
