//! Every case of rust/contract/guard-cases.json and every wrapper answer of errors.json, which the TypeScript code produced.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::collections::BTreeMap;

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode},
    response::{IntoResponse, Response},
};
use eno_guard::{
    ApiError, By, Decision, Guard, Json, Limit, RateLimiter, Secret, Settings, Verdict, code,
    cron_allowed, enforce, rate_key_for_ip, read_json,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    edge_secret: String,
    cases: Vec<Case>,
    client_ip: Vec<IpCase>,
}
#[derive(Deserialize)]
struct Case {
    group: String,
    env: Env,
    request: Asked,
    decision: Expected,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Env {
    edge_secret: bool,
    gates: String,
}
#[derive(Deserialize)]
struct Asked {
    method: String,
    host: Option<String>,
    path: String,
    headers: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    by: String,
    action: String,
    status: Option<u16>,
    target: Option<String>,
    headers: BTreeMap<String, String>,
    body: Option<String>,
    if_no_route: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IpCase {
    edge_secret: bool,
    headers: BTreeMap<String, String>,
    client_ip: String,
    rate_key_for_ip: String,
}

fn contract(name: &str) -> String {
    let path = format!("{}/../../contract/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

fn guard(edge_secret: Option<&str>, gates: &str) -> Guard {
    Guard::new(Settings {
        edge_secret: edge_secret.and_then(Secret::new),
        app_review_gates: gates.to_owned(),
    })
    .unwrap()
}

fn header_map(headers: &BTreeMap<String, String>) -> HeaderMap {
    headers
        .iter()
        .map(|(k, v)| {
            (
                HeaderName::try_from(k.as_str()).unwrap(),
                HeaderValue::try_from(v.as_str()).unwrap(),
            )
        })
        .collect()
}

fn plain(headers: &HeaderMap) -> BTreeMap<String, String> {
    headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()))
        .collect()
}

/// Is it Next's to answer? Read from what TypeScript did, never from what Rust says.
fn is_next_own(case: &Case) -> bool {
    let target = case.decision.target.as_deref().unwrap_or_default();
    match case.decision.action.as_str() {
        // The Markdown documents that are Rust's too.
        "rewrite" => {
            !target.starts_with("/api/")
                && ![
                    "/md/agents",
                    "/md/auth",
                    "/md/index",
                    "/md/llms-full",
                    "/md/llms-guides",
                    "/md/llms-teach",
                    "/md/pricing",
                ]
                .contains(&target)
        }
        // A page asked of a host that has none: `cdn.eno.vn/` goes to the apex. By its target, as `/api/%2e%2e/x` is a page.
        "redirect" => {
            case.decision.by == "proxy"
                && case.decision.status == Some(301)
                && target
                    .strip_prefix("https://eno.vn/")
                    .is_some_and(|path| !path.contains('.'))
        }
        _ => false,
    }
}

fn wrong(case: &Case, got: &Decision, markdown: Option<&str>) -> Option<String> {
    let want = &case.decision;
    if is_next_own(case) {
        return (*got != Decision::NotHere).then(|| "a page is not here".to_owned());
    }
    if markdown != want.if_no_route.as_deref() {
        return Some(format!("Markdown not-found {markdown:?}"));
    }
    match got {
        Decision::NotHere => Some("not here".to_owned()),
        Decision::Allow { target, headers } => {
            let expected = match want.action.as_str() {
                "rewrite" => want.target.as_deref().unwrap(),
                "pass" => &case.request.path,
                _ => return Some("allowed".to_owned()),
            };
            (target != expected || plain(headers) != want.headers)
                .then(|| format!("allowed as {target} with {headers:?}"))
        }
        Decision::Answer(answer) => {
            let mut headers = plain(&answer.headers);
            let location = headers.remove("location");
            let by = if want.by == "proxy" {
                By::Proxy
            } else {
                By::NextConfig
            };
            let same = matches!(want.action.as_str(), "redirect" | "respond")
                && answer.by == by
                && Some(answer.status.as_u16()) == want.status
                && location == want.target
                && headers == want.headers
                && answer.body == want.body.clone().unwrap_or_default();
            (!same).then(|| format!("{answer:?}"))
        }
    }
}

#[test]
fn every_guard_case() {
    let file: File = serde_json::from_str(&contract("guard-cases.json")).unwrap();
    let mut guards: BTreeMap<(bool, String), Guard> = BTreeMap::new();
    let mut red = Vec::new();
    let mut pages = 0;
    for case in &file.cases {
        let guard = guards
            .entry((case.env.edge_secret, case.env.gates.clone()))
            .or_insert_with(|| {
                guard(
                    case.env.edge_secret.then_some(&file.edge_secret),
                    &case.env.gates,
                )
            });
        let mut headers = header_map(&case.request.headers);
        if let Some(host) = &case.request.host {
            headers
                .entry("host")
                .or_insert(HeaderValue::try_from(host).unwrap());
        }
        let method = Method::from_bytes(case.request.method.as_bytes()).unwrap();
        let got = guard.decide(&method, &case.request.path, &headers);
        let markdown = guard.markdown_not_found(&case.request.path, &headers);
        pages += usize::from(is_next_own(case));
        // Only asked about an address that is still its own: refusals, redirects and rewrites are answered.
        let markdown = markdown.filter(
            |_| matches!(&got, Decision::Allow { target, .. } if *target == case.request.path),
        );
        if let Some(why) = wrong(case, &got, markdown) {
            red.push(format!(
                "{}: {method} {:?}{} {:?}: {why}",
                case.group, case.request.host, case.request.path, case.request.headers
            ));
        }
    }
    let total = file.cases.len();
    println!(
        "guard cases: {} of {total} right, {pages} of them pages left to Next",
        total - red.len()
    );
    assert!(red.is_empty(), "{} wrong:\n{}", red.len(), red.join("\n"));
    assert!(
        total >= 709 && pages < total / 8,
        "{total} cases, {pages} pages"
    );
}

#[test]
fn every_client_ip_case() {
    let file: File = serde_json::from_str(&contract("guard-cases.json")).unwrap();
    let (open, pinned) = (guard(None, ""), guard(Some(&file.edge_secret), ""));
    for case in &file.client_ip {
        let guard = if case.edge_secret { &pinned } else { &open };
        let ip = guard.client_ip(&header_map(&case.headers));
        assert_eq!(*ip.0, *case.client_ip, "{:?}", case.headers);
        assert_eq!(
            rate_key_for_ip(&ip.0),
            case.rate_key_for_ip,
            "{:?}",
            case.headers
        );
    }
    println!("client address cases: {} right", file.client_ip.len());
    assert!(file.client_ip.len() >= 64);
}

struct Spent;
impl RateLimiter for Spent {
    async fn check(&self, _: &Limit, _: &str) -> Verdict {
        Verdict {
            allowed: false,
            reset_sec: 42,
        }
    }
}

async fn body(text: impl Into<Body>) -> Result<Value, ApiError> {
    read_json(Request::post("/api/x").body(text.into()).unwrap()).await
}

fn show(answer: Result<Value, ApiError>) -> Response {
    answer.map(Json).into_response()
}

/// What Rust answers in the situation TypeScript gave this name.
async fn wrapper(name: &str) -> Response {
    let secret = Secret::new("contract-cron-secret").unwrap();
    let cron = |secret: Option<&Secret>, sent: &str| {
        let headers = header_map(&BTreeMap::from([(
            "authorization".to_owned(),
            format!("Bearer {sent}"),
        )]));
        show(
            cron_allowed(secret, &headers)
                .then(|| json!({ "ok": true }))
                .ok_or(ApiError::not_cron()),
        )
    };
    let limit = Limit {
        bucket: "x",
        max: 1,
        window_sec: 60,
        strict: false,
    };
    let over = format!("\"{}\"", "a".repeat(eno_guard::JSON_BODY_CAP));
    match name {
        "auth userId or profile, nobody signed in" => ApiError::auth_required().into_response(),
        "auth admin, not an admin" => ApiError::not_admin().into_response(),
        "auth cron, CRON_SECRET unset on the server" => cron(None, "contract-cron-secret"),
        "auth cron, wrong token" => cron(Some(&secret), "wrong"),
        "auth cron, right token" => cron(Some(&secret), "contract-cron-secret"),
        "rate limited, window resets in 42 s" => show(
            enforce(&Spent, &limit, "k")
                .await
                .map(|()| json!({ "ok": true })),
        ),
        "body missing" => show(body(Body::empty()).await),
        "body not JSON" => show(body("{").await),
        "body fails validation" | "apiFail(code) with no status" => {
            ApiError::bad_request().into_response()
        }
        "body fails validation, the route names invalid_body" => {
            ApiError::new(code!("invalid_body"), StatusCode::BAD_REQUEST).into_response()
        }
        "body over 65536 bytes" => {
            let mut request = Request::post("/api/x").body(over.into()).unwrap();
            axum::extract::DefaultBodyLimit::max(eno_guard::JSON_BODY_CAP).apply(&mut request);
            show(read_json(request).await)
        }
        "handler throws ApiError(not_found, 404)" => {
            ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response()
        }
        "handler throws anything else" => ApiError::internal().into_response(),
        "handler returns nothing" => Json(json!({})).into_response(),
        other => panic!("errors.json has a new answer: {other}"),
    }
}

#[tokio::test]
async fn every_wrapper_answer() {
    let file: Value = serde_json::from_str(&contract("errors.json")).unwrap();
    let answers = file["wrapper"].as_object().unwrap();
    for (name, want) in answers {
        let got = wrapper(name).await;
        assert_eq!(json!(got.status().as_u16()), want["status"], "{name}");
        assert_eq!(json!(plain(got.headers())), want["headers"], "{name}");
        let text = to_bytes(got.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            String::from_utf8_lossy(&text),
            want["body"].as_str().unwrap(),
            "{name}"
        );
    }
    println!("wrapper answers: {} right", answers.len());
}
