//! The route against what `oracle/route.ts` recorded from the TypeScript one over the same rows.
#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tower::ServiceExt;

use super::*;

const RECORDED: &str = include_str!("../../tests/fixtures/area-buy-1.jsonl");
const BROWSER: &str =
    "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 Safari/604.1";
const NO_DATABASE: &str = "postgresql://nobody@127.0.0.1:9/none";

/// A line of the recording: SQL that was run, or a request.
#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    Sql { sql: String },
    Ask(Case),
}

/// What is usual is left out.
#[derive(Deserialize)]
struct Case {
    path: String,
    q: Option<String>,
    m: Option<String>,
    #[serde(default)]
    h: Vec<(String, String)>,
    #[serde(default)]
    none: Vec<String>,
    ip: String,
    env: Option<String>,
    to: String,
    op: Option<String>,
    #[serde(default)]
    asked: usize,
}

fn steps() -> impl Iterator<Item = Step> {
    RECORDED
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

impl Case {
    fn request(&self) -> Request<Body> {
        // A URL's fragment stays in the browser.
        let query = self.q.as_deref().unwrap_or_default();
        let query = query.split('#').next().unwrap();
        let mut request = Request::builder()
            .method(self.m.as_deref().unwrap_or("GET"))
            .uri(format!("/api/buy/{}{query}", self.path));
        let own = |name: &str| self.h.iter().any(|(own, _)| own == name);
        for (name, value) in [("host", "eno.vn"), ("user-agent", BROWSER)] {
            if !own(name) && !self.none.iter().any(|none| none == name) {
                request = request.header(name, value);
            }
        }
        for (name, value) in &self.h {
            let value = if value == "~" { BROWSER } else { value };
            let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
            request = request.header(name, bytes);
        }
        let mut request = request.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ClientIp(Arc::from(self.ip.as_str())));
        request
    }
}

/// The stand-in for `lib/admin.ts`, as the oracle has it: a header says who is asking.
#[derive(Clone, Default)]
struct Header {
    asked: Arc<AtomicUsize>,
    cookies: &'static [&'static str],
}

impl Who for Header {
    async fn admin_by_claims(&self, _: &Cx, headers: &HeaderMap, _: &str) -> Told {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Told {
            admin: headers.get("x-test-admin").is_some_and(|v| v == "1"),
            cookies: self.cookies.iter().map(|c| c.parse().unwrap()).collect(),
        }
    }
}

struct App {
    cx: Cx,
    scope: EditionScope,
    rum: RumStore,
    who: Header,
}

impl App {
    fn new(url: &str, who: Header) -> Self {
        let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let edition = EditionConfig::from_env(|key| {
            let value = match key {
                "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
                "HIDDEN_DESK_OWNER_EMAILS" => "desk@example.invalid",
                _ => return None,
            };
            Some(value.to_owned())
        });
        Self {
            scope: EditionScope::new(db.clone(), &edition.unwrap()),
            rum: RumStore::new(db.clone()),
            who,
            cx: Cx {
                db,
                fetch: Fetch::public().unwrap(),
                bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
                storage: None,
                config: Arc::default(),
            },
        }
    }

    async fn ask(&self, node_env: Option<&str>, request: Request<Body>) -> Response {
        let config = Config::new(node_env.map(|v| ("NODE_ENV".to_owned(), v.to_owned())));
        let (who, scope, rum) = (self.who.clone(), self.scope.clone(), self.rum.clone());
        let routes = routes(who, scope, rum, &config, || {
            (StatusCode::IM_A_TEAPOT, "to Next").into_response()
        })
        .with_state(self.cx.clone());
        routes.oneshot(request).await.unwrap()
    }
}

/// The place it sends to. Everything else of the answer is always the same.
async fn sent_to(response: Response) -> String {
    if response.status() == StatusCode::IM_A_TEAPOT {
        return "Next".to_owned();
    }
    let (mut parts, body) = response.into_parts();
    assert_eq!(parts.status, StatusCode::FOUND);
    assert!(to_bytes(body, 1).await.unwrap().is_empty());
    let to = parts.headers.remove(header::LOCATION).unwrap();
    // The server's, not the route's.
    parts.headers.remove(header::CONTENT_LENGTH);
    let mut rest: Vec<(&str, &str)> = parts
        .headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
        .collect();
    rest.sort_unstable();
    let always = [
        ("cache-control", "private, no-store"),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        ("x-robots-tag", "noindex, nofollow"),
    ];
    assert_eq!(rest, always);
    to.to_str().unwrap().to_owned()
}

/// Tickets and ids that are none. A listing whose database is away is Next's.
#[tokio::test]
async fn without_a_database_and_without_counting() {
    let app = App::new(NO_DATABASE, Header::default());
    let mut cases = 0;
    for step in steps() {
        let Step::Ask(case) = step else { continue };
        if !case.path.contains('-') && case.to != "/" {
            continue;
        }
        cases += 1;
        let to = sent_to(app.ask(None, case.request()).await).await;
        assert_eq!(to, case.to, "{} {:?}", case.path, case.q);
    }
    assert!(cases > 100, "{cases}");
    let request = Request::get("/api/buy/cmabc1234567890").extension(ClientIp(Arc::from("anon")));
    let response = app.ask(None, request.body(Body::empty()).unwrap()).await;
    assert_eq!(sent_to(response).await, "Next");
    assert_eq!(app.who.asked.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn other_methods() {
    let app = App::new(NO_DATABASE, Header::default());
    for (method, status, allow) in [
        (Method::POST, 405, None),
        (Method::DELETE, 405, None),
        (Method::OPTIONS, 204, Some("GET, HEAD, OPTIONS")),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/api/buy/klook-cu-chi");
        let request = request.body(Body::empty()).unwrap();
        let response = app.ask(Some("production"), request).await;
        assert_eq!(response.status(), status);
        let sent = response.headers().get(header::ALLOW);
        assert_eq!(sent.map(|v| v.to_str().unwrap()), allow);
    }
}

#[test]
fn a_prefetch_says_so() {
    for (name, value, expected) in [
        ("sec-purpose", "prefetch;prerender", true),
        ("purpose", "PreFetch", true),
        ("sec-purpose", "pre fetch", false),
        ("x-purpose", "prefetch", false),
    ] {
        let mut headers = HeaderMap::new();
        headers.append(name, value.parse().unwrap());
        assert_eq!(is_prefetch(&headers), expected, "{name}: {value}");
    }
}

/// Who asked for a refreshed session gets it with the redirect.
#[tokio::test]
async fn the_cookies_go_with_the_redirect() {
    let who = Header {
        cookies: &["a=1; Path=/", "b=2; Path=/"],
        ..Header::default()
    };
    let app = App::new(NO_DATABASE, who);
    let ticket = steps().find_map(|step| match step {
        Step::Ask(case) if case.path == "klook-cu-chi" && case.asked == 1 => Some(case),
        _ => None,
    });
    let response = app.ask(Some("production"), ticket.unwrap().request()).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    let cookies: Vec<_> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .collect();
    assert_eq!(cookies, ["a=1; Path=/", "b=2; Path=/"]);
}

/// `AREA_BUY_1_DB="$(fleetdb area-buy-1)"`: a throwaway database with the site's tables. It is emptied.
/// `AREA_BUY_1_LOGIN`: the same database with the login of `oracle/grants.toml`, for the route alone.
/// Needs `is_commission_link` (shared:lib#3) and `is_bot_request` (shared:lib#6) as well.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_answer_and_every_count_of_typescript() {
    let url = std::env::var("AREA_BUY_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let login = std::env::var("AREA_BUY_1_LOGIN").unwrap_or_else(|_| url.clone());
    assert!(login.contains("@127.0.0.1:5571/eno_gate_u_"));
    let app = App::new(&login, Header::default());
    let mut sql = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("TRUNCATE rum_daily")
        .execute(&mut sql)
        .await
        .unwrap();
    let (mut cases, mut counted, mut handed, mut wrong) = (0, 0, 0, Vec::new());
    for step in steps() {
        let case = match step {
            Step::Sql { sql: text } => {
                sqlx::raw_sql(AssertSqlSafe(text))
                    .execute(&mut sql)
                    .await
                    .unwrap();
                continue;
            }
            Step::Ask(case) => case,
        };
        cases += 1;
        let node_env = case.env.as_deref().unwrap_or("production");
        app.who.asked.store(0, Ordering::Relaxed);
        let today = vn_day(now_ms());
        let to = sent_to(app.ask(Some(node_env), case.request()).await).await;
        app.rum.flush(now_ms()).await.unwrap();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "WITH gone AS (DELETE FROM rum_daily RETURNING *)
             SELECT day::text, concat_ws('|', edition, family, dims, bucket, n) FROM gone",
        )
        .fetch_all(&mut sql)
        .await
        .unwrap();
        counted += rows.len();
        let expected: Vec<(String, String)> = case
            .op
            .iter()
            .map(|op| (today.clone(), op.clone()))
            .collect();
        let asked = app.who.asked.load(Ordering::Relaxed);
        // Handed on, uncounted: only what TypeScript, too, sent to the listing's own page.
        let own_page = format!("/listings/{}", case.path);
        let to = if to == "Next" && case.to == own_page {
            handed += 1;
            own_page
        } else {
            to
        };
        if to != case.to || rows != expected || asked != case.asked {
            wrong.push(format!(
                "{} {:?} {:?} {}: {to} {rows:?} {asked}, not {} {:?} {}",
                case.path, case.q, case.h, case.ip, case.to, case.op, case.asked
            ));
        }
    }
    println!("{cases} cases, {counted} counted, {handed} handed on");
    assert!(
        cases > 230 && counted > 90 && handed > 0,
        "{cases} {counted} {handed}"
    );
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}
