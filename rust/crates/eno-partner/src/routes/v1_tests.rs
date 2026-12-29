//! All route files of the unit: answers and rows as TypeScript gave them on such a database (`oracle/route.ts`, which says what `{…}` means
//! in a step).

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request},
    response::Response,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, DbTime, RoleCheck, sqlx};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use eno_oauth::{
    agent_auth::{complete_claim, deny_claim, register_service_auth},
    auth::hash_api_key,
    discovery_links::api_link_header,
    oauth_grant::Consent,
    respond::PartnerApi,
    sandbox::Signer,
};
use js_compat::base64;
use regress::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tower::ServiceExt;

use super::super::{
    v1, v1_oauth_token, v1_sandbox_openapi_json, v1_sandbox_path, v1_shop, v1_status, v1_webhooks,
    v1_webhooks_id,
};
use super::*;

const CASES: &[&str] = &[
    include_str!("../../tests/fixtures/area-v1-2-1.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-2.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-3.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-4.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-5.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-6.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-7.jsonl"),
    include_str!("../../tests/fixtures/area-v1-2-8.jsonl"),
];
const WITHOUT_SECRET: &str = include_str!("../../tests/fixtures/area-v1-2-bare.jsonl");
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const ISS: &str = "https://eno.vn";
const IP: &str = "203.0.113.7";
const PERSON: &str = "00000000-0000-4000-8000-000000000001";
/// These need `update_seller_core`, of unit `shared:lib/core#6`.
const CORE: &str = "CORE ";
/// These need `contains_phone_number`, of unit `shared:lib#39`.
const PHONE: &str = "PHONE ";

#[derive(Deserialize)]
struct Start {
    setup: Vec<String>,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    steps: Vec<Step>,
    answers: Vec<Option<Answer>>,
    left: Value,
}

/// Status, headers, body, and the claims of an access token in it.
type Answer = (u16, BTreeMap<String, String>, String, Value);

#[derive(Deserialize)]
struct Step {
    m: Option<String>,
    #[serde(default)]
    p: String,
    #[serde(default)]
    h: BTreeMap<String, String>,
    b: Option<String>,
    #[serde(default)]
    sql: Vec<String>,
    r#do: Option<String>,
    /// Our answer where a decision differs from TypeScript.
    decided: Option<(u16, Value)>,
    #[serde(flatten)]
    more: Value,
}

fn cx(database: &str, secret: bool) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut settings = vec![("NEXT_PUBLIC_APP_URL".to_owned(), ISS.to_owned())];
    if secret {
        let keys = eno_oauth::oauth::OAuth::settings_from("test-secret-for-oauth-grant");
        settings.extend(keys.map(|(name, key)| (name.to_owned(), key)));
        // The keys of the sandbox are signed with it.
        let secret = "test-secret-for-oauth-grant".to_owned();
        settings.push(("SUPABASE_SECRET_KEY".to_owned(), secret));
    }
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn all(cx: Cx) -> Router {
    let secret = || format!("whsec_{}", "a".repeat(32));
    Router::new()
        .merge(v1::routes())
        .merge(v1_status::routes())
        .merge(v1_shop::routes())
        .merge(v1_webhooks::group(secret))
        .merge(v1_webhooks_id::routes())
        .merge(v1_oauth_token::routes())
        .merge(v1_sandbox_path::routes())
        .merge(v1_sandbox_openapi_json::routes())
        .with_state(cx)
}

/// In hexadecimal: an API key is stored as nothing else.
fn sha256(text: &str) -> String {
    hash_api_key(text)
}

fn challenge(verifier: &str) -> String {
    let hash = u128_pair(&sha256(verifier));
    base64::encode_url(&hash)
}

fn u128_pair(hex: &str) -> Vec<u8> {
    let half = |hex: &str| u128::from_str_radix(hex, 16).unwrap().to_be_bytes();
    [half(&hex[..32]), half(&hex[32..])].concat()
}

fn api_key(letter: &str) -> String {
    format!("eno_live_{}", letter.repeat(32))
}

fn replace(text: &str, pattern: &str, with: impl Fn(&str, Option<&str>) -> String) -> String {
    let pattern = Regex::new(pattern).unwrap();
    let (mut out, mut from) = (String::new(), 0);
    for found in pattern.find_iter(text) {
        let group = found.group(1).map(|range| &text[range]);
        out += &text[from..found.start()];
        out += &with(&text[found.range()], group);
        from = found.end();
    }
    out + &text[from..]
}

struct Runner {
    cx: Cx,
    routes: Router,
    admin: PgConnection,
    vars: BTreeMap<String, String>,
    wrong: Vec<String>,
}

impl Runner {
    async fn new(url: &str, secret: bool) -> Self {
        // The login of the Rust service with the grants of these routes, if there is one: `oracle/grants.toml`.
        let login = std::env::var("AREA_V1_2_LOGIN").unwrap_or_else(|_| url.to_owned());
        Self {
            routes: all(cx(&login, secret)),
            cx: cx(url, secret),
            admin: PgConnection::connect(url).await.unwrap(),
            vars: BTreeMap::new(),
            wrong: Vec::new(),
        }
    }

    fn fill(&self, text: &str) -> String {
        let text = replace(text, r"\{K:(.)\}", |_, key| api_key(key.unwrap()));
        let text = replace(&text, r"\{H:(.)\}", |_, key| {
            hash_api_key(&api_key(key.unwrap()))
        });
        let text = replace(&text, r"\{([A-Z]+)\}", |all, name| {
            let known = self.vars.get(name.unwrap());
            known.map_or(all, String::as_str).to_owned()
        });
        replace(&text, r"\{64\|(.*?)\|\}", |_, pair| {
            base64::encode(pair.unwrap().as_bytes())
        })
    }

    async fn run(&mut self, statements: &[String]) {
        for sql in statements {
            let sql = AssertSqlSafe(self.fill(sql));
            sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
        }
    }

    fn set(&mut self, name: &str, value: impl Into<String>) {
        self.vars.insert(name.to_owned(), value.into());
    }

    async fn act(&mut self, what: &str, step: &Step) {
        let now = DbTime::now().millis();
        let seconds = now / 1000;
        let signer = Signer::from_config(&self.cx.config).unwrap();
        let more = &step.more;
        match what {
            "code" => {
                let consent: Consent = serde_json::from_value(json!({
                    "clientId": more["client"],
                    "redirectUri": more["back"],
                    "state": "",
                    "codeChallenge": challenge(more["ver"].as_str().unwrap()),
                    "scopes": more["scopes"],
                    "resource": format!("{ISS}/api/mcp"),
                    "pid": more["who"],
                    "sellers": [],
                    "exp": seconds + 600,
                    "nonce": "n",
                }))
                .unwrap();
                let grants = PartnerApi::new(&self.cx).unwrap().grants;
                let shop = more["shop"].as_str().map(str::to_owned);
                match grants.approve(consent, shop, "App", seconds).await {
                    Ok(Some(code)) => self.set("CODE", code),
                    Ok(None) => assert_eq!(more["fails"], true, "refused"),
                    Err(error) => assert_eq!(more["fails"], true, "{error}"),
                }
            }
            "register" => {
                let made = register_service_auth(&self.cx, "owner@example.com", seconds as f64);
                let made = made.await.unwrap().unwrap();
                self.set("CLAIM", made["claim_token"].as_str().unwrap());
            }
            "allow" | "deny" => {
                let id = self.vars["CLAIM"].split('_').nth(1).unwrap();
                let attempt = json!({ "regId": id, "n": 1, "requestedAt": 0 });
                let done = if what == "allow" {
                    complete_claim(&self.cx, &attempt, PERSON, "s1").await
                } else {
                    deny_claim(&self.cx, &attempt).await
                };
                assert!(done.unwrap());
            }
            "keep" => self.set("OLD", self.vars["RT"].clone()),
            "oldkey" => self.set("SK", signer.mint_key(now - 2 * 86_400_000).key),
            "job" => {
                let key = self.vars["SK"].split('_').nth(3).unwrap();
                let job = signer.start_job(key, now - more["age"].as_i64().unwrap());
                self.set("JOB", job);
            }
            other => panic!("{other}"),
        }
    }

    async fn ask(&mut self, method: &str, step: &Step) -> Answer {
        let method = Method::from_bytes(method.as_bytes()).unwrap();
        let path = self.fill(&step.p);
        let mut request = Request::builder()
            .method(method)
            .uri(&path)
            .extension(ClientIp(IP.into()));
        for (name, value) in &step.h {
            // As Node writes a header.
            let value: Vec<u8> = self.fill(value).chars().map(|c| c as u8).collect();
            request = request.header(name, value);
        }
        let body = step.b.as_ref().map(|body| self.fill(body));
        let request = request.body(body.map_or(Body::empty(), Body::from));
        let answer: Response = self.routes.clone().oneshot(request.unwrap()).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let mut body = String::from_utf8(body.to_vec()).unwrap();
        let claims = self.learn(&body);
        if path.ends_with("openapi.json") {
            body = sha256(&body);
        }
        let headers = self.headers(&parts.headers, parts.status.as_u16());
        (parts.status.as_u16(), headers, self.plain(&body), claims)
    }

    /// What the next steps can use.
    fn learn(&mut self, body: &str) -> Value {
        let body: Value = serde_json::from_str(body).unwrap_or_default();
        for (name, value) in [
            ("AT", &body["access_token"]),
            ("RT", &body["refresh_token"]),
            ("IA", &body["identity_assertion"]),
            ("SK", &body["key"]),
            ("JOB", &body["jobId"]),
            ("WID", &body["webhook"]["id"]),
        ] {
            if let Some(value) = value.as_str() {
                self.set(name, value);
            }
        }
        let Some(token) = body["access_token"].as_str() else {
            return Value::Null;
        };
        let claims = base64::decode_lenient(token.split('.').nth(1).unwrap());
        let c: Value = serde_json::from_slice(&claims).unwrap();
        let sub = c["sub"].as_str().unwrap();
        let (made, ends) = (c["iat"].as_i64().unwrap(), c["exp"].as_i64().unwrap());
        let fresh = (made - DbTime::now().millis() / 1000).abs() < 5;
        let more = c.as_object().unwrap().len() - 8 - usize::from(c.get("aud").is_some());
        json!([
            c["iss"],
            if sub.len() == 25 { "ID" } else { sub },
            c["sid"],
            c["pid"],
            c["scope"],
            ends - made,
            c["aud"],
            fresh,
            c["jti"].as_str().unwrap().len(),
            more
        ])
    }

    fn headers(&self, headers: &HeaderMap, status: u16) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (name, value) in headers {
            let value = value.to_str().unwrap();
            let id = r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";
            let value = match name.as_str() {
                // Of the server, not of the route.
                "content-length" => continue,
                "x-request-id" => replace(value, id, |_, _| "ID".to_owned()),
                "link" if value == api_link_header(ISS) => "LINK".to_owned(),
                "retry-after" if status == 429 => "R".to_owned(),
                _ => self.plain(value),
            };
            assert!(out.insert(name.to_string(), value).is_none(), "{name}");
        }
        out
    }

    /// Without what is made at random or is a moment of now.
    fn plain(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, value) in &self.vars {
            text = text.replace(value, &format!("<{name}>"));
        }
        let now = DbTime::now().millis();
        let text = replace(&text, r"\d{4}-\d\d-\d\dT[\d:.]{12}Z", |date, _| {
            let ms = js_compat::date::parse(date).unwrap() as i64 - now;
            // The dates of the samples are older, the end of a grant is far off.
            if ms.abs() < 2 * 86_400_000 || ms > 100 * 86_400_000 {
                format!("@{}", (ms as f64 / 10_000.0 + 0.5).floor())
            } else {
                date.to_owned()
            }
        });
        let text = replace(&text, r#""c[0-9a-z]{24}""#, |_, _| r#""CUID""#.to_owned());
        let text = replace(&text, "sbx_new_[0-9a-f]{12}", |_, _| {
            "sbx_new_HEX".to_owned()
        });
        let text = replace(&text, "whsec_[A-Za-z0-9+/]{32}", |_, _| "SECRET".to_owned());
        let text = replace(&text, r"reset=\d+", |_, _| "reset=R".to_owned());
        replace(&text, r#""reset":\d+"#, |_, _| r#""reset":R"#.to_owned())
    }

    fn same<T: PartialEq + std::fmt::Debug>(&mut self, got: &T, expected: &T, place: &str) {
        if got != expected {
            let wrong = format!("{place}\n  got      {got:?}\n  expected {expected:?}");
            self.wrong.push(wrong);
        }
    }

    async fn case(&mut self, start: &Start, case: &Case) {
        // The limits count by the minute.
        while DbTime::now().millis() % 60_000 > 50_000 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        self.vars.clear();
        self.run(&start.setup).await;
        for (n, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            self.run(&step.sql).await;
            if let Some(what) = &step.r#do {
                self.act(what, step).await;
            }
            let Some(method) = &step.m else {
                continue;
            };
            let got = self.ask(method, step).await;
            let place = format!("{} {n}: {method} {} {:?}", case.name, step.p, step.b);
            if let Some((status, body)) = &step.decided {
                let got_body: Value = serde_json::from_str(&got.2).unwrap_or_default();
                self.same(&(got.0, &got_body), &(*status, body), &place);
            } else {
                self.same(&Some(&got), &expected.as_ref(), &place);
            }
        }
        // The last use of a key is noted after the answer.
        tokio::time::sleep(Duration::from_millis(60)).await;
        let left: String = sqlx::query_scalar(AssertSqlSafe(start.state.clone()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        // A decided answer may stop at another place than an exception did.
        if !case.name.starts_with("decided") {
            let expected = case.left.as_str().unwrap();
            let expected: Value = serde_json::from_str(expected).unwrap();
            self.same(&left, &expected, &case.name);
        }
    }
}

fn database() -> String {
    let url = std::env::var("AREA_V1_2_DB").unwrap();
    let ours = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(ours, "not a throwaway database");
    url
}

/// The recorded cases: those of the crate, or the whole recording named by `AREA_V1_2_FULL`.
async fn replay(texts: &[&str], secret: bool, fits: impl Fn(&Case) -> bool) -> usize {
    let mut runner = Runner::new(&database(), secret).await;
    let mut lines = texts.iter().flat_map(|text| text.lines());
    let start: Start = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut done = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        if fits(&case) {
            runner.case(&start, &case).await;
            done += 1;
        }
    }
    let wrong = &runner.wrong;
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    done
}

/// The crate's fixtures leave out four long cases.
async fn replay_all(fits: impl Fn(&Case) -> bool) -> usize {
    match std::env::var("AREA_V1_2_FULL") {
        Ok(path) => replay(&[&std::fs::read_to_string(path).unwrap()], true, fits).await,
        Err(_) => replay(CASES, true, fits).await,
    }
}

/// `AREA_V1_2_DB="$(fleetdb area-v1-2)"`, one test after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let bare = replay(&[WITHOUT_SECRET], false, |_| true).await;
    let waits = |case: &Case| case.name.starts_with(CORE) || case.name.starts_with(PHONE);
    let done = replay_all(|case| !waits(case)).await;
    assert!(bare > 2 && done > 150, "{bare} {done}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_sample_listing_is_checked_as_in_typescript() {
    assert!(replay_all(|case| case.name.starts_with(PHONE)).await > 0);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_changed_shop_is_the_one_of_typescript() {
    assert_eq!(replay_all(|case| case.name.starts_with(CORE)).await, 1);
}

/// `oracle/route.ts` calls the handlers alone. This is what Next puts around them.
#[tokio::test]
async fn the_methods_a_route_lacks() {
    let routes = all(cx(NOWHERE, true));
    let ask = async |method: &str, path: &str| {
        let request = Request::builder().method(method).uri(path);
        let request = request.extension(ClientIp(IP.into())).body(Body::empty());
        let answer = routes.clone().oneshot(request.unwrap()).await.unwrap();
        let (parts, body) = answer.into_parts();
        let allow = parts.headers.get("allow").cloned();
        let body = to_bytes(body, 9999).await.unwrap();
        (
            parts.status.as_u16(),
            allow.map(|allow| allow.to_str().unwrap().to_owned()),
            String::from_utf8(body.to_vec()).unwrap(),
        )
    };
    let sandbox = "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT";
    for (path, allow, lacks) in [
        ("/api/v1/oauth/token", "OPTIONS, POST", "GET"),
        ("/api/v1/shop", "GET, HEAD, OPTIONS, PATCH", "POST"),
        ("/api/v1/webhooks", "GET, HEAD, OPTIONS, POST", "DELETE"),
        ("/api/v1/webhooks/h1", "DELETE, OPTIONS", "GET"),
        ("/api/v1/status", "GET, HEAD, OPTIONS", "POST"),
        ("/api/v1/sandbox/openapi.json", "GET, HEAD, OPTIONS", "POST"),
        ("/api/v1/sandbox", sandbox, ""),
        ("/api/v1/sandbox/x/y", sandbox, ""),
    ] {
        let expected = (204, Some(allow.to_owned()), String::new());
        assert_eq!(ask("OPTIONS", path).await, expected, "{path}");
        if !lacks.is_empty() {
            let (status, _, body) = ask(lacks, path).await;
            assert_eq!((status, &*body), (405, ""), "{path}");
        }
    }
    for method in ["POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        let (status, allow, body) = ask(method, "/api/v1").await;
        assert_eq!((status, allow), (404, None), "{method}");
        let message = format!("No API route matches {method} /api/v1.");
        assert!(body.contains(&message), "{body}");
    }
}

/// With the document's own route beside the others' longer path.
#[tokio::test]
async fn without_a_database_the_public_answers_still_come() {
    let routes = all(cx(NOWHERE, true));
    for (path, status) in [
        ("/api/v1/sandbox", 200),
        ("/api/v1/sandbox/openapi.json", 200),
        ("/api/v1/shop", 401),
    ] {
        let request = Request::get(path).extension(ClientIp(IP.into()));
        let request = request.body(Body::empty()).unwrap();
        let answer = routes.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status().as_u16(), status, "{path}");
    }
}
