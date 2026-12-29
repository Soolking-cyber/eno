//! Expected values from TypeScript: `oracle/record.ts` runs `odpGet`, `listOfferings`, `getOffering` and `readQuery` over stand-in tools
//! and limiter.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderValue, Request, StatusCode, header},
    response::Response,
};
use eno_ads::serve::AdPick;
use eno_base::{edition::EditionConfig, listing_where::ListingWhere};
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::{
    cx::{Config, Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{BoxFuture, Db, DbConfig, DbTime, RateLimit, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::{ClientIp, as_next_sends};
use eno_listings::feed_query::Feeds;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use tower::ServiceExt;

use super::*;
use crate::mcp_search_tools::{ListingDetail, SearchToolError};
use crate::odp_http::{Limits, log_context, odp_get, odp_options};

const CASES: [&str; 4] = [
    include_str!("../tests/fixtures/odp-1.jsonl"),
    include_str!("../tests/fixtures/odp-2.jsonl"),
    include_str!("../tests/fixtures/odp-3.jsonl"),
    include_str!("../tests/fixtures/odp-4.jsonl"),
];
const ORIGIN: &str = "https://eno.vn";

/// Stand-in tools: the replies in their order, and what was asked.
#[derive(Clone, Default)]
struct Stub {
    pages: Arc<Mutex<Vec<Value>>>,
    detail: Value,
    calls: Arc<Mutex<Vec<Value>>>,
}

fn refusal(reply: &Value) -> Option<SearchError> {
    match reply.as_str()? {
        "tool" => Some(SearchError::Tool(SearchToolError {
            code: "not_found",
            message: "x".to_owned(),
        })),
        _ => Some(SearchError::Internal(Error::Other("secret".to_owned()))),
    }
}

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn listing_row(row: &Value) -> ListingRow {
    ListingRow {
        id: text(row, "id").unwrap(),
        title: text(row, "title").unwrap(),
        price: row["price"].as_f64().unwrap(),
        price_unit: "VND".to_owned(),
        negotiable: false,
        listing_type: "sell".to_owned(),
        condition: text(row, "condition"),
        location: text(row, "location"),
        district: text(row, "district"),
        city: text(row, "city"),
        category: "x".to_owned(),
        subcategory: None,
        image: text(row, "image"),
        posted_at: String::new(),
        sponsored: row.get("sponsored").and_then(Value::as_bool),
        url: text(row, "url").unwrap(),
    }
}

impl Source for Stub {
    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        self.calls.lock().unwrap().push(Value::Object(args.clone()));
        let mut pages = self.pages.lock().unwrap();
        let reply = match pages.is_empty() {
            true => json!({ "listings": [], "next_offset": null }),
            false => pages.remove(0),
        };
        if let Some(error) = refusal(&reply) {
            return Err(error);
        }
        let rows = reply["listings"].as_array().unwrap();
        Ok(SearchOut {
            total: 0,
            listings: rows.iter().map(listing_row).collect(),
            next_offset: reply["next_offset"].as_i64(),
            capped: false,
        })
    }

    async fn detail(&self, args: &Map<String, Value>) -> Result<DetailOut, SearchError> {
        self.calls.lock().unwrap().push(Value::Object(args.clone()));
        if let Some(error) = refusal(&self.detail) {
            return Err(error);
        }
        let row = &self.detail;
        let base = listing_row(row);
        let images = row["images"].as_array().unwrap();
        Ok(DetailOut {
            listing: ListingDetail {
                id: base.id,
                title: base.title,
                description: text(row, "description").unwrap(),
                price: base.price,
                price_unit: base.price_unit,
                negotiable: false,
                listing_type: text(row, "listing_type").unwrap(),
                condition: base.condition,
                brand: None,
                model: None,
                location: base.location,
                district: base.district,
                city: base.city,
                category: base.category,
                subcategory: None,
                images: images
                    .iter()
                    .map(|src| src.as_str().unwrap().to_owned())
                    .collect(),
                posted_at: String::new(),
                status: text(row, "status").unwrap(),
                sponsored: base.sponsored,
                url: base.url,
            },
        })
    }
}

fn outcome<T: Serialize>(result: Result<T, OdpFail>) -> Value {
    match result {
        Ok(out) => json!({ "ok": js_compat::json::stringify(&out).unwrap() }),
        Err(OdpFail::Problem {
            status,
            code,
            title,
            invalid,
        }) => json!({ "err": [status.as_u16(), code, title, invalid.map(|one| [one])] }),
        Err(OdpFail::Internal(_)) => json!({ "boom": true }),
    }
}

struct Stand {
    one: bool,
    one_reset: i32,
    all: bool,
    all_reset: i32,
    seen: Mutex<Vec<Value>>,
}

impl Limits for Stand {
    async fn count(&self, name: &str, key: &str, limit: i32) -> RateLimit {
        self.seen
            .lock()
            .unwrap()
            .push(json!([name, key, limit, "1 m"]));
        let (success, reset_sec) = match name {
            "odp-ip" => (self.one, self.one_reset),
            _ => (self.all, self.all_reset),
        };
        RateLimit {
            success,
            limit,
            remaining: 0,
            reset_sec,
            window_sec: 60,
        }
    }
}

async fn seen_as(response: Response) -> (u16, Vec<(String, String)>, String) {
    let status = response.status().as_u16();
    let mut headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect();
    headers.sort();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn the_same_as_typescript() {
    let (mut lists, mut details, mut doors, mut reads) = (0, 0, 0, 0);
    for line in CASES.iter().flat_map(|text| text.lines()) {
        let case = js_compat::json::parse(line).unwrap();
        match case[0].as_str().unwrap() {
            "list" => {
                lists += 1;
                let stub = Stub {
                    pages: Arc::new(Mutex::new(case[2].as_array().unwrap().clone())),
                    ..Stub::default()
                };
                let got = outcome(list_offerings(&stub, ORIGIN, case[1].as_str()).await);
                assert_eq!(got, case[4], "{line}");
                let calls = Value::Array(stub.calls.lock().unwrap().clone());
                assert_eq!(calls.to_string(), case[3].to_string(), "{line}");
            }
            "detail" => {
                details += 1;
                let stub = Stub {
                    detail: case[2].clone(),
                    ..Stub::default()
                };
                let id = case[1].as_str().unwrap();
                let got = outcome(get_offering(&stub, ORIGIN, id).await);
                assert_eq!(got, case[4], "{line}");
                let calls = Value::Array(stub.calls.lock().unwrap().clone());
                assert_eq!(calls, case[3], "{line}");
            }
            "read" => {
                reads += 1;
                let got = read_query(case[1].as_str()).map(|query| {
                    json!({ "limit": query.limit, "full": query.full, "cursor": query.cursor })
                });
                assert_eq!(outcome(got), case[2], "{line}");
            }
            "door" => {
                doors += 1;
                door(&case[1]).await;
            }
            other => panic!("{other}"),
        }
    }
    assert!(lists > 100 && details > 60 && doors > 30 && reads == 5);
}

async fn door(case: &Value) {
    if case[0] == "options" {
        let (status, headers, body) = seen_as(odp_options()).await;
        assert_eq!(json!(status), case[1]);
        assert_eq!(json!(headers), case[2]);
        assert_eq!(body, "");
        return;
    }
    let limits = &case[1];
    let stand = Stand {
        one: limits["one"].as_bool().unwrap(),
        one_reset: i32::try_from(limits["oneReset"].as_i64().unwrap()).unwrap(),
        all: limits["all"].as_bool().unwrap(),
        all_reset: i32::try_from(limits["allReset"].as_i64().unwrap()).unwrap(),
        seen: Mutex::default(),
    };
    let mut headers = HeaderMap::new();
    if let Some(accept) = case[0].as_str() {
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_bytes(accept.as_bytes()).unwrap(),
        );
    }
    let what = case[2].as_str().unwrap();
    let ran = Mutex::new(false);
    let run = async {
        *ran.lock().unwrap() = true;
        match what {
            "null" => Ok(None),
            "boom" => Err(OdpFail::Internal(Error::Other("secret".to_owned()))),
            "odp" => Err(OdpFail::Problem {
                status: StatusCode::BAD_REQUEST,
                code: "INVALID_REQUEST",
                title: "T".to_owned(),
                invalid: Some(InvalidParam {
                    r#in: "query",
                    name: "n",
                    reason: "r",
                }),
            }),
            _ => Ok(Some(json!({ "odp_version": "1.0", "items": [] }))),
        }
    };
    let age = u32::try_from(case[3].as_u64().unwrap()).unwrap();
    let response = odp_get(&stand, "192.0.2.7", &headers, age, run).await;
    let (status, sent, body) = seen_as(response).await;
    assert_eq!(json!(*ran.lock().unwrap()), case[4], "{case}");
    assert_eq!(json!(*stand.seen.lock().unwrap()), case[5], "{case}");
    assert_eq!(json!(status), case[6], "{case}");
    assert_eq!(json!(sent), case[7], "{case}");
    assert_eq!(json!(body), case[8], "{case}");
    let logged = if what == "boom" {
        vec![log_context()]
    } else {
        Vec::new()
    };
    assert_eq!(json!(logged), case[9], "{case}");
}

#[test]
fn the_service_document_and_the_ad() {
    let document = js_compat::json::stringify(&service_document(ORIGIN)).unwrap();
    assert_eq!(
        document,
        include_str!("../tests/fixtures/odp-service.json").trim_end()
    );
    let ad = ad_offering(ORIGIN, true);
    let description = ad.description.unwrap();
    assert!(description.contains("99,000 đ for 7 days, 349,000 đ for 30 days"));
    assert!(!description.contains('{'));
    let other = service_document("http://x.test");
    assert_eq!(other["mcp"][0]["url"], "http://x.test/api/mcp");
}

/// A database nobody answers on: the limiter lets the request pass.
fn cx() -> Cx {
    cx_on("postgres://nobody@127.0.0.1:9/none")
}

fn cx_on(url: &str) -> Cx {
    let db = DbConfig::new(url).unwrap();
    Cx {
        db: Db::open(&db.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            "https://eno.vn/".to_owned(),
        )])),
    }
}

fn app() -> Router {
    let stub = Stub {
        detail: json!("tool"),
        ..Stub::default()
    };
    let routes = crate::routes::odp_service::routes()
        .merge(crate::routes::odp_offerings::routes_over(stub.clone()))
        .merge(crate::routes::odp_offerings_id::routes_over(stub));
    as_next_sends(routes)
        .with_state(cx())
        .layer(Extension(ClientIp("192.0.2.7".into())))
}

async fn ask(method: &str, path: &str) -> (u16, HeaderMap, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn the_three_routes() {
    let (status, headers, body) = ask("GET", "/api/odp/service?limit=0&limit=1").await;
    assert_eq!(status, 200);
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=14400");
    let vary = headers[header::VARY].to_str().unwrap();
    assert!(vary.split(", ").any(|name| name == "Accept"), "{vary}");
    assert_eq!(
        body,
        include_str!("../tests/fixtures/odp-service.json").trim_end()
    );

    let (status, headers, body) = ask("GET", "/api/odp/offerings?limit=1").await;
    assert_eq!(
        (status, headers[header::CACHE_CONTROL].to_str().unwrap()),
        (200, "public, max-age=120")
    );
    assert!(
        body.ends_with(r#""next":"/api/odp/offerings?cursor=eyJvIjowfQ&limit=1"}"#),
        "{body}"
    );

    let (status, headers, body) = ask("GET", "/api/odp/offerings/eno-ads").await;
    assert_eq!(
        (status, headers[header::CACHE_CONTROL].to_str().unwrap()),
        (200, "public, max-age=60")
    );
    assert!(
        body.contains(r#""web_url":"https://eno.vn/advertising-policy""#),
        "{body}"
    );

    for path in ["/api/odp/offerings/a%2Fb", "/api/odp/offerings/unknown"] {
        let (status, _, body) = ask("GET", path).await;
        assert_eq!(status, 404, "{path}");
        assert!(body.contains("No such Offering."));
    }
    // The query is checked before the id is looked up.
    assert_eq!(
        ask("GET", "/api/odp/offerings/unknown?representation=x")
            .await
            .0,
        400
    );
    assert_eq!(ask("GET", "/api/odp/offerings/a?cursor=junk").await.0, 404);
    assert_eq!(ask("GET", "/api/odp/offerings/%FF").await.0, 400);

    for path in [
        "/api/odp/service",
        "/api/odp/offerings",
        "/api/odp/offerings/a",
    ] {
        let (status, headers, body) = ask("OPTIONS", path).await;
        assert_eq!((status, body.as_str()), (204, ""), "{path}");
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_METHODS],
            "GET, OPTIONS"
        );
        assert_eq!(ask("POST", path).await.0, 405, "{path}");
        let (status, _, body) = ask("HEAD", path).await;
        assert!(status == 200 || status == 404, "{path}");
        assert_eq!(body, "");
    }
}

/// The feed of a search asks neither.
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

/// The routes over the site's own search tools and limiter; the caller's address is `ip`.
async fn real(routes: &Router<Cx>, cx: &Cx, ip: &str, path: &str) -> Response {
    let app = routes
        .clone()
        .with_state(cx.clone())
        .layer(Extension(ClientIp(ip.into())));
    let request = Request::builder()
        .uri(path)
        .header(header::ACCEPT, ODP_MEDIA)
        .body(Body::empty())
        .unwrap();
    app.oneshot(request).await.unwrap()
}

/// Expected values: `oracle/db.ts`, the three routes of TypeScript as they are on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_routes_over_the_real_search_and_limiter() {
    let url = std::env::var("ODP_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let lines: Vec<Value> = [
        include_str!("../tests/fixtures/odp-db-1.jsonl"),
        include_str!("../tests/fixtures/odp-db-2.jsonl"),
        include_str!("../tests/fixtures/odp-db-3.jsonl"),
    ]
    .iter()
    .flat_map(|text| text.lines())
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

    let cx = cx_on(&url);
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let deps = SearchDeps::new(&cx, scope, feeds);
    let routes = crate::routes::odp_service::routes()
        .merge(crate::routes::odp_offerings::routes(deps.clone()))
        .merge(crate::routes::odp_offerings_id::routes(deps));

    let mut wrong = Vec::new();
    for (at, case) in lines[1..].iter().enumerate() {
        let path = case[0].as_str().unwrap();
        // Addresses of this test alone, so that no limit is reached.
        let response = real(&routes, &cx, &format!("198.51.100.{at}"), path).await;
        let (status, mut headers, body) = seen_as(response).await;
        // The router counts the body; a JavaScript `Response` leaves that to the server.
        headers.retain(|(name, _)| name != "content-length");
        let got = json!([path, status, headers, body]);
        if got != *case {
            wrong.push(format!("got  {got}\nwant {case}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(4)].join("\n")
    );
    assert_eq!(lines.len(), 80);

    // One address is stopped, another is not. A new minute in between changes nothing: the last one still weighs.
    let mut last = 0;
    for _ in 0..140 {
        let response = real(&routes, &cx, "203.0.113.1", "/api/odp/service").await;
        last = response.status().as_u16();
        if last == 429 {
            let wait = response.headers()[header::RETRY_AFTER].to_str().unwrap();
            assert!((1..=60).contains(&wait.parse::<u32>().unwrap()), "{wait}");
        }
    }
    assert_eq!(last, 429);
    let other = real(&routes, &cx, "203.0.113.2", "/api/odp/service").await;
    assert_eq!(other.status(), StatusCode::OK);
}
