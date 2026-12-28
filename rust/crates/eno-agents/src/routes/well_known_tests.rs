//! The recordings are from `oracle/x.ts`: six site addresses, all routes, and headers a client may send.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderName, HeaderValue, Request, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use tower::ServiceExt;

use super::*;
use crate::routes as all;

const CARD_TYPE: &str = "application/mcp-server-card+json";
/// Their documents come from units that are not ported.
const WAITING: [&str; 3] = [
    "/api/well-known/agent-card",
    "/api/well-known/ai-catalog",
    "/api/well-known/ucp",
];

fn cx(config: Config) -> Cx {
    let db = DbConfig::new("postgres://nobody@127.0.0.1:9/none").unwrap();
    Cx {
        db: Db::open(&db.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    }
}

fn every_route() -> Router<Cx> {
    [
        routes(),
        all::well_known_agent_card::routes(),
        all::well_known_ai_catalog::routes(),
        all::well_known_api_catalog::routes(),
        all::well_known_http_message_signatures_directory::routes(),
        all::well_known_mcp_server_card::routes(),
        all::well_known_muse_challenge::routes(),
        all::well_known_oauth_authorization_server::routes(),
        all::well_known_oauth_protected_resource::routes(),
        all::well_known_oauth_protected_resource_mcp::routes(),
        all::well_known_oauth_protected_resource_mcp_ads::routes(),
        all::well_known_oauth_protected_resource_mcp_chatgpt::routes(),
        all::well_known_oauth_protected_resource_mcp_pilot::routes(),
        all::well_known_oauth_protected_resource_origin::routes(),
        all::well_known_openai_apps_challenge::routes(),
        all::well_known_poppy::routes(),
        all::well_known_ucp::routes(),
    ]
    .into_iter()
    .fold(Router::new(), Router::merge)
}

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn rows() -> Vec<Value> {
    lines(include_str!("../../tests/fixtures/well_known_rows.jsonl")).collect()
}

fn bodies() -> Vec<String> {
    lines(include_str!(
        "../../tests/fixtures/well_known_bodies_1.jsonl"
    ))
    .chain(lines(include_str!(
        "../../tests/fixtures/well_known_bodies_2.jsonl"
    )))
    .map(|body| body.as_str().unwrap().to_owned())
    .collect()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn config_of(row: &Value) -> Config {
    let env = row["env"].as_object().unwrap().iter();
    let mut settings: Vec<_> = env.map(|(k, v)| (k.clone(), text(v).to_owned())).collect();
    if let Some(origin) = row["origin"].as_str() {
        settings.push(("NEXT_PUBLIC_APP_URL".to_owned(), origin.to_owned()));
    }
    Config::new(settings)
}

/// One byte for each character, as JavaScript reads a header.
fn bytes(value: &str) -> HeaderValue {
    let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
    HeaderValue::from_bytes(&bytes).unwrap()
}

fn sent(row: &Value) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for pair in row["sent"].as_array().unwrap() {
        let name = HeaderName::try_from(text(&pair[0])).unwrap();
        headers.append(name, bytes(text(&pair[1])));
    }
    headers
}

async fn ask(router: &Router, method: &str, path: &str, headers: HeaderMap) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    *request.headers_mut().unwrap() = headers;
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap()
}

/// Status, headers and bytes. The length is the server's to say, in TypeScript too.
async fn assert_is(response: Response, row: &Value, bodies: &[String]) {
    let about = format!(
        "{} {} {} {} {}",
        row["method"], row["path"], row["origin"], row["env"], row["sent"]
    );
    assert_eq!(
        u64::from(response.status().as_u16()),
        row["status"],
        "{about}"
    );
    let headers: BTreeMap<_, _> = response
        .headers()
        .iter()
        .filter(|(name, _)| *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.as_str().to_owned(), value.to_str().unwrap().to_owned()))
        .collect();
    let mut expected = row["headers"].clone();
    if row["path"] == "/api/well-known/ucp" {
        // Recorded with Bun; Next builds this one with Node.
        expected["content-type"] = json!("application/json");
    }
    assert_eq!(json!(headers), expected, "{about}");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let expected = usize::try_from(row["body"].as_u64().unwrap()).unwrap();
    assert_eq!(body, bodies[expected], "{about}");
}

async fn compare(wanted: impl Fn(&str) -> bool) -> usize {
    let bodies = bodies();
    let mut compared = 0;
    for row in rows().iter().filter(|row| wanted(text(&row["path"]))) {
        let router = every_route().with_state(cx(config_of(row)));
        let (method, path) = (text(&row["method"]), text(&row["path"]));
        let response = ask(&router, method, path, sent(row)).await;
        assert_is(response, row, &bodies).await;
        compared += 1;
    }
    compared
}

#[tokio::test]
async fn every_answer_is_that_of_the_typescript() {
    let compared = compare(|path| !WAITING.contains(&path)).await;
    assert!(compared > 100, "{compared}");
}

#[tokio::test]
#[ignore = "needs agent_card (shared:lib/a2a#1), all_tool_descriptors (shared:lib/mcp#1) and ucp_profile (shared:lib/ucp#1), not ported"]
async fn the_three_that_wait_for_other_units() {
    let compared = compare(|path| WAITING.contains(&path)).await;
    assert!(compared >= 18, "{compared}");
}

/// The part of those three that is written here, with TypeScript's own card, tool names and profile.
#[tokio::test]
async fn the_three_that_wait_answer_as_typescript_around_their_documents() {
    let bodies = bodies();
    let mut compared = 0;
    for row in rows()
        .iter()
        .filter(|r| WAITING.contains(&text(&r["path"])))
    {
        // A 304 has no body: the card is then the one of the same site address.
        let full = rows().into_iter().find(|other| {
            other["path"] == row["path"]
                && other["origin"] == row["origin"]
                && other["status"] == 200
        });
        let body = usize::try_from(full.unwrap()["body"].as_u64().unwrap()).unwrap();
        let body = bodies[body].clone();
        let parsed: Value = serde_json::from_str(&body).unwrap();
        let response = match text(&row["path"]) {
            "/api/well-known/agent-card" => all::well_known_agent_card::answer(&sent(row), body),
            "/api/well-known/ucp" => all::well_known_ucp::answer(parsed),
            _ => {
                let tools = parsed["entries"][2]["capabilities"].as_array().unwrap();
                let tools: Vec<&str> = tools.iter().map(text).collect();
                assert_eq!(tools.len(), 28);
                let site = Site::from_config(&config_of(row));
                let catalog = all::well_known_ai_catalog::ai_catalog(&site, &tools);
                (all::well_known_ai_catalog::DOCUMENT, Json(catalog)).into_response()
            }
        };
        assert_is(response, row, &bodies).await;
        compared += 1;
    }
    assert!(compared >= 18, "{compared}");
}

/// Lines of `[header, 1 or 0]`.
fn answers(table: &str, tag: &str) -> Vec<(String, bool)> {
    lines(table)
        .map(|case| {
            let value = text(&case[0]).replace("<C>", CARD_TYPE).replace("<E>", tag);
            (value, case[1] == 1)
        })
        .collect()
}

fn one(name: HeaderName, value: &str) -> HeaderMap {
    HeaderMap::from_iter([(name, bytes(value))])
}

#[tokio::test]
async fn headers_are_read_as_in_the_typescript() {
    let router = every_route().with_state(cx(Config::default()));
    let accept = include_str!("../../tests/fixtures/well_known_accept.jsonl");
    for (value, card) in answers(accept, "") {
        let headers = one(header::ACCEPT, &value);
        let answer = ask(&router, "GET", "/api/well-known/mcp-server-card", headers).await;
        let kind = answer.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert_eq!(kind.starts_with(CARD_TYPE), card, "{value:?}");
    }
    let host = include_str!("../../tests/fixtures/well_known_host.jsonl");
    for (value, signed) in answers(host, "") {
        let path = "/api/well-known/http-message-signatures-directory";
        let answer = ask(&router, "GET", path, one(header::HOST, &value)).await;
        assert_eq!(
            answer.headers().contains_key("signature"),
            signed,
            "{value:?}"
        );
    }
    let card = bodies()
        .into_iter()
        .find(|b| b.contains("eno.vn marketplace search\""));
    let card = card.unwrap();
    let tag = eno_oauth::web_bot_auth::document_etag(&card);
    let none_match = include_str!("../../tests/fixtures/well_known_none_match.jsonl");
    for (value, known) in answers(none_match, &tag) {
        let headers = one(header::IF_NONE_MATCH, &value);
        let answer = all::well_known_agent_card::answer(&headers, card.clone());
        assert_eq!(
            answer.status() == StatusCode::NOT_MODIFIED,
            known,
            "{value:?}"
        );
    }
}

/// Any caller may send this header, so the time to read it must grow with its length only. The rule of the TypeScript, run
/// over the whole header, takes seconds here.
#[tokio::test]
async fn a_long_accept_is_read_at_once() {
    let router = all::well_known_mcp_server_card::routes().with_state(cx(Config::default()));
    let many = format!("{CARD_TYPE};").repeat(4000);
    let spaces = format!("{CARD_TYPE};{}", " ".repeat(130_000));
    for (value, card) in [
        (many.clone(), true),
        (format!("{many}q=0"), false),
        (spaces, true),
    ] {
        let start = std::time::Instant::now();
        let headers = one(header::ACCEPT, &value);
        let response = ask(&router, "GET", "/api/well-known/mcp-server-card", headers).await;
        let took = start.elapsed();
        let kind = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert_eq!(kind.starts_with(CARD_TYPE), card);
        assert!(took.as_millis() < 1500, "{took:?}");
    }
}

/// What Next answers for a route file without the method.
#[tokio::test]
async fn other_methods() {
    let router = every_route().with_state(cx(Config::default()));
    for path in ["/api/well-known/poppy", "/api/well-known/api-catalog"] {
        let answer = ask(&router, "POST", path, HeaderMap::new()).await;
        assert_eq!(answer.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
    let answer = ask(
        &router,
        "OPTIONS",
        "/api/well-known/poppy",
        HeaderMap::new(),
    )
    .await;
    assert_eq!(answer.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
}
