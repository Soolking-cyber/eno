//! Both routes of the partner inbox against `oracle/route.ts`: the real TypeScript routes and all they call, on the same rows.

use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderValue, Method, Request, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_trust::listing_photo_verdict::sha256;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

struct Recording {
    head: Value,
    worlds: Vec<Value>,
    cases: Vec<Value>,
}

/// With `AREA_PARTNER_INBOX_1_FULL=<file>` the full recording, unpacked.
fn recording() -> Recording {
    let text = std::env::var("AREA_PARTNER_INBOX_1_FULL").map_or_else(
        |_| {
            let rows = include_str!("../../tests/fixtures/partner-inbox-1-rows.jsonl");
            rows.to_owned() + include_str!("../../tests/fixtures/partner-inbox-1-cases.jsonl")
        },
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let head = lines.next().unwrap();
    let (cases, worlds) = lines.partition(|line| line.get("name").is_some());
    Recording {
        head,
        worlds,
        cases,
    }
}

fn open(database: &str) -> Db {
    Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The settings of a case over the usual ones.
fn cx(db: &Db, head: &Value, case: &Value) -> Cx {
    let mut settings = head["usual"].as_object().unwrap().clone();
    if let Some(own) = case["env"].as_object() {
        settings.extend(own.clone());
    }
    let settings = settings
        .into_iter()
        .map(|(name, value)| (name, value.as_str().unwrap().to_owned()));
    Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// `ids` is how many, their form, and perhaps one member more.
fn body_of(head: &Value, case: &Value) -> String {
    let Some(ids) = case["ids"].as_array() else {
        let body = case["body"].as_str().unwrap_or_default();
        let everyone = head["everyone"].as_str().unwrap();
        return if body == "@everyone" { everyone } else { body }.to_owned();
    };
    let numbered = (0..ids[0].as_u64().unwrap())
        .map(|i| json!(ids[1].as_str().unwrap().replace('#', &format!("{i:012}"))));
    let all: Vec<Value> = ids.iter().skip(2).cloned().chain(numbered).collect();
    json!({ "buyerIds": all }).to_string()
}

/// Without a word on it a case sends the right token.
fn auth_of(head: &Value, case: &Value) -> Option<String> {
    let name = if case["path"].as_str().unwrap().contains("/counts") {
        "PARTNER_INBOX_TOKEN"
    } else {
        "PARTNER_LEADS_TOKEN"
    };
    match case.get("auth") {
        None => Some(format!("Bearer {}", head["usual"][name].as_str().unwrap())),
        Some(sent) => sent.as_str().map(str::to_owned),
    }
}

async fn send(cx: &Cx, head: &Value, method: Method, case: &Value) -> Response {
    let mut request = Request::builder()
        .method(method)
        .uri(case["path"].as_str().unwrap());
    if let Some(sent) = auth_of(head, case) {
        // A character is a byte on the wire. A server takes the space around a value away, as `Headers` does.
        let sent = sent.trim_matches([' ', '\t']).chars();
        let sent: Vec<u8> = sent.map(|c| u8::try_from(c).unwrap()).collect();
        let sent = HeaderValue::from_bytes(&sent).unwrap();
        request = request.header(header::AUTHORIZATION, sent);
    }
    let request = request.body(Body::from(body_of(head, case))).unwrap();
    let routes = routes().merge(super::super::partner_inbox_counts::routes());
    any_service(routes.with_state(cx.clone()))
        .call(request, ())
        .await
}

fn method_of(case: &Value) -> Method {
    case["method"].as_str().unwrap_or("GET").parse().unwrap()
}

/// `blocked` in one order: TypeScript asks for none.
fn sorted(text: &str) -> Value {
    let mut answer: Value = serde_json::from_str(text).unwrap();
    if let Some(blocked) = answer.get_mut("blocked").and_then(Value::as_array_mut) {
        blocked.sort_by_key(Value::to_string);
    }
    answer
}

async fn check(cx: &Cx, head: &Value, case: &Value) {
    let name = &case["name"];
    let got = send(cx, head, method_of(case), case).await;
    let known = case["rust"].as_u64();
    let status = u64::from(got.status().as_u16());
    assert_eq!(status, known.or(case["status"].as_u64()).unwrap(), "{name}");
    if known.is_some() {
        return;
    }
    for header in ["cache-control", "content-type"] {
        // Without a number: those of most answers.
        let kind = usize::try_from(case["headers"].as_u64().unwrap_or(0)).unwrap();
        let expected = &head["headers"][kind];
        let expected = expected.as_array().unwrap();
        let expected = expected.iter().find(|pair| pair[0] == header);
        let expected = expected.map(|pair| pair[1].as_str().unwrap());
        let got = got.headers().get(header);
        let got = got.map(|value| value.to_str().unwrap());
        assert_eq!(got, expected, "{name}");
    }
    let body = to_bytes(got.into_body(), usize::MAX).await.unwrap();
    let body = std::str::from_utf8(&body).unwrap();
    let expected = case["text"].as_str().unwrap();
    // `size` is in UTF-16 units.
    let size = u64::try_from(body.encode_utf16().count()).unwrap();
    assert_eq!(size, case["size"].as_u64().unwrap(), "{name}: {body}");
    if body == expected || sha256(body.as_bytes()) == expected {
        return;
    }
    assert!(body.contains(r#""blocked":[{"#), "{name}: {body}");
    assert_eq!(sorted(body), sorted(expected), "{name}");
}

#[test]
fn the_floor_is_the_one_of_typescript() {
    assert_eq!(recording().head["notice"], NOTICE_FROM);
}

#[test]
fn a_time_is_read_with_and_without_milliseconds_and_with_an_offset() {
    for text in [
        "2026-11-15T00:00:00.000+07:00",
        "2026-11-15T00:00:00+07:00",
        "2026-11-14T17:00:00.000Z",
        "2026-11-14T17:00:00Z",
    ] {
        assert_eq!(time(text), Some(NOTICE_FROM as f64), "{text}");
    }
    for text in ["", "nonsense", "2026-13-01", "12", "Dec 16 2026"] {
        assert_eq!(time(text), None, "{text}");
    }
}

#[tokio::test]
async fn methods_as_next_answers_them() {
    let recording = recording();
    let head = &recording.head;
    let cx = cx(&open(NOWHERE), head, &json!({}));
    let leads = json!({ "path": "/api/partner-inbox/leads", "auth": null });
    let counts = json!({ "path": "/api/partner-inbox/counts", "auth": null });
    for (route, allow) in [
        (&leads, "GET, HEAD, OPTIONS, POST"),
        (&counts, "GET, HEAD, OPTIONS"),
    ] {
        let options = send(&cx, head, Method::OPTIONS, route).await;
        assert_eq!(options.status(), StatusCode::NO_CONTENT);
        assert_eq!(options.headers()[header::ALLOW], allow);
        for method in [Method::PUT, Method::PATCH, Method::DELETE] {
            let refused = send(&cx, head, method, route).await;
            assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED);
        }
        let answer = send(&cx, head, Method::HEAD, route).await;
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    }
    let post = send(&cx, head, Method::POST, &counts).await;
    assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
}

/// Every refusal of TypeScript is decided before the database, and a database that is away is never "nobody is gone".
#[tokio::test]
async fn refusals_need_no_database_and_without_one_nothing_is_answered() {
    let recording = recording();
    let db = open(NOWHERE);
    let mut refused = 0;
    for case in &recording.cases {
        let status = case["rust"].as_u64().or(case["status"].as_u64()).unwrap();
        if (400..500).contains(&status) {
            check(&cx(&db, &recording.head, case), &recording.head, case).await;
            refused += 1;
        }
    }
    assert!(refused > 90, "{refused}");
    for case in [
        json!({ "path": "/api/partner-inbox/counts" }),
        json!({ "path": "/api/partner-inbox/leads" }),
        json!({ "path": "/api/partner-inbox/leads", "method": "POST", "ids": [2, "00000000-0000-4000-8000-#"] }),
    ] {
        let got = send(
            &cx(&db, &recording.head, &case),
            &recording.head,
            method_of(&case),
            &case,
        )
        .await;
        assert_eq!(got.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!got.headers().contains_key(header::CACHE_CONTROL));
        assert!(to_bytes(got.into_body(), 100).await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_body_beyond_the_bound_is_refused_whole() {
    let recording = recording();
    let case = json!({ "path": "/api/partner-inbox/leads", "body": format!(r#"{{"buyerIds":["{}"]}}"#, "a".repeat(MAX_BODY)) });
    let got = send(
        &cx(&open(NOWHERE), &recording.head, &case),
        &recording.head,
        Method::POST,
        &case,
    )
    .await;
    assert_eq!(got.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = to_bytes(got.into_body(), 100).await.unwrap();
    assert_eq!(body, r#"{"error":"too_many_ids"}"#);
}

/// `AREA_PARTNER_INBOX_1_DB=$(W/bin/fleetdb area-partner-inbox-1)`
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn both_routes_as_typescript_on_the_same_rows() {
    let url = std::env::var("AREA_PARTNER_INBOX_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let recording = recording();
    let head = &recording.head;
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let (mut loaded, mut run) = (None, 0);
    let mut db = open(&url);
    for case in &recording.cases {
        let world = usize::try_from(case["world"].as_u64().unwrap()).unwrap();
        if loaded != Some(world) {
            for statement in head["setup"].as_array().unwrap() {
                let statement = AssertSqlSafe(statement.as_str().unwrap().to_owned());
                sqlx::query(statement).execute(&mut sql).await.unwrap();
            }
            for fill in head["fill"].as_array().unwrap() {
                let rows = &recording.worlds[world][fill[0].as_str().unwrap()];
                if rows.is_array() {
                    let statement = AssertSqlSafe(fill[1].as_str().unwrap().to_owned());
                    let query = sqlx::query(statement).bind(rows.to_string());
                    query.execute(&mut sql).await.unwrap();
                }
            }
            loaded = Some(world);
        }
        // `before` takes a table away: with connections of its own no plan from an earlier case is left.
        let renames = case["before"].is_array();
        if renames {
            db = open(&url);
        }
        for step in ["before", "", "after"] {
            for statement in case[step].as_array().into_iter().flatten() {
                let statement = AssertSqlSafe(statement.as_str().unwrap().to_owned());
                sqlx::query(statement).execute(&mut sql).await.unwrap();
            }
            if step.is_empty() {
                check(&cx(&db, head, case), head, case).await;
                run += 1;
            }
        }
        if renames {
            db = open(&url);
        }
    }
    println!("{run} cases, {} worlds", recording.worlds.len());
    assert!(run > 240, "{run}");
}
