//! Expected values from TypeScript: `oracle/rec.ts` of the unit runs `route.ts` over a scripted limiter and the real agent.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use axum::body::to_bytes;
use axum::http::{HeaderValue, Request};
use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::cx::Config;
use eno_core::edition_scope::EditionScope;
use eno_db::{BoxFuture, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::as_next_sends;
use eno_listings::feed_query::Feeds;
use tower::ServiceExt;

use super::*;

const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/a2a_route-1.jsonl"),
    include_str!("../../tests/fixtures/a2a_route-2.jsonl"),
];
const IP: &str = "192.0.2.1";
const NOWHERE: &str = "postgres://nobody@127.0.0.1:9/none";

/// The search never reads an ad here.
struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        unreachable!("no ads are asked")
    }
}

/// A database that is opened only when something asks it.
fn parts(url: &str) -> (Cx, SearchDeps) {
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            "https://eno.vn/".to_owned(),
        )])),
    };
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db, &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let search = SearchDeps::new(&cx, scope, feeds);
    (cx, search)
}

#[derive(Default)]
struct Script {
    allow: VecDeque<bool>,
    calls: Vec<Value>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Script>>);

impl Limiter for Fake {
    async fn limit(&self, name: &str, key: &str, limit: i32) -> (bool, i32) {
        let mut script = self.0.lock().unwrap();
        script
            .calls
            .push(serde_json::json!([name, key, limit, "1 m"]));
        (script.allow.pop_front().unwrap_or(true), 37)
    }
}

struct Got {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

async fn send(router: &Router, request: Request<Body>) -> Got {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter(|(name, _)| *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.as_str().to_owned(), value.to_str().unwrap().to_owned()))
        .collect();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    Got {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// The ids this agent makes are random: each is written `UUID`, as in the recording.
fn without_uuids(body: &str) -> String {
    let re =
        regress::Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}")
            .unwrap();
    let mut out = String::new();
    let mut last = 0;
    for found in re.find_iter(body) {
        out.push_str(&body[last..found.start()]);
        out.push_str("UUID");
        last = found.end();
    }
    out.push_str(&body[last..]);
    out
}

fn body_of(case: &Value) -> Body {
    if case["m"] != "POST" || case["none"] == true {
        return Body::empty();
    }
    if let Some(encoded) = case["b64"].as_str() {
        return Body::from(base64(encoded));
    }
    let text = |key: &str| case[key].as_str().unwrap_or_default();
    let pad = usize::try_from(case["pad"].as_u64().unwrap_or(0)).unwrap();
    Body::from(format!(
        "{}{}{}",
        text("pre"),
        "a".repeat(pad),
        text("post")
    ))
}

fn base64(text: &str) -> Vec<u8> {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bits, mut held, mut out) = (0_u32, 0, Vec::new());
    for c in text.bytes().filter(|c| *c != b'=') {
        let six = SET.iter().position(|s| *s == c).unwrap();
        bits = (bits << 6) | u32::try_from(six).unwrap();
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push(u8::try_from((bits >> held) & 0xff).unwrap());
        }
    }
    out
}

fn request_of(case: &Value) -> Request<Body> {
    let query = case["q"]
        .as_str()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let mut request = Request::builder()
        .method(case["m"].as_str().unwrap())
        .uri(format!("{A2A_PATH}{query}"));
    for pair in case["h"].as_array().into_iter().flatten() {
        // One byte for each character, as Node reads a header.
        let value: Vec<u8> = pair[1]
            .as_str()
            .unwrap()
            .chars()
            .map(|c| u8::try_from(c).unwrap())
            .collect();
        let value = HeaderValue::from_bytes(&value).unwrap();
        request = request.header(pair[0].as_str().unwrap(), value);
    }
    request.body(body_of(case)).unwrap()
}

fn app(cx: Cx, search: SearchDeps, fake: &Fake) -> Router {
    let fake = fake.clone();
    routes_with(move |_: &Cx| fake.clone(), search)
        .with_state(cx)
        .layer(Extension(ClientIp(IP.into())))
}

#[tokio::test]
async fn answers_as_typescript() {
    let (cx, search) = parts(NOWHERE);
    let fake = Fake::default();
    let router = app(cx, search, &fake);
    let mut long: Vec<String> = Vec::new();
    let mut compared = 0;
    for line in CASES.iter().flat_map(|text| text.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        {
            let mut script = fake.0.lock().unwrap();
            script.calls.clear();
            script.allow = case["allow"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|allowed| allowed.as_bool().unwrap())
                .collect();
        }
        let want = match case["same"].as_u64() {
            Some(at) => long[usize::try_from(at).unwrap()].clone(),
            None => {
                let body = case["body"].as_str().unwrap().to_owned();
                // As the recorder counts: in UTF-16 units.
                if body.encode_utf16().count() >= 600 {
                    long.push(body.clone());
                }
                body
            }
        };
        let got = send(&router, request_of(&case)).await;
        assert_eq!(u64::from(got.status), case["status"], "{line}");
        assert_eq!(
            serde_json::to_value(&got.headers).unwrap(),
            case["headers"],
            "{line}"
        );
        // The one known difference: `js_compat` reads a lone surrogate as U+FFFD, JavaScript keeps it.
        let want = want.replace(r"\ud83d", "\u{FFFD}");
        assert_eq!(without_uuids(&got.body), want, "{line}");
        let calls = Value::Array(fake.0.lock().unwrap().calls.clone());
        assert_eq!(calls, case["calls"], "{line}");
        compared += 1;
    }
    assert_eq!(compared, 146);
}

/// What the recording cannot hold: the methods the framework answers, and the layer around the route.
#[tokio::test]
async fn other_methods_and_vary() {
    let (cx, search) = parts(NOWHERE);
    let fake = Fake::default();
    let router = app(cx, search, &fake);
    let bare = |method: &str| {
        let request = Request::builder().method(method).uri(A2A_PATH);
        request.body(Body::empty()).unwrap()
    };
    let head = send(&router, bare("HEAD")).await;
    assert_eq!((head.status, head.body.as_str()), (405, ""));
    for method in ["PUT", "PATCH", "DELETE"] {
        let got = send(&router, bare(method)).await;
        assert_eq!((got.status, got.body.as_str()), (405, ""), "{method}");
    }
    let wrapped = as_next_sends(router.clone());
    let got = send(&wrapped, bare("GET")).await;
    let names: Vec<&str> = got.headers["vary"].split(", ").collect();
    assert!(
        names.contains(&"Accept") && names.contains(&"rsc"),
        "{names:?}"
    );
    assert!(fake.0.lock().unwrap().calls.is_empty());
}

/// The real limiter: the three buckets, their keys and limits, on rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_on_a_database() {
    use sqlx::Connection;

    let url = std::env::var("A2A_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let (cx, search) = parts(&url);
    let router = routes(search)
        .with_state(cx)
        .layer(Extension(ClientIp(IP.into())));
    let mut admin = sqlx::PgConnection::connect(&url).await.unwrap();
    sqlx::query("TRUNCATE rl_window")
        .execute(&mut admin)
        .await
        .unwrap();
    let post = |body: &str| {
        let request = Request::builder().method("POST").uri(A2A_PATH);
        request.body(Body::from(body.to_owned())).unwrap()
    };
    let cats = r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"parts":[{"text":"categories"}]}}}"#;
    let got = send(&router, post(cats)).await;
    assert_eq!(got.status, 200);
    assert!(got.body.contains(r#""skill":"categories""#), "{}", got.body);

    let counted = "SELECT name, key, count FROM rl_window ORDER BY name";
    let rows: Vec<(String, String, i32)> =
        sqlx::query_as(counted).fetch_all(&mut admin).await.unwrap();
    let row = |name: &str, key: &str, count| (name.to_owned(), key.to_owned(), count);
    assert_eq!(
        rows,
        [
            row("a2a-call-all", "all", 1),
            row("a2a-call-ip", IP, 1),
            row("a2a-ip", IP, 1),
        ]
    );

    // The address's own bucket is full: the shared one is not spent.
    sqlx::query("UPDATE rl_window SET count = 120 WHERE name = 'a2a-call-ip'")
        .execute(&mut admin)
        .await
        .unwrap();
    let got = send(&router, post(cats)).await;
    assert_eq!(got.status, 200);
    assert!(
        got.body.contains("Too many searches right now."),
        "{}",
        got.body
    );
    let rows: Vec<(String, String, i32)> =
        sqlx::query_as(counted).fetch_all(&mut admin).await.unwrap();
    assert_eq!(rows[0], row("a2a-call-all", "all", 1));

    sqlx::query("UPDATE rl_window SET count = 300 WHERE name = 'a2a-ip'")
        .execute(&mut admin)
        .await
        .unwrap();
    let got = send(&router, post(cats)).await;
    assert_eq!(got.status, 429);
    let wait: u32 = got.headers["retry-after"].parse().unwrap();
    assert!((1..=60).contains(&wait));
}
