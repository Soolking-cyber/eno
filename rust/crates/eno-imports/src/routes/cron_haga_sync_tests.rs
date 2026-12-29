#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, header};
use eno_ai::import_photo_check as check;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{HangUp, storage::Storage};
use eno_photos::PhotoError;
use eno_trust::visa_image_normalization::Probe;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tower::ServiceExt;

use super::*;
use crate::host_product_image as hosting;

/// `readDryRun` of the TypeScript on the same addresses (oracle/dry.ts); `null` is its 400.
#[test]
fn a_dry_run_as_the_typescript_reads_it() {
    let cases: Vec<(String, Option<bool>)> =
        serde_json::from_str(include_str!("../../tests/fixtures/haga_cron-dry.json")).unwrap();
    assert!(cases.len() > 30);
    for (query, want) in cases {
        let got = read_dry_run(query.strip_prefix('?').unwrap_or(&query));
        assert_eq!(got.ok(), want, "{query}");
    }
}

#[test]
fn refusals_have_the_codes_of_the_typescript() {
    assert_eq!(
        refusal_code(IdentityCode::Unverified),
        "identity_unverified"
    );
    assert_eq!(
        refusal_code(IdentityCode::SignInRequired),
        "identity_sign_in_required"
    );
}

/// A server that gives these answers, one a connection, and keeps what it was asked.
async fn site(answers: Vec<String>) -> (String, Fetch, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        for answer in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            let mut piece = [0; 4096];
            loop {
                let size = stream.read(&mut piece).await.unwrap_or(0);
                got.extend_from_slice(&piece[..size]);
                let text = String::from_utf8_lossy(&got);
                let done = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let length = head
                        .to_ascii_lowercase()
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: ")?.parse::<usize>().ok());
                    body.len() >= length.unwrap_or(0)
                });
                if size == 0 || done {
                    break;
                }
            }
            kept.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&got).into_owned());
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
    (base, fetch, asked)
}

fn reply(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nlocation: /elsewhere\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn pages_are_asked_as_the_typescript_asks_them() {
    let huge = format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        PAGE_MAX + 1
    );
    let (base, fetch, asked) = site(vec![
        reply("200 OK", "\u{feff}trang"),
        reply("302 Found", "not read"),
        reply("404 Not Found", "not read"),
        huge,
    ])
    .await;
    let url = format!("{base}/a.html");
    let got = page(&fetch, &url, None).await.unwrap();
    assert_eq!((got.status, got.text.as_str()), (200, "\u{feff}trang"));
    assert_eq!(got.url, url);
    let got = page(&fetch, &url, Some("__EVENTARGUMENT=1".to_owned()))
        .await
        .unwrap();
    assert_eq!((got.status, got.text.as_str()), (302, ""));
    let got = page(&fetch, &url, None).await.unwrap();
    assert_eq!((got.status, got.text.as_str()), (404, ""));
    assert_eq!(
        page(&fetch, &url, None).await.unwrap_err(),
        "response over 4194304 bytes"
    );
    let asked = asked.lock().unwrap();
    assert!(asked[0].starts_with("GET /a.html HTTP/1.1\r\n"));
    let agent = format!("user-agent: {HAGA_UA}\r\n");
    assert!(
        asked[0]
            .to_ascii_lowercase()
            .contains(&agent.to_ascii_lowercase())
    );
    assert!(!asked[0].to_ascii_lowercase().contains("content-type"));
    assert!(asked[1].starts_with("POST /a.html HTTP/1.1\r\n"));
    assert!(asked[1].contains("content-type: application/x-www-form-urlencoded\r\n"));
    assert!(asked[1].ends_with("\r\n\r\n__EVENTARGUMENT=1"));
}

#[tokio::test]
async fn a_photo_is_asked_at_the_encoded_address() {
    let (base, fetch, asked) = site(vec![
        reply("200 OK", "bytes"),
        reply("302 Found", "not read"),
    ])
    .await;
    let url = format!("{base}/Images/a b%20[1].jpg");
    assert_eq!(photo(&fetch, &url).await.unwrap(), Some(b"bytes".to_vec()));
    assert_eq!(photo(&fetch, &url).await.unwrap(), None);
    let asked = asked.lock().unwrap();
    assert!(asked[0].starts_with("GET /Images/a%20b%2520%5B1%5D.jpg HTTP/1.1\r\n"));
}

#[test]
fn the_pages_of_a_change() {
    let mut pages = Purge::default();
    assert!(pages.is_empty());
    add_pages(
        &mut pages,
        &["a".to_owned(), "a".to_owned(), "b".to_owned()],
    );
    let mut want = Purge::default();
    for path in ["/listings/a", "/listings/b", "/", "/search"] {
        want.path(path);
    }
    assert_eq!(pages, want);
}

/// A photo process that can read no picture, and one that has no place.
#[derive(Clone)]
enum Blind {
    Picture,
    Place,
}

impl Blind {
    fn error(&self) -> PhotoError {
        match self {
            Self::Picture => PhotoError::refused("no picture"),
            Self::Place => PhotoError::Unavailable("no free place".to_owned()),
        }
    }
}

impl check::Pixels for Blind {
    async fn header(&self, _: &[u8]) -> Result<check::Header, PhotoError> {
        Err(self.error())
    }
    async fn entropy(&self, _: &[u8]) -> Result<f64, PhotoError> {
        Err(self.error())
    }
    async fn thumbnail(&self, _: &[u8]) -> Result<check::Raw, PhotoError> {
        Err(self.error())
    }
    async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
}

impl hosting::Pixels for Blind {
    async fn probe(&self, _: &[u8]) -> Result<Probe, PhotoError> {
        Err(self.error())
    }
    async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
    async fn grey(&self, _: &[u8], _: hosting::Region) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(self.error())
    }
}

/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

/// A service with the timer's secret; HAGA's site is not among the addresses it may ask.
fn service(database: &str, more: &[(&str, &str)], storage: bool) -> Cx {
    let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let config = [("CRON_SECRET", "word")].iter().chain(more);
    let config = config.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: storage.then(|| Storage::new(NOWHERE, None, "a-login-for-files").unwrap()),
        config: Arc::new(Config::new(config)),
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, secret: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(secret) = secret {
        request = request.header(header::AUTHORIZATION, secret);
    }
    let request = request.body(Body::empty()).unwrap();
    let router = routes(Blind::Picture).with_state(cx.clone());
    let answer = router.oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 100_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn who_may_start_a_run() {
    let cx = service("postgresql://postgres@127.0.0.1:9/none", &[], false);
    let word = Some("Bearer word");
    let forbidden = (401, r#"{"error":"forbidden"}"#.to_owned());
    let bad = (400, r#"{"error":"bad_request"}"#.to_owned());
    let failed = (500, r#"{"error":"internal_error"}"#.to_owned());
    // The secret comes first: without it nobody learns that the question was a bad one.
    for (query, secret) in [
        ("", None),
        ("?dryRun=1", Some("Bearer wrong")),
        ("?dry=maybe", Some("word")),
    ] {
        assert_eq!(ask(&cx, Method::GET, query, secret).await, forbidden);
    }
    for query in ["?dryRun=2", "?adry=1", "??dryRun=0", "??dry=1"] {
        assert_eq!(ask(&cx, Method::GET, query, word).await, bad, "{query}");
    }
    // A run that starts has no database here, and a real one no storage login.
    for query in ["", "?dryRun=0", "?dryRun=1", "?x=1"] {
        assert_eq!(ask(&cx, Method::GET, query, word).await, failed, "{query}");
    }
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), "", word).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
}

fn throwaway() -> String {
    let url = std::env::var("HAGA_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "throwaway database only"
    );
    url
}

const LOCK: &str = "haga-sync:v1:lock";

/// The route on a real database without HAGA's storefront: the lock is taken, the night refuses, the lock is free again.
/// With `--test-threads=1`: the database tests of `haga_sync_tests.rs` write the storefront.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_night_without_a_storefront_writes_nothing() {
    let url = throwaway();
    let word = Some("Bearer word");
    let there = [("NEXT_PUBLIC_SUPABASE_URL", "https://files.example")];
    let cx = service(&url, &there, true);
    for sql in [r#"DELETE FROM "Handle""#, "DELETE FROM kv_store"] {
        sqlx::query(sql).execute(cx.db.one_write()).await.unwrap();
    }
    let why = crate::haga_partner::haga_seller_refusal(None).unwrap();
    for (query, apply) in [("?dryRun=1", false), ("", true)] {
        let (status, body) = ask(&cx, Method::GET, query, word).await;
        let mut body: Value = serde_json::from_str(&body).unwrap();
        assert!(body["elapsedMs"].take().is_u64());
        let want = json!({ "ok": false, "apply": apply, "red": why, "wrote": 0, "requests": 0, "elapsedMs": null });
        assert_eq!((status, body), (502, want));
        assert_eq!(cx.db.kv().get::<Value>(LOCK).await.unwrap(), None);
    }

    // Without a storage login a real night fails before it takes the lock; a dry one needs none.
    let bare = service(&url, &there, false);
    assert_eq!(ask(&bare, Method::GET, "", word).await.0, 500);
    assert_eq!(ask(&bare, Method::GET, "?dry=1", word).await.0, 502);

    let held = cx.db.kv();
    held.set(LOCK, &json!("somebody"), None).await.unwrap();
    assert_eq!(
        ask(&cx, Method::GET, "", word).await,
        (
            200,
            r#"{"ok":true,"apply":true,"skipped":"another run holds the lock"}"#.to_owned()
        )
    );
    // The lock of somebody else stays.
    assert_eq!(held.get(LOCK).await.unwrap(), Some(json!("somebody")));
    assert_eq!(ask(&cx, Method::GET, "?dryRun=1", word).await.0, 502);
    held.delete(LOCK).await.unwrap();
}

/// Each thing the night is given, on a real database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn what_the_night_is_given_works() {
    let url = throwaway();
    let config = [
        ("NEXT_PUBLIC_SUPABASE_URL", "https://files.example"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("IDENTITY_GATE_ENFORCED", "1"),
    ];
    let night = |config: &[(&str, &str)], dry_run| {
        let desk = Arc::new(Desk {
            pixels: Blind::Picture,
            scope: OnceLock::new(),
        });
        Night::new(service(&url, config, true), desk, dry_run).unwrap()
    };
    let real = night(&config, false);
    let key = "haga-sync:test";
    real.kv_del(key).await.unwrap();
    assert_eq!(real.kv_get(key).await.unwrap(), None);
    assert!(real.kv_lock(key, "a", 60).await.unwrap());
    assert!(!real.kv_lock(key, "b", 60).await.unwrap());
    assert_eq!(real.kv_get(key).await.unwrap(), Some(json!("a")));
    let record = json!({ "gone": ["x"], "n": 1.5 });
    real.kv_set(key, &record).await.unwrap();
    assert_eq!(real.kv_get(key).await.unwrap(), Some(record));
    real.kv_del(key).await.unwrap();
    assert_eq!(real.kv_get(key).await.unwrap(), None);

    // An owner nobody knows is refused while the gate is on, and nobody is while it is off.
    let owner = "00000000-0000-4000-8000-000000000999";
    let refused = real.publish_decision(owner).await.unwrap();
    assert_eq!(refused.as_deref(), Some("identity_unverified"));
    assert!(real.publish_decision("no id").await.is_err());
    let open = night(&config[..2], true);
    assert_eq!(open.publish_decision(owner).await.unwrap(), None);

    assert_eq!(real.desk().await.unwrap(), Vec::<String>::new());
    assert!(night(&config[..1], true).desk().await.is_err());

    let ids = ["haga-q1".to_owned(), "haga-q2".to_owned()];
    real.queue_photos(&ids).await.unwrap();
    for id in &ids {
        let key = eno_trust::listing_photo_queue::pending_photo_key(id);
        assert_eq!(real.kv_get(&key).await.unwrap(), Some(json!(1)));
        real.kv_del(&key).await.unwrap();
    }

    assert_eq!(real.photo_verdict(b"x").await.unwrap(), "undecodable");
    assert_eq!(real.upload(b"x", "slug").await.unwrap(), None);
    assert!(open.host.is_none());
}

/// A photo that could not be looked at is one that did not come: nobody is told that HAGA's picture is bad, and the next night asks again.
#[tokio::test]
async fn a_photo_without_the_photo_process_did_not_come() {
    let there = [("NEXT_PUBLIC_SUPABASE_URL", "https://files.example")];
    for (pixels, said) in [
        (Blind::Place, "fetchFailed"),
        (Blind::Picture, "undecodable"),
    ] {
        let desk = Arc::new(Desk {
            pixels,
            scope: OnceLock::new(),
        });
        let cx = service("postgresql://postgres@127.0.0.1:9/none", &there, true);
        let night = Night::new(cx, desk, false).unwrap();
        assert_eq!(night.photo_verdict(b"x").await.unwrap(), said);
        assert_eq!(night.upload(b"x", "slug").await.unwrap(), None);
    }
}
