//! `GET` and `POST /api/listings` against `tests/fixtures/area-listings-2-*`, recorded from the TypeScript route by
//! `w/area-listings-2/oracle/feed.ts` on the rows of the feed's own recordings and `area-listings-2-extra.sql`. Vertex, the ads and
//! `createListingCore` were stand-ins there and are here; the feed, the spelling, the word drop, the shop and the enforcement gate
//! are the real ones. `AREA_LISTINGS_2_DB="$(fleetdb area-listings-2)"`: it is emptied.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use eno_ads::serve::AdPick;
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_core::{cx::Config, vertex_search::SearchFilters};
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use eno_listings::trending_rail::{TRENDING_ORDER, pick_rail_ids};
use js_compat::base64;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;
use crate::listings_feed_payload::{FeedPayloads, Neighbours};

const ROWS: [&str; 2] = [
    include_str!("../../../eno-listings/tests/fixtures/feed-query-rows-1.jsonl"),
    include_str!("../../../eno-listings/tests/fixtures/feed-query-rows-2.jsonl"),
];
const EXTRA: &str = include_str!("../../tests/fixtures/area-listings-2-extra.sql");

/// One table: what most of its rows share, and what each has of its own.
async fn insert(admin: &mut PgConnection, table: &str, base: &Value, rows: Vec<Value>) {
    let names: BTreeSet<&String> = rows
        .iter()
        .chain([base])
        .flat_map(|row| row.as_object().unwrap().keys())
        .collect();
    let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let names = names.join(", ");
    let sql = format!(
        r#"INSERT INTO "{table}" ({names}) SELECT {names}
           FROM jsonb_populate_recordset(jsonb_populate_record(NULL::"{table}", $1), $2)"#
    );
    sqlx::query(AssertSqlSafe(sql))
        .bind(base)
        .bind(Value::Array(rows))
        .execute(admin)
        .await
        .unwrap();
}

async fn run(admin: &mut PgConnection, statement: &str) {
    sqlx::query(AssertSqlSafe(statement.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}

async fn seed(admin: &mut PgConnection) {
    run(
        admin,
        r#"TRUNCATE "Listing", "Seller", "Profile", "Category", "Translation" CASCADE"#,
    )
    .await;
    let mut table: Option<(String, Value, Vec<Value>)> = None;
    for line in ROWS.iter().flat_map(|rows| rows.lines()) {
        let line: Value = serde_json::from_str(line).unwrap();
        if let Some(head) = line.as_array() {
            let name = head[0].as_str().unwrap().to_owned();
            let next = (name, head[1].clone(), Vec::new());
            if let Some((name, base, rows)) = table.replace(next) {
                insert(admin, &name, &base, rows).await;
            }
        } else {
            table.as_mut().unwrap().2.push(line);
        }
    }
    let (name, base, rows) = table.unwrap();
    insert(admin, &name, &base, rows).await;
    for statement in EXTRA.split(";\u{1e}\n").filter(|s| !s.trim().is_empty()) {
        run(admin, statement).await;
    }
}

struct NoVertex;

impl Engine for NoVertex {
    fn configured(&self) -> bool {
        false
    }

    fn charge(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    fn search(&self, _: String, _: SearchFilters) -> BoxFuture<'static, Option<Vec<String>>> {
        Box::pin(async { None })
    }
}

/// The real rail and no ad.
struct Others(Cx);

impl Neighbours for Others {
    fn rail_ids<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async move {
            let pool = usize::try_from(pool).unwrap();
            let ids = pick_rail_ids(&self.0, &scoped, &TRENDING_ORDER, pool, take, Some(exclude));
            Ok(ids.await.unwrap())
        })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        Box::pin(async {
            AdPick {
                listing: None,
                creative: None,
            }
        })
    }
}

/// `createListingCore` as the recording's stand-in: what it was given, and what it was told to do.
#[derive(Default)]
struct Told {
    what: Mutex<Value>,
    given: Mutex<Value>,
}

impl CreateCore for Told {
    fn create(
        &self,
        _: Cx,
        input: CreateInput,
    ) -> BoxFuture<'static, Result<Created, CreateError>> {
        let price = js_compat::json::parse(&js_compat::json::stringify(&input.price).unwrap());
        *self.given.lock().unwrap() = json!([
            input.seller.owner_id.map(|id| id.to_string()),
            input.category.slug,
            input.title,
            price.unwrap(),
            input.guest_create,
            input.require_apply_by
        ]);
        let what = self.what.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(throw) = what.get("throw") {
                let code: PublishBlockCode = serde_json::from_value(throw[0].clone()).unwrap();
                let detail = throw[1].as_str().map(str::to_owned);
                return Err(CreateError::Blocked(PublishBlocked { code, detail }));
            }
            if what.get("fail").is_some() {
                return Err(CreateError::Failed(Error::Other("boom".to_owned())));
            }
            let result = &what["result"];
            Ok(Created {
                id: result["id"].as_str().unwrap().to_owned(),
                verified: result["verified"] == true,
                held: result["held"] == true,
            })
        })
    }
}

/// The auth server: whoever the token says, with no confirmed phone.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let Ok(byte) = stream.read_u8().await else {
                        return;
                    };
                    head.push(byte);
                }
                let head = String::from_utf8(head).unwrap();
                let token = head.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("authorization")
                        .then(|| value.trim())
                });
                let claims = token.and_then(|t| t.split('.').nth(1)).unwrap_or_default();
                let claims: Value =
                    serde_json::from_slice(&base64::decode_lenient(claims)).unwrap_or_default();
                let user = json!({ "id": claims["sub"], "email": "a@example.test" }).to_string();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{user}",
                    user.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

/// The feed behind the routes, to say why one failed.
trait Why {
    fn answer<'a>(&'a self, memo: &'a RequestMemo, p: &'a Query) -> BoxFuture<'a, String>;
}

impl Why for Arc<FeedAnswers<NoVertex>> {
    fn answer<'a>(&'a self, memo: &'a RequestMemo, p: &'a Query) -> BoxFuture<'a, String> {
        Box::pin(async move {
            match answer_feed(self, memo, p, false).await {
                Ok(_) => "answered".to_owned(),
                Err(error) => format!("{error:?}"),
            }
        })
    }
}

struct Server {
    feeds: Arc<FeedAnswers<NoVertex>>,
    routes: Router,
    /// With the real `createListingCore`.
    real: Router,
    db: Db,
    core: Arc<Told>,
}

fn server(url: &str, auth: &str) -> Server {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned)).unwrap();
    let feeds = Feeds::new(&cx, EditionScope::new(db.clone(), &edition));
    let payloads = FeedPayloads::with_engine(feeds, Arc::new(Others(cx.clone())), NoVertex);
    let core = Arc::new(Told::default());
    let answers = Arc::new(FeedAnswers::new(payloads));
    Server {
        feeds: answers.clone(),
        real: routes(answers.clone()).with_state(cx.clone()),
        routes: routes_with(answers, core.clone()).with_state(cx),
        db,
        core,
    }
}

async fn send(routes: &Router, request: axum::http::request::Builder, body: &str) -> Answered {
    let mut request = request.body(Body::from(body.to_owned())).unwrap();
    request
        .extensions_mut()
        .insert(ClientIp("127.0.0.1".into()));
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let cache = answer.headers().get(header::CACHE_CONTROL);
    let cache = cache.map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (status, cache, body)
}

type Answered = (u16, Option<String>, String);

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The keys of the answer, its numbers and which listings, as `oracle/feed.ts` shortens it.
fn short(body: &str) -> Value {
    // A bare 500 has no body.
    let Ok(body) = serde_json::from_str::<Value>(body) else {
        return json!(body);
    };
    let object = body.as_object().unwrap();
    let get = |key: &str| object.get(key).cloned().unwrap_or(Value::Null);
    let ids = object.get("listings").and_then(Value::as_array);
    json!({
        "keys": object.keys().collect::<Vec<_>>(),
        "total": get("total"),
        "offset": get("offset"),
        "limit": get("limit"),
        "ids": ids.map(|l| l.iter().map(|l| l["id"].clone()).collect::<Vec<_>>()),
        "correctedQuery": object.get("correctedQuery").cloned().unwrap_or(json!("absent")),
        "inferred": get("inferredDistrict"),
        "evaluated": get("evaluated"),
    })
}

async fn feed(url: &str, auth: &str) {
    let server = server(url, auth);
    let mut wrong = Vec::new();
    for case in lines(include_str!(
        "../../tests/fixtures/area-listings-2-feed.jsonl"
    )) {
        let query: String = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(Query::parse(case[0].as_str().unwrap()).iter())
            .finish();
        let request = axum::http::Request::get(format!("/api/listings?{query}"));
        let (status, cache, body) = send(&server.routes, request, "").await;
        // Next writes the default of its own where the handler names none.
        let cache_is = case[2].is_null() || cache.as_deref() == case[2].as_str();
        if status >= 500 {
            let memo = RequestMemo::new();
            let p = Query::parse(case[0].as_str().unwrap());
            let why = server.feeds.answer(&memo, &p).await;
            wrong.push(format!("{}: {why}", case[0]));
        }
        if json!(status) != case[1] || !cache_is || short(&body) != case[3] {
            wrong.push(format!(
                "{}\n {cache:?} {}\n {}",
                case[0],
                short(&body),
                case[3]
            ));
        }
    }
    let shown: String = wrong.join("\n").chars().take(6000).collect();
    assert!(wrong.is_empty(), "{} wrong\n{shown}", wrong.len());
    assert!(server.db.shutdown(Duration::from_secs(10)).await);
}

fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub });
    format!(
        "Bearer {}.{}.c2ln",
        part(json!({ "alg": "HS256" })),
        part(claims)
    )
}

async fn posts(url: &str, auth: &str, admin: &mut PgConnection) {
    let person = |n: u64| format!("00000000-0000-4000-8000-0000000000{n:02}");
    let mut wrong = Vec::new();
    let cases = lines(include_str!(
        "../../tests/fixtures/area-listings-2-post.jsonl"
    ));
    for case in cases {
        seed(admin).await;
        let server = server(url, auth);
        *server.core.what.lock().unwrap() = case[2].clone();
        let sixteenth = case[0] == "sixteenth";
        let who = if sixteenth { Some(1) } else { case[0].as_u64() };
        let body = case[1].as_str().unwrap();
        let request = || {
            let mut request = axum::http::Request::post("/api/listings");
            if let Some(who) = who {
                request = request.header(header::AUTHORIZATION, bearer(&person(who)));
            }
            for (name, value) in case[3].as_object().unwrap() {
                let bytes: Vec<u8> = value.as_str().unwrap().chars().map(|c| c as u8).collect();
                request = request.header(name.as_str(), bytes);
            }
            request
        };
        if sixteenth {
            for _ in 0..15 {
                send(&server.routes, request(), body).await;
            }
        }
        let (status, _, answer) = send(&server.routes, request(), body).await;
        assert!(server.db.shutdown(Duration::from_secs(10)).await);
        let funnel: Vec<(String, i32)> = sqlx::query_as(
            r#"SELECT outcome, count::int FROM publish_funnel ORDER BY outcome COLLATE "C""#,
        )
        .fetch_all(&mut *admin)
        .await
        .unwrap();
        let given = server.core.given.lock().unwrap().clone();
        let given = if sixteenth { Value::Null } else { given };
        let got = json!([status, answer, given, funnel]);
        let want = json!([case[4], case[5], case[6], case[7]]);
        if got != want {
            wrong.push(format!("{} {body}\n {got}\n {want}", case[0]));
        }
    }
    let shown: String = wrong.join("\n").chars().take(6000).collect();
    assert!(wrong.is_empty(), "{} wrong\n{shown}", wrong.len());
}

/// The visitor leaves while the post waits for the categories: it is made, and it is counted (decision 48).
async fn a_visitor_who_leaves(url: &str, auth: &str, admin: &mut PgConnection) {
    let server = server(url, auth);
    *server.core.what.lock().unwrap() = json!({ "result": { "id": "n1", "verified": true } });
    let mut lock = PgConnection::connect(url).await.unwrap();
    let mut held = lock.begin().await.unwrap();
    run(
        &mut held,
        r#"LOCK TABLE "Category" IN ACCESS EXCLUSIVE MODE"#,
    )
    .await;
    let who = bearer("00000000-0000-4000-8000-000000000001");
    let request = axum::http::Request::post("/api/listings").header(header::AUTHORIZATION, who);
    let body = r#"{"categorySlug":"furniture-appliances","title":"A good table","contactPhone":"0900000001","price":5}"#;
    let waits = async {
        let sql = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')";
        while !sqlx::query_scalar::<_, bool>(sql)
            .fetch_one(&mut *admin)
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        answer = send(&server.routes, request, body) => panic!("{answer:?}"),
        () = waits => {}
    }
    held.rollback().await.unwrap();
    assert!(server.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(server.core.given.lock().unwrap()[2], "A good table");
    let funnel: Vec<(String, i32)> =
        sqlx::query_as("SELECT outcome, count::int FROM publish_funnel")
            .fetch_all(admin)
            .await
            .unwrap();
    assert_eq!(funnel, [("published".to_owned(), 1)]);
}

#[test]
fn a_user_agent_is_read_as_javascript_reads_it() {
    let mut headers = HeaderMap::new();
    assert_eq!(agent_of(&headers), None);
    let bytes = "EnoNativeApp/2 ios-native \u{110}i\u{1ec7}n".as_bytes();
    headers.insert(header::USER_AGENT, bytes.try_into().unwrap());
    let agent = agent_of(&headers);
    assert!(is_native_app_ua(agent.as_deref()) && native_form_client(agent.as_deref()));
}

/// Where Rust does not answer as TypeScript does (decision 27), and nothing is written.
async fn crafted(url: &str, auth: &str) {
    let server = server(url, auth);
    let who = bearer("00000000-0000-4000-8000-000000000001");
    for body in [
        "null",
        r#"{"categorySlug":"jobs","title":"a\u0000bc","contactPhone":"0900000001"}"#,
    ] {
        let request =
            axum::http::Request::post("/api/listings").header(header::AUTHORIZATION, who.clone());
        let (status, _, answer) = send(&server.routes, request, body).await;
        assert_eq!(
            (status, answer.as_str()),
            (400, r#"{"error":"invalid_input"}"#),
            "{body}"
        );
    }
    let request = axum::http::Request::get("/api/listings?ids=%00");
    assert_eq!(send(&server.routes, request, "").await.0, 400);
    assert!(server.db.shutdown(Duration::from_secs(10)).await);
}

/// The empty database of `AREA_LISTINGS_2_DB`, for one test at a time.
async fn database() -> (tokio::sync::MutexGuard<'static, ()>, String, PgConnection) {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let one = ONE.lock().await;
    let url = std::env::var("AREA_LISTINGS_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let admin = PgConnection::connect(&url).await.unwrap();
    (one, url, admin)
}

/// The answer, the row it leaves and the count, as `oracle/real.ts` recorded them with the real `createListingCore`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_post_through_the_real_core_as_typescript() {
    let (_one, url, mut admin) = database().await;
    let auth = auth_server().await;
    let mut cases = lines(include_str!(
        "../../tests/fixtures/area-listings-2-real.jsonl"
    ))
    .into_iter();
    let rows_of = cases.next().unwrap();
    let mut wrong = Vec::new();
    for case in cases {
        seed(&mut admin).await;
        let server = server(&url, &auth);
        let mut request = axum::http::Request::post("/api/listings").header(
            header::AUTHORIZATION,
            bearer("00000000-0000-4000-8000-000000000001"),
        );
        for (name, value) in case[1].as_object().unwrap() {
            request = request.header(name.as_str(), value.as_str().unwrap());
        }
        let body = case[0].as_str().unwrap().replace("HOST", &auth);
        let (status, _, answer) = send(&server.real, request, &body).await;
        assert!(server.db.shutdown(Duration::from_secs(60)).await);
        let mut answer: Value = serde_json::from_str(&answer).unwrap();
        if answer.get("id").is_some() {
            answer["id"] = json!("NEW");
        }
        if answer["error"] == "apply_by_required" {
            answer["detail"] = json!("WINDOW");
        }
        let sql = AssertSqlSafe(rows_of.as_str().unwrap().to_owned());
        let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(&mut admin).await.unwrap();
        let rows: Vec<Value> = rows
            .iter()
            .map(|row| serde_json::from_str(&row.replace(&auth, "HOST")).unwrap())
            .collect();
        let funnel: Vec<(String, i32)> =
            sqlx::query_as("SELECT outcome, count::int FROM publish_funnel")
                .fetch_all(&mut admin)
                .await
                .unwrap();
        let got = json!([case[0], case[1], status, answer, rows, funnel]);
        if got != case {
            wrong.push(format!("{got}\n{case}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_as_typescript() {
    let (_one, url, mut admin) = database().await;
    let auth = auth_server().await;
    seed(&mut admin).await;
    feed(&url, &auth).await;
    posts(&url, &auth, &mut admin).await;
    seed(&mut admin).await;
    crafted(&url, &auth).await;
    seed(&mut admin).await;
    a_visitor_who_leaves(&url, &auth, &mut admin).await;
}
