//! The money path of POST /api/translate on real tables and the service's own login: caps, limits, the day's budget, the next
//! provider, a provider that stays silent, two equal requests at once and a visitor who leaves. The providers are on this machine.

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{Router, body::Body, http::Request};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::{sleep, timeout},
};
use tower::ServiceExt;

/// What a provider of this machine does with a question.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Translates,
    /// Answers once this many questions have been asked.
    WaitsFor(usize),
    Refuses(u16),
    StaysSilent,
}

#[derive(Clone)]
struct Provider {
    url: String,
    asked: Arc<AtomicUsize>,
    does: watch::Sender<Does>,
}

impl Provider {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn now(&self, does: Does) {
        self.does.send_replace(does);
    }
}

async fn read(stream: &mut TcpStream) -> Option<Value> {
    let mut got = Vec::new();
    loop {
        let mut piece = [0; 4096];
        let n = stream.read(&mut piece).await.ok()?;
        if n == 0 {
            return None;
        }
        got.extend_from_slice(&piece[..n]);
        let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        if let Ok(body) = serde_json::from_slice(&got[end + 4..]) {
            return Some(body);
        }
    }
}

/// Azure's answer for `[{Text}]`, or Claude's for a message that holds a JSON array of one text.
fn translated(question: &Value) -> Value {
    if let Some(texts) = question.as_array() {
        let out: Vec<Value> = texts
            .iter()
            .map(|t| json!({ "translations": [{ "text": format!("[az]{}", t["Text"].as_str().unwrap_or_default()) }] }))
            .collect();
        return out.into();
    }
    let sent = question["messages"][0]["content"][0]["text"].as_str();
    let texts: Vec<String> = serde_json::from_str(sent.unwrap_or("[]")).expect("a JSON array");
    let out: Vec<String> = texts.iter().map(|t| format!("[cl]{t}")).collect();
    json!({
        "model": "m", "stop_reason": "end_turn", "usage": { "input_tokens": 1, "output_tokens": 1 },
        "content": [{ "type": "text", "text": Value::from(out).to_string() }],
    })
}

async fn provider() -> Provider {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let asked = Arc::new(AtomicUsize::new(0));
    let (does, watched) = watch::channel(Does::Translates);
    let counted = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (counted, mut watched) = (counted.clone(), watched.clone());
            tokio::spawn(async move {
                let Some(question) = read(&mut stream).await else {
                    return;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let does = *watched.borrow_and_update();
                let (status, body) = match does {
                    Does::StaysSilent => return sleep(Duration::from_secs(120)).await,
                    Does::Refuses(status) => (status, json!({ "error": "no" })),
                    Does::WaitsFor(all) => {
                        while counted.load(Ordering::SeqCst) < all {
                            sleep(Duration::from_millis(10)).await;
                        }
                        (200, translated(&question))
                    }
                    Does::Translates => (200, translated(&question)),
                };
                let body = body.to_string();
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes()).await;
            });
        }
    });
    Provider { url, asked, does }
}

/// The whole server as production starts it, with a translator of its own.
fn server(azure: &Provider, claude: &Provider) -> Router {
    let (azure, claude) = (azure.url.clone(), claude.url.clone());
    let database = common::url("eno_rust_bench");
    let var = move |name: &str| match name {
        "AZURE_TRANSLATOR_KEY" | "ANTHROPIC_API_KEY" => Some("key".to_owned()),
        "AZURE_TRANSLATOR_ENDPOINT" => Some(azure.clone()),
        "ANTHROPIC_BASE_URL" => Some(claude.clone()),
        "EDGE_SECRET" => Some("edge-secret-of-a-test-0123456789".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        "ENO_RS_DATABASE_URL" => Some(database.clone()),
        _ => None,
    };
    let guard =
        eno_guard::Guard::new(eno_server::settings(&var).expect("settings")).expect("guard");
    let pilot = eno_server::pilot(&var).expect("pilot");
    let db = eno_server::database(&var).expect("database");
    eno_server::app(guard, pilot, db).expect("app")
}

async fn ask(app: &Router, ip: &str, texts: &[String]) -> (u16, Value) {
    let request = Request::post("/api/translate")
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge-secret-of-a-test-0123456789")
        .header("cf-connecting-ip", ip)
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "texts": texts, "target": "ko" }).to_string(),
        ))
        .expect("request");
    let answer = app.clone().oneshot(request).await.expect("answer");
    let status = answer.status().as_u16();
    let body = axum::body::to_bytes(answer.into_body(), 1 << 20)
        .await
        .expect("body");
    (status, serde_json::from_slice(&body).expect("JSON"))
}

async fn charged() -> i64 {
    let mut owner = common::owner().await;
    sqlx::query_scalar(
        "SELECT coalesce((SELECT (value #>> '{}')::bigint FROM kv_store
           WHERE key = 'translate:chars:'||to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD')), 0)",
    )
    .fetch_one(&mut owner)
    .await
    .expect("charged")
}

async fn rows(value: &str) -> i64 {
    let mut owner = common::owner().await;
    sqlx::query_scalar(r#"SELECT count(*) FROM "Translation" WHERE value = $1"#)
        .bind(value)
        .fetch_one(&mut owner)
        .await
        .expect("rows")
}

async fn reset_the_day() {
    let mut owner = common::owner().await;
    sqlx::query(
        "DELETE FROM kv_store WHERE key = 'translate:chars:'||to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD')",
    )
    .execute(&mut owner)
    .await
    .expect("reset");
}

/// One test, step by step: the day's budget is one row for everybody.
#[tokio::test]
async fn the_money_path() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let text = |name: &str| vec![format!("Wooden chair {name} {nonce}")];
    let ip = |n: u8| format!("198.51.100.{n}");
    let mut owner = common::owner().await;
    sqlx::query("DELETE FROM rl_window WHERE key LIKE '%198.51.100.%'")
        .execute(&mut owner)
        .await
        .expect("limits of an earlier run");
    reset_the_day().await;
    let (azure, claude) = (provider().await, provider().await);
    let app = server(&azure, &claude);

    // Caps: refused before anything is counted or asked.
    let many: Vec<String> = (0..251).map(|i| format!("chair {i} {nonce}")).collect();
    let long = vec![format!("chair {nonce} {}", "a ".repeat(15_000))];
    for texts in [&many, &long] {
        let (status, body) = ask(&app, &ip(1), texts).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(body["error"], "Too many new texts in one request");
    }
    assert_eq!((azure.asked(), claude.asked(), charged().await), (0, 0, 0));

    // A new text is paid once, stored, and free from then on.
    let first = text("one");
    let want = json!({ "translations": [format!("[az]{}", first[0])] });
    assert_eq!(ask(&app, &ip(2), &first).await, (200, want.clone()));
    assert_eq!(ask(&app, &ip(2), &first).await, (200, want));
    assert_eq!(azure.asked(), 1);
    let cost = i64::try_from(first[0].len()).expect("length");
    assert_eq!(charged().await, cost);

    // Two equal requests at once: both are answered and charged, one row is left.
    let twin = text("twin");
    azure.now(Does::WaitsFor(3));
    let (a, b) = (ip(3), ip(4));
    let (a, b) = tokio::join!(ask(&app, &a, &twin), ask(&app, &b, &twin));
    let want = format!("[az]{}", twin[0]);
    assert_eq!(a, (200, json!({ "translations": [want] })));
    assert_eq!(a, b);
    assert_eq!((azure.asked(), rows(&want).await), (3, 1));
    assert_eq!(
        charged().await,
        cost + 2 * i64::try_from(twin[0].len()).expect("length")
    );

    // A visitor who leaves after the charge: the translation still reaches the table.
    let gone = text("gone");
    azure.now(Does::WaitsFor(5));
    let left = timeout(Duration::from_millis(500), ask(&app, &ip(5), &gone)).await;
    assert!(left.is_err());
    assert_eq!(azure.asked(), 4);
    // The fifth question lets the fourth be answered.
    ask(&app, &ip(6), &text("after")).await;
    let want = format!("[az]{}", gone[0]);
    let started = Instant::now();
    while rows(&want).await == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "never stored");
        sleep(Duration::from_millis(50)).await;
    }

    // Six billable requests a minute for an address; the next gets the source and asks nobody, and what is stored still comes.
    azure.now(Does::Translates);
    let second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs()
        % 60;
    if second > 45 {
        sleep(Duration::from_secs(61 - second)).await;
    }
    for n in 0..6 {
        let (status, body) = ask(&app, &ip(7), &text(&format!("limit {n}"))).await;
        assert_eq!((status, body.get("partial")), (200, None), "{n}: {body}");
    }
    let (asked, before) = (azure.asked(), charged().await);
    let seventh = text("limit 7");
    let want = json!({ "translations": seventh, "partial": true });
    assert_eq!(ask(&app, &ip(7), &seventh).await, (200, want));
    assert_eq!((azure.asked(), charged().await), (asked, before));
    let (status, body) = ask(&app, &ip(7), &first).await;
    assert_eq!((status, body.get("partial")), (200, None), "{body}");

    // Azure refuses its key: Claude answers in the same request.
    azure.now(Does::Refuses(401));
    let app = server(&azure, &claude);
    let fallback = text("fallback");
    let want = json!({ "translations": [format!("[cl]{}", fallback[0])] });
    assert_eq!(ask(&app, &ip(8), &fallback).await, (200, want));
    assert_eq!(claude.asked(), 1);

    // Both refuse: the source, `partial`, and no row.
    claude.now(Does::Refuses(500));
    let none = text("none");
    let want = json!({ "translations": none, "partial": true });
    assert_eq!(ask(&app, &ip(9), &none).await, (200, want));
    assert_eq!(rows(&none[0]).await, 0);

    // With Azure refused, a model that stays silent holds the visitor for its limit on this route, 15 seconds, and no longer.
    // Azure itself has 30 s for an attempt and four attempts.
    claude.now(Does::StaysSilent);
    let silent = text("silent");
    let want = json!({ "translations": silent, "partial": true });
    let started = Instant::now();
    assert_eq!(ask(&app, &ip(10), &silent).await, (200, want));
    let took = started.elapsed();
    assert!(
        (Duration::from_secs(14)..Duration::from_secs(30)).contains(&took),
        "{took:?}"
    );

    // The day's budget used up: nobody is asked.
    reset_the_day().await;
    sqlx::query(
        "INSERT INTO kv_store(key, value, expires_at)
         VALUES ('translate:chars:'||to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD'), '1000000', now() + interval '1 day')",
    )
    .execute(&mut owner)
    .await
    .expect("fill");
    azure.now(Does::Translates);
    let asked = (azure.asked(), claude.asked());
    let over = text("over");
    let want = json!({ "translations": over, "partial": true });
    assert_eq!(ask(&app, &ip(11), &over).await, (200, want));
    assert_eq!((azure.asked(), claude.asked()), asked);
    reset_the_day().await;
}
