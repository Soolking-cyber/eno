//! Expected values from `oracle/route.ts`: the TypeScript route with the run and the page cache stood in. No database and no
//! shop: the run is stood in here too, and Next is a server on this machine.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_base::partner_stores::Adapter;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::secondhand_page::OFF_SITE;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::secondhand_showcase_run::{Action, Totals};

const FIXTURE: &str = include_str!("../../tests/fixtures/area-cron-secondhand-showcase-1.jsonl");
const RIGHT: &str = "Bearer cron-secret";

fn recorded(scripted: bool) -> impl Iterator<Item = Value> {
    FIXTURE
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(move |case| case["script"].is_object() == scripted)
}

/// A Cx whose database is not there.
fn cx(next: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

async fn ask(
    router: Router<Cx>,
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    authorization: Option<&str>,
) -> Response {
    let uri = match query {
        // hyper would take a character beyond ASCII only encoded, as the URL parser of TypeScript encodes it.
        Some(query) => format!("{PATH}?{}", ascii(query)),
        None => PATH.to_owned(),
    };
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    let request = request.body(Body::empty()).unwrap();
    any_service(router.with_state(cx.clone()))
        .call(request, ())
        .await
}

fn ascii(query: &str) -> String {
    query
        .bytes()
        .map(|b| match b {
            0x21..=0x7e => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn read(response: Response) -> (u16, String, String) {
    let status = response.status().as_u16();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("", |kind| kind.to_str().unwrap()).to_owned();
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap(), kind)
}

fn entry(action: Action, from: f64, to: f64, url: Option<&str>) -> JournalEntry {
    JournalEntry {
        action,
        store: "a.com".to_owned(),
        seller_id: "s1".to_owned(),
        listing_id: "l1".to_owned(),
        title: "Máy \"cũ\" \u{2028} </x> 😀 \u{1}".to_owned(),
        shelf: "electronics/phones-tablets".to_owned(),
        from_status: "active",
        to_status: "hidden",
        from_price: from,
        to_price: to,
        from_updated_at: "2026-10-01 00:00:00.000".to_owned(),
        stamp: "2026-10-19 00:00:00.000".to_owned(),
        reason: "zero-stock".to_owned(),
        url: url.map(str::to_owned),
    }
}

fn journal() -> Vec<JournalEntry> {
    vec![
        entry(
            Action::Retire,
            1_200_000.0,
            1_200_000.0,
            Some("https://a.com/p?x=1&y=2"),
        ),
        entry(Action::Reprice, 1e21, 0.1, None),
        entry(Action::Restore, 15_990_000.5, 5.0, Some("")),
        entry(Action::Trim, -0.0, 1e-7, None),
    ]
}

/// The three results of the oracle.
fn result(name: &str) -> RunResult {
    let mut result = RunResult {
        ok: true,
        apply: true,
        refused: None,
        write_errors: Vec::new(),
        totals: Totals {
            live: 5,
            shelves: 1,
            retire: 1,
            reprice: 1,
            cap_trim: 1,
            ..Totals::default()
        },
        not_reached: Vec::new(),
        unmatched_retire: Vec::new(),
        stamp: "2026-10-19 00:00:00.000".to_owned(),
        shelves: Vec::new(),
        shops: Vec::new(),
        caps: Vec::new(),
        journal: Vec::new(),
    };
    if name != "ok" {
        result.ok = false;
        result.journal = journal();
    }
    match name {
        "refused" => {
            result.apply = false;
            result.refused = Some("mass_retire: 6 of 10".to_owned());
            result.not_reached = vec!["b.com".to_owned()];
            result.unmatched_retire = vec!["x".to_owned()];
        }
        "errors" => result.write_errors = vec!["caps: connection lost".to_owned()],
        _ => {}
    }
    result
}

type Asked = Arc<Mutex<Vec<(bool, Option<Vec<String>>)>>>;

/// A run that says what it was asked, touches what it is told to, and ends as told.
fn stand_in(name: String, fails: bool, touched: Vec<Vec<String>>, asked: Asked) -> Router<Cx> {
    mounted(Arc::new(move |deps, opts| {
        let (name, touched) = (name.clone(), touched.clone());
        let rest = RunOptions::default();
        assert_eq!(opts.budget, BUDGET);
        assert_eq!(
            (
                opts.retire,
                opts.keep,
                opts.allow_mass,
                opts.skip_shelf_caps
            ),
            (rest.retire, rest.keep, false, false)
        );
        assert_eq!((opts.concurrency, opts.max_retire_share), (4, 0.5));
        asked.lock().unwrap().push((opts.apply, opts.stores));
        Box::pin(async move {
            for ids in &touched {
                deps.on_touched(ids).await.map_err(Error::Other)?;
            }
            if fails {
                return Err(Error::Other("connection lost".to_owned()));
            }
            Ok(result(&name))
        })
    }))
}

/// Next: keeps the bodies of the purge calls and answers each with `status`.
async fn next(status: &'static str) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = bodies.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut read = Vec::new();
                let mut piece = [0; 4096];
                loop {
                    let n = socket.read(&mut piece).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    read.extend_from_slice(&piece[..n]);
                    let text = String::from_utf8_lossy(&read).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head.to_ascii_lowercase();
                    let length = length.split_once("content-length: ").unwrap().1;
                    let length: usize = length.lines().next().unwrap().trim().parse().unwrap();
                    if body.len() < length {
                        continue;
                    }
                    kept.lock()
                        .unwrap()
                        .push(serde_json::from_str(body).unwrap());
                    let reply = format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: 12\r\nconnection: close\r\n\r\n{{\"purged\":1}}"
                    );
                    socket.write_all(reply.as_bytes()).await.unwrap();
                    return;
                }
            });
        }
    });
    (address, bodies)
}

/// The calls of `revalidatePublicPath` the bodies stand for.
fn pages(bodies: &[Value]) -> Vec<Value> {
    let mut pages = Vec::new();
    for body in bodies {
        let paths = body["paths"].as_array().unwrap();
        pages.extend(paths.iter().map(|path| json!([path])));
        let patterns = body["patterns"].as_array().unwrap();
        pages.extend(patterns.iter().map(|p| json!([p["path"], p["type"]])));
        assert_eq!(body["tags"], json!([]));
    }
    pages
}

#[tokio::test]
async fn who_asks_and_what_is_asked_as_typescript() {
    let mut cases = 0;
    for case in recorded(false) {
        let cx = cx("http://127.0.0.1:9", case["secret"].as_str());
        let asked = Asked::default();
        let router = stand_in("ok".to_owned(), false, Vec::new(), asked.clone());
        let query = case["query"].as_str();
        let response = ask(router, &cx, Method::GET, query, case["header"].as_str()).await;
        let (status, body, kind) = read(response).await;
        assert_eq!(
            json!([status, body]),
            json!([case["status"], case["body"]]),
            "{case}"
        );
        assert!(kind.starts_with("application/json"), "{kind}: {case}");
        let asked: Vec<Value> = asked
            .lock()
            .unwrap()
            .iter()
            .map(|(apply, stores)| json!([apply, stores]))
            .collect();
        let theirs: Vec<Value> = case["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| {
                assert_eq!(call[2], 600_000);
                json!([call[0], call[1]])
            })
            .collect();
        assert_eq!(asked, theirs, "{case}");
        cases += 1;
    }
    assert!(cases > 55, "{cases}");
}

#[tokio::test]
async fn the_answer_and_the_refreshed_pages_are_those_of_typescript() {
    let mut cases = 0;
    let mut lines = 0;
    for case in recorded(true) {
        let script = &case["script"];
        let (address, bodies) = next("200 OK").await;
        let cx = cx(&address, Some("cron-secret"));
        let touched = serde_json::from_value(script["touched"].clone()).unwrap();
        let name = script["result"].as_str().unwrap();
        let fails = script["fails"].as_bool().unwrap();
        let router = stand_in(name.to_owned(), fails, touched, Asked::default());
        let response = ask(router, &cx, Method::GET, None, Some(RIGHT)).await;
        let (status, body, _) = read(response).await;
        assert_eq!(status, case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        let bodies = bodies.lock().unwrap();
        assert_eq!(json!(pages(&bodies)), case["pages"], "{case}");
        let theirs = case["lines"].as_array().unwrap();
        if !theirs.is_empty() {
            let ours: Vec<String> = journal().iter().map(|e| journal_line(e).unwrap()).collect();
            assert_eq!(json!(ours), case["lines"]);
            lines += ours.len();
        }
        cases += 1;
    }
    assert_eq!((cases, lines), (12, 32));
}

/// A refusal of Next's is not retried; it fails the run, which TypeScript, refreshing its own pages, cannot do.
#[tokio::test]
async fn a_refresh_that_next_refuses_is_a_500_that_says_so() {
    let (address, bodies) = next("400 Bad Request").await;
    let cx = cx(&address, Some("cron-secret"));
    let asked = Asked::default();
    let router = mounted(Arc::new(move |deps, _| {
        asked.lock().unwrap().push((true, None));
        Box::pin(async move {
            // The run keeps the failure of a shelf's refresh itself.
            let shelf = deps.on_touched(&["l1".to_owned()]).await;
            assert!(shelf.is_err(), "{shelf:?}");
            Ok(result("ok"))
        })
    }));
    let response = ask(router, &cx, Method::GET, None, Some(RIGHT)).await;
    let (status, body, _) = read(response).await;
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((status, &body["ok"]), (500, &json!(false)), "{body}");
    let errors = body["writeErrors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{body}");
    let error = errors[0].as_str().unwrap();
    assert!(error.starts_with("revalidate: "), "{error}");
    assert_eq!(bodies.lock().unwrap().len(), 2);
}

/// The live run, as far as it goes with no database and no shop.
#[tokio::test]
async fn a_store_that_is_no_shop_is_refused_before_anything_is_read() {
    let cx = cx("http://127.0.0.1:9", Some("cron-secret"));
    let query = Some("store=no-such.example");
    let response = ask(routes(), &cx, Method::GET, query, Some(RIGHT)).await;
    let (status, body, _) = read(response).await;
    assert_eq!(status, 500, "{body}");
    let start = r#"{"ok":false,"apply":false,"refused":"unknown_store: no-such.example is not a live second-hand shop","writeErrors":[],"totals":{"live":0,"#;
    assert!(body.starts_with(start), "{body}");
}

/// The three reads of a live run, each with an address that is not the shop's: refused before a request leaves, and by the
/// check that knows which argument is the address and which the shop. The feed is asked twice, five seconds apart.
#[tokio::test]
async fn the_live_reads_stay_within_the_shop() {
    let live = Live {
        cx: cx("http://127.0.0.1:9", None),
        touched: AtomicBool::new(false),
    };
    let away = "https://other.example/wp-json/wc/store/v1/products?page={page}&category=1";
    let page = live.fetch_page(away, "shop.example").await;
    assert_eq!((page.url.as_str(), page.status), (away, 0));
    assert_eq!(page.error.as_deref(), Some(OFF_SITE));

    let feeds = PARTNER_STORES.iter();
    let mut shop = feeds
        .filter(|shop| shop.adapter == Adapter::Woocommerce)
        .find(|shop| shop.endpoint.contains("/products?"))
        .unwrap()
        .clone();
    shop.domain = "shop.example".to_owned();
    shop.endpoint = away.to_owned();
    shop.showcase = None;
    let facts = live.fetch_feed(&shop, &["7".to_owned()]).await.unwrap();
    assert!(!facts.complete && facts.by_id.is_empty() && facts.seen.is_empty());

    let row = Row {
        id: "l1".to_owned(),
        external_id: Some("7".to_owned()),
        affiliate_url: None,
        price: 1.0,
        title: "x".to_owned(),
        title_vi: None,
        upd: String::new(),
        category: None,
        subcategory: None,
        created: String::new(),
        condition: None,
    };
    let read = live.fetch_api(&shop, &row).await;
    assert_eq!(read.error.as_deref(), Some(OFF_SITE));
    assert!(read.json.is_none());
}

#[tokio::test]
async fn a_caller_who_hangs_up_does_not_stop_the_run() {
    let cx = cx("http://127.0.0.1:9", Some("cron-secret"));
    let ended = Arc::new(AtomicBool::new(false));
    let flag = ended.clone();
    let router = mounted(Arc::new(move |_, _| {
        let flag = flag.clone();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            flag.store(true, Ordering::SeqCst);
            Ok(result("ok"))
        })
    }));
    let call = ask(router, &cx, Method::GET, None, Some(RIGHT));
    let gone = tokio::time::timeout(Duration::from_millis(50), call).await;
    assert!(gone.is_err());
    assert!(!ended.load(Ordering::SeqCst));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(ended.load(Ordering::SeqCst));
}

#[tokio::test]
async fn only_a_get_with_the_secret_runs() {
    let cx = cx("http://127.0.0.1:9", Some("cron-secret"));
    let asked = Asked::default();
    let router = || stand_in("ok".to_owned(), false, Vec::new(), asked.clone());
    for method in [
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
    ] {
        let response = ask(router(), &cx, method, None, Some(RIGHT)).await;
        let (status, body, _) = read(response).await;
        assert_eq!((status, body.as_str()), (405, ""));
    }
    let options = ask(router(), &cx, Method::OPTIONS, None, None).await;
    assert_eq!(options.status(), 204);
    assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
    assert!(asked.lock().unwrap().is_empty());
}
