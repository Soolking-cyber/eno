//! Expected values from TypeScript: `oracle/x.ts` (route.ts over a stand-in search and limiter, and the functions of nlweb.ts) and `oracle/db.ts`
//! (route.ts over the real search and limiter on rows of a throwaway database).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    RequestExt,
    body::{Body, to_bytes},
    http::Request,
};
use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::cx::Config;
use eno_core::edition_scope::EditionScope;
use eno_db::{BoxFuture, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use sqlx::{Connection, PgConnection};
use tokio::{sync::Semaphore, time::timeout};
use tower::ServiceExt;

use super::*;
use crate::mcp_search_tools::SearchToolError;
use crate::nlweb::to_item;

/// What the stand-in does with one request, and what it was asked.
#[derive(Default)]
struct Script {
    allow: Vec<bool>,
    outcome: Value,
    limits: Vec<Value>,
    asked: Value,
}

/// Two for a visitor, three for all. The wait ends well before a search does.
fn turns() -> Turns {
    Turns::new(2, Duration::from_secs(1)).of_all(3)
}

/// "No turn", which the server hands on.
fn away() -> Response {
    StatusCode::IM_A_TEAPOT.into_response()
}

#[derive(Clone)]
struct StandIn(Arc<Mutex<Script>>);

fn text(row: &Value, name: &str) -> Option<String> {
    row[name].as_str().map(str::to_owned)
}

/// A row as the search tool gives it.
fn search_row_of(row: &Value) -> SearchRow {
    let all = |name| text(row, name).unwrap();
    SearchRow {
        id: all("id"),
        title: all("title"),
        price: row["price"].as_f64().unwrap(),
        price_unit: all("price_unit"),
        negotiable: false,
        listing_type: all("listing_type"),
        condition: text(row, "condition"),
        location: text(row, "location"),
        district: text(row, "district"),
        city: text(row, "city"),
        category: all("category"),
        subcategory: None,
        image: text(row, "image"),
        posted_at: all("posted_at"),
        sponsored: row["sponsored"].as_bool(),
        url: all("url"),
    }
}

impl Backend for StandIn {
    async fn allow(&self, name: &str, key: &str, limit: i32) -> bool {
        let mut script = self.0.lock().unwrap();
        script.limits.push(json!([name, key, limit]));
        let at = script.limits.len() - 1;
        script.allow.get(at).copied().unwrap_or(true)
    }

    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        let mut script = self.0.lock().unwrap();
        script.asked = Value::Object(args.clone());
        let outcome = &script.outcome;
        if let Some(message) = outcome["tool"].as_str() {
            return Err(SearchError::Tool(SearchToolError {
                code: "not_available",
                message: message.to_owned(),
            }));
        }
        if outcome["crash"] == true {
            return Err(SearchError::Internal(eno_core::cx::Error::Other(
                "boom".to_owned(),
            )));
        }
        Ok(SearchOut {
            total: outcome["total"].as_i64().unwrap(),
            listings: outcome["listings"]
                .as_array()
                .unwrap()
                .iter()
                .map(search_row_of)
                .collect(),
            next_offset: None,
            capped: false,
        })
    }
}

/// The request of one recorded line.
fn request(case: &Value) -> Request<Body> {
    let mut request = Request::builder()
        .method(case["method"].as_str().unwrap())
        .uri(format!("/ask{}", case["query"].as_str().unwrap()));
    for (name, value) in case["headers"].as_object().unwrap() {
        request = request.header(name, value.as_str().unwrap());
    }
    let body = match case["body"].as_str() {
        None => Body::empty(),
        // A body that breaks off: over axum's own limit of 2 MB, whose first piece is an error.
        Some("BREAK") => {
            return request
                .body(Body::from(vec![b' '; 3 << 20]))
                .unwrap()
                .with_limited_body();
        }
        Some(text) => Body::from(text.to_owned()),
    };
    request.body(body).unwrap()
}

/// Status, headers, body and, for a JSON or event answer, the same bytes as TypeScript's.
async fn seen(response: Response) -> Value {
    let status = response.status().as_u16();
    let headers: BTreeMap<String, String> = response
        .headers()
        .iter()
        // The list of methods is the guard's own.
        .filter(|(name, _)| *name != header::ALLOW && *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    json!({ "status": status, "headers": headers, "body": String::from_utf8(body.to_vec()).unwrap() })
}

async fn replay(lines: impl Iterator<Item = &str>) -> usize {
    let script = Arc::new(Mutex::new(Script::default()));
    let stand_in = StandIn(script.clone());
    let app: Router =
        group(move |()| stand_in.clone(), turns(), away).layer(Extension(ClientIp("anon".into())));
    let (mut count, mut wrong) = (0, Vec::new());
    for line in lines {
        let case = js_compat::json::parse(line).unwrap();
        *script.lock().unwrap() = Script {
            allow: serde_json::from_value(case["allow"].clone()).unwrap(),
            outcome: case["outcome"].clone(),
            limits: Vec::new(),
            asked: Value::Null,
        };
        let mut got = seen(app.clone().oneshot(request(&case)).await.unwrap()).await;
        {
            let script = script.lock().unwrap();
            got["limits"] = Value::Array(script.limits.clone());
            // Numbers as JavaScript prints them: 6000000.0 is 6000000.
            got["asked"] = serde_json::from_str(&written(&script.asked)).unwrap();
        }
        count += 1;
        let mut want = case["want"].clone();
        // TypeScript's `Response` of a text has a content type of its own only where the route names none.
        if want["status"] == 204 {
            want["headers"]
                .as_object_mut()
                .unwrap()
                .remove("content-type");
        }
        if got != want {
            wrong.push(format!(
                "{} {} {} {}\n got {got}\n want {want}",
                case["method"], case["query"], case["headers"], case["body"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
    count
}

const ROUTE: [&str; 8] = [
    include_str!("../../tests/fixtures/nlweb-route-1.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-2.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-3.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-4.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-5.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-6.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-7.jsonl"),
    include_str!("../../tests/fixtures/nlweb-route-8.jsonl"),
];

const FNS: [&str; 2] = [
    include_str!("../../tests/fixtures/nlweb-fns-1.jsonl"),
    include_str!("../../tests/fixtures/nlweb-fns-2.jsonl"),
];

/// The full recording, when `NLWEB_FULL` names it unpacked.
fn full() -> Option<String> {
    let path = std::env::var("NLWEB_FULL").ok()?;
    Some(std::fs::read_to_string(path).unwrap())
}

#[tokio::test]
async fn the_route_answers_as_typescript() {
    let count = replay(ROUTE.iter().flat_map(|part| part.lines())).await;
    assert!(count > 150, "{count}");
    if let Some(all) = full() {
        let count = replay(all.lines().filter(|line| line.starts_with('{'))).await;
        assert_eq!(count, 363);
    }
}

fn check_functions<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    let mut count = 0;
    for line in lines {
        let case = js_compat::json::parse(line).unwrap();
        count += 1;
        match case[0].as_str().unwrap() {
            "item" => {
                let row: ListingRow = serde_json::from_value(case[1].clone()).unwrap();
                assert_eq!(written(&to_item(&row)), case[2].as_str().unwrap(), "{line}");
            }
            "results" => {
                let rows: Vec<ListingRow> = serde_json::from_value(case[2].clone()).unwrap();
                let ask = AskRequest {
                    text: "t".to_owned(),
                    lang: if case[3] == "vi" { Lang::Vi } else { Lang::En },
                    streaming: false,
                    summarize: case[4] == true,
                };
                let got = to_results(case[1].as_f64().unwrap(), &rows, &ask, "eno.vn");
                assert_eq!(
                    written(&Value::Array(got)),
                    case[5].as_str().unwrap(),
                    "{line}"
                );
            }
            "stream" => {
                let got = wants_stream(None, case[1].as_str());
                assert_eq!(got, case[2] == true, "{line}");
            }
            "parse" => {
                let got = match parse_ask(&case[1], case[2].as_str(), case[3].as_str()) {
                    Ok(ask) => json!({
                        "text": ask.text,
                        "lang": if ask.lang == Lang::Vi { "vi" } else { "en" },
                        "streaming": ask.streaming,
                        "summarize": ask.summarize,
                    }),
                    Err(f) => json!({ "code": f.code, "message": f.message }),
                };
                assert_eq!(got, case[4], "{line}");
            }
            other => panic!("{other}"),
        }
    }
    count
}

#[test]
fn the_functions_answer_as_typescript() {
    assert!(check_functions(FNS.iter().flat_map(|part| part.lines())) > 300);
    if let Some(all) = full() {
        assert_eq!(
            check_functions(all.lines().filter(|l| l.starts_with('['))),
            2020
        );
    }
}

/// Where JavaScript reads what `serde_json` does not, and where no handler of TypeScript can be asked.
#[tokio::test]
async fn what_is_its_own() {
    let stand_in = StandIn(Arc::default());
    let app: Router =
        group(move |()| stand_in.clone(), turns(), away).layer(Extension(ClientIp("anon".into())));
    let ask = async |method: &str, body: &str| {
        let request = Request::builder()
            .method(method)
            .uri("/ask")
            .body(Body::from(body.to_owned()))
            .unwrap();
        app.clone().oneshot(request).await.unwrap()
    };
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    for body in ["{\"query\":{\"text\":\"a\"},\"n\":1e400}", deep.as_str()] {
        let response = ask("POST", body).await;
        assert_eq!(response.status(), 400);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("The body must be JSON"));
    }
    for method in ["PUT", "DELETE", "PATCH"] {
        assert_eq!(ask(method, "").await.status(), 405);
    }
}

/// The route with the real limiter and search, over the rows TypeScript answered from (`oracle/db.ts`).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_as_typescript_on_rows() {
    let url = std::env::var("NLWEB_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let lines: Vec<Value> = include_str!("../../tests/fixtures/nlweb-db.jsonl")
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect();

    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query(r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    for sql in lines[0][1].as_array().unwrap() {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            "https://eno.vn".to_owned(),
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
    // A key of its own: TypeScript's counts of this minute are in the same table.
    let app = routes(SearchDeps::new(&cx, scope, feeds), away)
        .with_state(cx)
        .layer(Extension(ClientIp("rust-test".into())));

    for case in &lines[1..] {
        let method = case[0].as_str().unwrap();
        let (uri, body) = if method == "GET" {
            (format!("/ask{}", case[1].as_str().unwrap()), Body::empty())
        } else {
            ("/ask".to_owned(), Body::from(written(&case[1])))
        };
        let mut request = Request::builder().method(method).uri(uri);
        for (name, value) in case[2].as_object().unwrap() {
            request = request.header(name, value.as_str().unwrap());
        }
        let response = app.clone().oneshot(request.body(body).unwrap()).await;
        let got = seen(response.unwrap()).await;
        assert_eq!(got["status"], case[3], "{}", case[1]);
        assert_eq!(got["body"], case[4], "{}", case[1]);
    }
    assert_eq!(lines.len(), 12);
}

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

/// Its searches end when they are let go. Counts what reached it.
#[derive(Clone)]
struct Slow {
    go: Arc<Semaphore>,
    limits: Arc<Mutex<usize>>,
    begun: Arc<Mutex<usize>>,
}

impl Backend for Slow {
    async fn allow(&self, _: &str, _: &str, _: i32) -> bool {
        *self.limits.lock().unwrap() += 1;
        true
    }

    async fn search(&self, _: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        *self.begun.lock().unwrap() += 1;
        self.go.acquire().await.unwrap().forget();
        Err(SearchError::Tool(SearchToolError {
            code: "not_available",
            message: "done".to_owned(),
        }))
    }
}

/// A visitor who leaves gets no second turn for it, and a question without a turn has cost nothing.
#[tokio::test(start_paused = true)]
async fn a_search_keeps_its_turn_when_its_visitor_has_left() {
    let slow = Slow {
        go: Arc::new(Semaphore::new(0)),
        limits: Arc::default(),
        begun: Arc::default(),
    };
    let backend = slow.clone();
    let app: Router = group(move |()| backend.clone(), turns(), away);
    let ask = |ip: &'static str, n: usize| {
        let request = Request::builder().uri(format!("/ask?q=lamp{n}"));
        let app = app.clone().layer(Extension(ClientIp(ip.into())));
        async move {
            let answer = app.oneshot(request.body(Body::empty()).unwrap()).await;
            answer.unwrap().status()
        }
    };
    let begun = || *slow.begun.lock().unwrap();
    let leave = Duration::from_millis(100);
    // Of an IPv6 visitor the whole /64 is one.
    for (n, ip) in ["2001:db8::1", "2001:db8::2", "2001:db8::3", "2001:db8::4"]
        .into_iter()
        .enumerate()
    {
        assert!(timeout(leave, ask(ip, n)).await.is_err());
    }
    assert_eq!(begun(), 2);
    assert_eq!(ask("2001:db8::5", 5).await, 418);
    // One place of all is left for somebody else, and then none.
    assert!(timeout(leave, ask("203.0.113.1", 6)).await.is_err());
    assert_eq!(begun(), 3);
    let counted = *slow.limits.lock().unwrap();
    assert_eq!(ask("203.0.113.2", 7).await, 418);
    assert_eq!((begun(), *slow.limits.lock().unwrap()), (3, counted));
    slow.go.add_permits(4);
    assert_eq!(ask("203.0.113.2", 8).await, 200);
}
