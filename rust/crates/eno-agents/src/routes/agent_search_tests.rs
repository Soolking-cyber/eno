//! The fixtures are recorded by `oracle/route.ts`: the route of TypeScript, its library and its input schema, with
//! stand-ins for the limiter and the search handler that are scripted as the ones here are.

#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use axum::RequestExt;
use axum::body::to_bytes;
use axum::extract::DefaultBodyLimit;
use axum::http::{Method, Request};
use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::cx::{Config, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use tower::ServiceExt;

use super::*;
use crate::mcp_search_tools::{ListingRow, SearchToolError};

const IP: &str = "203.0.113.9";

#[derive(Default)]
struct Script {
    allow: VecDeque<bool>,
    replies: VecDeque<Value>,
    calls: Vec<Value>,
    limits: Vec<Value>,
}

#[derive(Clone, Default)]
struct Fake {
    now: i64,
    script: Arc<Mutex<Script>>,
}

impl Fake {
    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn row(v: &Value) -> ListingRow {
    let text = |name: &str| v[name].as_str().map(str::to_owned);
    ListingRow {
        id: "id".to_owned(),
        title: text("title").unwrap(),
        price: v["price"].as_f64().unwrap(),
        price_unit: text("price_unit").unwrap(),
        negotiable: false,
        listing_type: text("listing_type").unwrap(),
        condition: None,
        location: text("location"),
        district: None,
        city: text("city"),
        category: text("category").unwrap(),
        subcategory: text("subcategory"),
        image: None,
        posted_at: text("posted_at").unwrap(),
        sponsored: v["sponsored"].as_bool(),
        url: text("url").unwrap(),
    }
}

impl Backend for Fake {
    fn origin(&self) -> &str {
        "https://eno.vn"
    }

    fn now(&self) -> DbTime {
        DbTime::from_millis(self.now).unwrap()
    }

    async fn allow(&self, name: &str, key: &str, limit: i32) -> bool {
        let mut script = self.script();
        let key = if name == "agent-search-ip" {
            assert_eq!(key, IP);
            "IP"
        } else {
            key
        };
        script.limits.push(json!([name, key, limit, "1 m"]));
        script.allow.pop_front().unwrap_or(true)
    }

    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        let mut script = self.script();
        script.calls.push(Value::Object(args.clone()));
        let reply = script.replies.pop_front();
        let reply = reply.unwrap_or_else(|| json!({"rows": [], "total": 0}));
        if let Some(message) = reply["tool"].as_str() {
            return Err(SearchError::Tool(SearchToolError {
                code: "invalid_input",
                message: message.to_owned(),
            }));
        }
        if reply["err"] == true {
            return Err(SearchError::Internal(Error::Other("gone".to_owned())));
        }
        Ok(SearchOut {
            total: reply["total"].as_i64().unwrap(),
            listings: reply["rows"].as_array().unwrap().iter().map(row).collect(),
            next_offset: reply["next"].as_i64(),
            capped: reply["capped"] == true,
        })
    }
}

fn app(fake: &Fake) -> Router {
    let fake = fake.clone();
    routes_with(move |(): &()| fake.clone()).layer(Extension(ClientIp(IP.into())))
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

async fn send(fake: &Fake, request: Request<Body>) -> Answer {
    let response = app(fake).oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let mut headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter(|(name, _)| *name != header::VARY && *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect();
    headers.sort();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    Answer {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

fn request(method: &str, uri: &str, body: impl Into<Body>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .body(body.into())
        .unwrap()
}

/// Numbers as JavaScript writes them, so that `6000000.0` and `6000000` are one.
fn plain(v: &Value) -> Value {
    match v {
        Value::Number(n) => number::to_string(n.as_f64().unwrap()).into(),
        Value::Array(a) => a.iter().map(plain).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| json!([k, plain(v)]))
            .collect::<Vec<_>>()
            .into(),
        other => other.clone(),
    }
}

/// The guides change with every carry; the sample holds only that they are there, the full recording all of them.
fn without_guides(body: &str) -> String {
    let Some(at) = body.find("\n# Guides\n") else {
        return body.to_owned();
    };
    let end = body.find("<F>").unwrap_or(body.len());
    format!("{}\n# Guides\n{}", &body[..at], &body[end..])
}

/// One recording; the cases that differ.
async fn replay(text: &str, guides_too: bool) -> (usize, Vec<String>) {
    let mut lines = text.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let footer = head["footer"].as_str().unwrap();
    let (mut count, mut wrong) = (0, Vec::new());
    for line in lines {
        // A posted text or a title with half a character in it cannot be read here; the recorder writes none.
        let case: Value = serde_json::from_str(line).unwrap();
        count += 1;
        let fake = Fake {
            now: head["now"].as_i64().unwrap(),
            ..Fake::default()
        };
        {
            let mut script = fake.script();
            script.allow = case["a"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v == true)
                .collect();
            script.replies = case["r"].as_array().unwrap().iter().cloned().collect();
        }
        let body = case["b"].as_str().unwrap_or_default().to_owned();
        let mut req = request(
            case["m"].as_str().unwrap(),
            case["u"].as_str().unwrap(),
            body,
        );
        for pair in case["h"].as_array().unwrap() {
            req.headers_mut().append(
                HeaderName::from_bytes(pair[0].as_str().unwrap().as_bytes()).unwrap(),
                HeaderValue::from_str(pair[1].as_str().unwrap()).unwrap(),
            );
        }
        let got = send(&fake, req).await;
        let want = &case["o"];
        let mut headers: Vec<(String, String)> = want["h"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        headers.sort();
        let mut body = got.body.replace(footer, "<F>");
        let mut expected = want["t"].as_str().unwrap().to_owned();
        if !guides_too {
            body = without_guides(&body);
            expected = without_guides(&expected);
        }
        let script = fake.script();
        let calls = plain(&Value::Array(script.calls.clone()));
        let limits = Value::Array(script.limits.clone());
        let same = u64::from(got.status) == want["s"].as_u64().unwrap()
            && got.headers == headers
            && body == expected
            && calls == plain(&want["c"])
            && limits == want["l"];
        if !same {
            wrong.push(format!(
                "{line}\n  got {} {:?}\n{body}\n  calls {calls}",
                got.status, got.headers
            ));
        }
    }
    (count, wrong)
}

fn differences(count: usize, wrong: &[String]) -> String {
    format!(
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(3)].join("\n")
    )
}

#[tokio::test]
async fn the_same_as_typescript() {
    let text = include_str!("../../tests/fixtures/agent_search_route.jsonl");
    let (count, wrong) = replay(text, false).await;
    assert!(count > 30);
    assert!(wrong.is_empty(), "{}", differences(count, &wrong));
}

#[test]
#[ignore = "needs the full recording in AGENT_SEARCH_RECORDING; stale after the next guide carry"]
fn the_same_as_typescript_in_full() {
    let path = std::env::var("AGENT_SEARCH_RECORDING").unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    // In a debug build one thread needs a quarter of an hour.
    let (head, cases) = text.split_once('\n').unwrap();
    let cases: Vec<&str> = cases.lines().collect();
    let (mut count, mut wrong) = (0, Vec::new());
    std::thread::scope(|scope| {
        let parts: Vec<_> = cases
            .chunks(cases.len().div_ceil(6))
            .map(|part| {
                let part = format!("{head}\n{}", part.join("\n"));
                scope.spawn(move || {
                    let mut runtime = tokio::runtime::Builder::new_current_thread();
                    let runtime = runtime.build().unwrap();
                    runtime.block_on(replay(&part, true))
                })
            })
            .collect();
        for part in parts {
            let (some, differ) = part.join().unwrap();
            count += some;
            wrong.extend(differ);
        }
    });
    assert_eq!(count, cases.len());
    println!("{count} cases compared");
    assert!(wrong.is_empty(), "{}", differences(count, &wrong));
}

#[test]
fn the_language_is_read_as_typescript_reads_it() {
    let ranges: Vec<(u32, u32)> = serde_json::from_str(include_str!(
        "../../tests/fixtures/agent_search_route_lang.json"
    ))
    .unwrap();
    assert!(VIETNAMESE.is_some());
    for c in (0..=0x10_ffff).filter_map(char::from_u32) {
        let code = u32::from(c);
        let want = ranges.iter().any(|(a, b)| (*a..=*b).contains(&code));
        let got = language(c.encode_utf8(&mut [0; 4])) == "vi";
        assert_eq!(got, want, "U+{code:04X}");
    }
}

#[tokio::test]
async fn the_methods() {
    let fake = Fake::default();
    let got = send(&fake, request("OPTIONS", PATH, Body::empty())).await;
    assert_eq!((got.status, got.body.as_str()), (204, ""));
    let want = [
        ("access-control-allow-headers", "content-type"),
        ("access-control-allow-methods", "GET, POST, OPTIONS"),
        ("access-control-allow-origin", "*"),
        ("access-control-max-age", "86400"),
    ];
    let got: Vec<(&str, &str)> = got
        .headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(got, want);
    for method in ["PUT", "PATCH", "DELETE", "QUERY"] {
        let got = send(&fake, request(method, PATH, Body::empty())).await;
        assert_eq!((got.status, got.body.as_str()), (405, ""), "{method}");
    }
    assert!(fake.script().limits.is_empty());
    // HEAD runs GET: counted and searched.
    let head = request(
        Method::HEAD.as_str(),
        "/api/agent-search?q=sofa",
        Body::empty(),
    );
    assert_eq!(send(&fake, head).await.status, 200);
    assert_eq!(fake.script().limits.len(), 2);
    assert!(!fake.script().calls.is_empty());
}

#[tokio::test]
async fn a_long_body_is_refused_after_the_limit() {
    // Refused by the limit before its length is looked at.
    let fake = Fake::default();
    fake.script().allow.push_back(false);
    let got = send(&fake, request("POST", PATH, "x".repeat(5000))).await;
    assert_eq!((got.status, got.body.as_str()), (429, BUSY));
    assert!(got.headers.contains(&("retry-after".into(), "60".into())));
    let got = send(&fake, request("POST", PATH, "x".repeat(5000))).await;
    assert_eq!((got.status, got.body.as_str()), (413, TOO_LARGE));
    let got = send(&fake, request("POST", PATH, "x".repeat(4096))).await;
    assert_eq!(got.status, 200);
}

/// As TypeScript answered in `oracle/broken_body.ts`: counted once, nothing searched, no `retry-after`.
#[tokio::test]
async fn a_body_that_cannot_be_read_is_a_failure() {
    let fake = Fake::default();
    // Nothing here can make a body that breaks off, so axum's own limit does it: its reader fails in the middle.
    let mut req = request("POST", "/api/agent-search?q=sofa", "x".repeat(64));
    DefaultBodyLimit::max(8).apply(&mut req);
    let got = send(&fake, req.with_limited_body()).await;
    assert_eq!((got.status, got.body.as_str()), (500, FAILED));
    let want = [
        ("access-control-allow-origin", "*"),
        ("cache-control", "no-store"),
        ("content-type", "text/markdown; charset=utf-8"),
        ("x-robots-tag", "noindex"),
    ];
    let want = want.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(got.headers, want);
    let script = fake.script();
    assert_eq!((script.limits.len(), script.calls.len()), (1, 0));
}

/// The service's side of the database. With `AGENT_SEARCH_TEST_DATABASE_LOGIN` (`name:password`, from `oracle/role.sh`) it has the rights
/// that `grants.toml` gives and no more; else it is the owner.
fn service(url: &str) -> DbConfig {
    let Ok(login) = std::env::var("AGENT_SEARCH_TEST_DATABASE_LOGIN") else {
        return DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    };
    let (name, _) = login.split_once(':').unwrap();
    eprintln!("as {name}");
    DbConfig::new(&url.replacen("//postgres@", &format!("//{login}@"), 1)).unwrap()
}

/// The real limiter and the real search, over a database with one listing.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_on_a_database() {
    let url = std::env::var("AGENT_SEARCH_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let db = Db::open(&service(&url)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for key in [IP, "203.0.113.10", "all"] {
        sqlx::query(r#"DELETE FROM "RateLimit" WHERE key LIKE '%' || $1 || '%'"#)
            .bind(key)
            .execute(&mut admin)
            .await
            .ok();
    }
    // The marketplace refuses to search before it knows the desk that it has to leave out.
    for sql in [
        r#"CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id
$$"#,
        r#"INSERT INTO "Profile" ("id","email","unsubscribeToken","updatedAt") VALUES ('00000000-0000-4000-8000-000000000001','desk@example.com','t1','2026-01-01') ON CONFLICT DO NOTHING"#,
        r#"INSERT INTO "Seller" ("id","name","ownerId") VALUES ('desk','Desk','00000000-0000-4000-8000-000000000001') ON CONFLICT DO NOTHING"#,
        r#"INSERT INTO "Seller" ("id","name") VALUES ('shop','Shop') ON CONFLICT DO NOTHING"#,
        r#"INSERT INTO "Category" ("id","name","nameVi","slug","icon","color") VALUES ('ch','Home','Nhà','home-furniture','i','x') ON CONFLICT DO NOTHING"#,
        r#"INSERT INTO "Listing" ("id","title","description","price","location","city","images","categoryId","sellerId","verified","status","searchText","updatedAt")
           VALUES ('sofa1','Sofa giường gỗ sồi','Còn mới',2500000,'Thảo Điền','Hồ Chí Minh','[]','ch','shop',true,'active','sofa giuong go soi',now()) ON CONFLICT DO NOTHING"#,
    ] {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    };
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db, &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let all = routes(SearchDeps::new(&cx, scope, feeds)).with_state(cx);
    let app = all.clone().layer(Extension(ClientIp(IP.into())));
    for n in 1..=21 {
        let req = request("GET", "/api/agent-search?q=zzqx", Body::empty());
        let response = app.clone().oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        if n <= 20 {
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("No live listings or guides"), "{body}");
        } else {
            assert_eq!((status, body.as_str()), (429, BUSY));
        }
    }
    // Another caller has a limit of its own, and finds the listing by its words and by its price.
    let other = all.layer(Extension(ClientIp("203.0.113.10".into())));
    for query in [
        "q=sofa",
        "q=sofa&price_max=3000000&sort=price-low&type=sell",
    ] {
        let uri = format!("/api/agent-search?{query}");
        let req = request("GET", &uri, Body::empty());
        let response = other.clone().oneshot(req).await.unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("/listings/sofa1"), "{query}\n{body}");
    }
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
        Box::pin(async { unreachable!("no ads are asked") })
    }
}
