//! Expected values from `oracle/shell.ts`, the TypeScript route around a sweep that is played, and `oracle/nights.ts`, the whole of it on a
//! throwaway database.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, DbError, RoleCheck};
use eno_fetch::Fetch;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

const SHELL: &str = include_str!("../../tests/fixtures/area-cron-licence-holds-1.jsonl");
const NIGHTS: &str = include_str!("../../tests/fixtures/area-cron-licence-holds-1-nights.jsonl");
const SECRET: &str = "cron-secret";
const BEARER: &str = "Bearer cron-secret";

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(url: &str, next: &str, secret: Option<&str>, desk: &str) -> Cx {
    let config = [
        ("CRON_SECRET", secret.unwrap_or_default()),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", desk),
    ];
    let config = config.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

/// A database and a Next that are not there: a sweep that starts ends as `internal_error`.
fn nowhere(secret: Option<&str>) -> Cx {
    let url = "postgresql://nobody@127.0.0.1:9/none";
    cx(url, "http://127.0.0.1:9", secret, "desk@example.test")
}

async fn read(response: Response) -> (u16, String) {
    let kind = response.headers().get(header::CONTENT_TYPE).cloned();
    assert_eq!(kind.unwrap(), eno_guard::JSON_CONTENT_TYPE);
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, method: Method, query: Option<&str>, bearer: Option<&str>) -> Response {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(bearer) = bearer {
        request = request.header(header::AUTHORIZATION, bearer);
    }
    let request = request.body(Body::empty()).unwrap();
    any_service(routes().with_state(cx.clone()))
        .call(request, ())
        .await
}

fn played(sweep: &Value, dry_run: bool) -> Result<LicenceSweepResult, LicenceError> {
    if let Some(message) = sweep["error"].as_str() {
        return Err(if message == LicenceError::DeskUnresolved.to_string() {
            LicenceError::DeskUnresolved
        } else {
            LicenceError::Db(DbError::from(sqlx::Error::Protocol(message.to_owned())))
        });
    }
    let count = |name: &str| usize::try_from(sweep[name].as_u64().unwrap()).unwrap();
    let ids = sweep["pulledIds"].as_array().unwrap().iter();
    let refused = sweep["refused"] == "mass_pull";
    assert_eq!(sweep["grandfatherUntil"], "2026-10-15");
    Ok(LicenceSweepResult {
        checked: count("checked"),
        desk_exempt: count("deskExempt"),
        whitelisted: count("whitelisted"),
        grandfathered: count("grandfathered"),
        grandfather_until: "2026-10-15",
        refused: refused.then_some(SweepRefusal::MassPull),
        would_pull: refused.then(|| count("wouldPull")),
        dry_run,
        pulled: count("pulled"),
        pulled_ids: ids.map(|id| id.as_str().unwrap().to_owned()).collect(),
    })
}

/// Who may start it, what the query means, and the answer to every end of a sweep.
#[tokio::test]
async fn the_answers_of_typescript() {
    // The whole recording is `oracle/full/shell.jsonl.gz`; ENO_LICENCE_HOLDS_FULL names it unpacked.
    let full = std::env::var("ENO_LICENCE_HOLDS_FULL");
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut recorded = lines(full.as_deref().unwrap_or(SHELL));
    let sweeps = recorded.next().unwrap();
    let (mut refused, mut swept, mut homes) = (0, 0, 0);
    for case in recorded {
        let text = |name: &str, usual: &'static str| match case.get(name) {
            None => Some(usual.to_owned()),
            Some(value) => value.as_str().map(str::to_owned),
        };
        let (secret, bearer) = (text("secret", SECRET), text("header", BEARER));
        let query = case["query"].as_str();
        let expected = (
            u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
            case["body"].as_str().unwrap().to_owned(),
        );
        let Some(sweep) = case["sweep"].as_u64() else {
            let cx = nowhere(secret.as_deref());
            let response = ask(&cx, Method::GET, query, bearer.as_deref()).await;
            assert_eq!(read(response).await, expected, "{case}");
            refused += 1;
            continue;
        };
        let options = read_options(query.unwrap_or_default());
        let options = options.unwrap().expect("options");
        assert_eq!(
            (json!(options.dry_run), json!(options.max_pull)),
            (case["dry"].clone(), case["max"].clone()),
            "{case}"
        );
        let result = played(&sweeps[usize::try_from(sweep).unwrap()], options.dry_run);
        let home = result.as_ref().is_ok_and(home_changed);
        assert_eq!(home, case.get("pages") == Some(&json!(["/"])), "{case}");
        homes += usize::from(home);
        let response = answer(result, options.max_pull).into_response();
        assert_eq!(read(response).await, expected, "{case}");
        swept += 1;
    }
    println!("{refused} refused, {swept} swept, {homes} with the home page");
    assert!(refused > 200 && swept > 150 && homes > 80);
}

#[tokio::test]
async fn a_sweep_that_cannot_ask_the_database_says_nothing_of_it() {
    let response = ask(&nowhere(Some(SECRET)), Method::GET, None, Some(BEARER)).await;
    let expected = (500, r#"{"error":"internal_error"}"#.to_owned());
    assert_eq!(read(response).await, expected);
}

/// HEAD with the secret starts nothing: a sweep would be the 500 of the test above.
#[tokio::test]
async fn get_alone_starts_a_sweep() {
    let cx = nowhere(Some(SECRET));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
        (Method::OPTIONS, 204),
    ] {
        let response = ask(&cx, method.clone(), None, Some(BEARER)).await;
        assert_eq!(response.status().as_u16(), status, "{method}");
    }
}

/// Stands for Next: keeps every page it is told to refresh.
async fn next() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let pages = Arc::new(Mutex::new(Vec::new()));
    let kept = pages.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            let mut chunk = [0; 4096];
            let body = loop {
                let n = socket.read(&mut chunk).await.unwrap();
                assert_ne!(n, 0, "the call ended early");
                got.extend_from_slice(&chunk[..n]);
                let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                if let Ok(body) = serde_json::from_slice::<Value>(&got[at + 4..]) {
                    break body;
                }
            };
            for path in body["paths"].as_array().unwrap() {
                kept.lock().unwrap().push(path.as_str().unwrap().to_owned());
            }
            let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
            socket.write_all(ok).await.unwrap();
        }
    });
    (base, pages)
}

const SEED: &str = r#"truncate "Listing", "Seller", "Category", "Profile", compliance_audit cascade;
insert into "Category" (id, name, "nameVi", slug, icon, color) select s, s, s, s, '', '' from unnest(array['services', 'teachers']) s;
insert into "Profile" (id, email, "unsubscribeToken", "updatedAt")
    values ('00000000-0000-4000-8000-000000000001', 'desk@example.test', 'u', '2026-01-01');
insert into "Seller" (id, name, "ownerId") values ('desk', 'desk', '00000000-0000-4000-8000-000000000001'),
    ('b6b7b817-6af9-4d37-a762-cf54f6ec74e6', 'v', null), ('s1', 's1', null), ('s2', 's2', null)"#;
const INSERT: &str = r#"insert into "Listing" (id, title, description, price, images, attributes, location, city, "categoryId",
    "subcategorySlug", "sellerId", verified, status, "verificationMethod", "updatedAt")
select id, 'T', 'D', 5, '[]', attributes, 'l', 'hcmc', "categoryId", "subcategorySlug", "sellerId", verified, status,
    "verificationMethod", '2026-01-01' from jsonb_populate_recordset(null::"Listing", $1::text::jsonb)"#;
const LEFT: &str = r#"select coalesce(json_agg(json_build_array(id, verified, "verificationNotes") order by id), '[]')::text from "Listing""#;
const AUDIT: &str = r#"select coalesce(json_agg(json_build_array("subjectId", action) order by id), '[]')::text from compliance_audit"#;

/// The tests share the database, and each night empties it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The recorded nights whose rows `takes` accepts; returns how many.
async fn nights(takes: impl Fn(&Value) -> bool) -> usize {
    let _alone = ONE_AT_A_TIME.lock().await;
    let url = std::env::var("ENO_LICENCE_HOLDS_DB").expect("ENO_LICENCE_HOLDS_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let mut connection = PgConnection::connect(&url).await.unwrap();
    let (base, pages) = next().await;
    let mut cases = 0;
    for case in lines(NIGHTS).filter(takes) {
        sqlx::raw_sql(SEED).execute(&mut connection).await.unwrap();
        sqlx::query(INSERT)
            .bind(case["rows"].to_string())
            .execute(&mut connection)
            .await
            .unwrap();
        pages.lock().unwrap().clear();
        let cx = cx(&url, &base, Some(SECRET), case["email"].as_str().unwrap());
        let response = ask(&cx, Method::GET, case["query"].as_str(), Some(BEARER)).await;
        let (status, body) = read(response).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        for (sql, name) in [(LEFT, "left"), (AUDIT, "audit")] {
            let got: String = sqlx::query_scalar(sql)
                .fetch_one(&mut connection)
                .await
                .unwrap();
            let got: Value = serde_json::from_str(&got).unwrap();
            assert_eq!(got, case[name], "{name} of {case}");
        }
        // After a refusal the refresh is the sweep's own, which goes on after the answer.
        for _ in 0..100 {
            if case["home"] == json!(false) || !pages.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let home = pages.lock().unwrap().iter().any(|page| page == "/");
        assert_eq!(json!(home), case["home"], "{case}");
        cases += 1;
    }
    cases
}

/// Whether the sweep must judge a row: one in the two aisles that is not the desk's.
fn judges(case: &Value) -> bool {
    case["status"] == 200 && {
        let body: Value = serde_json::from_str(case["body"].as_str().unwrap()).unwrap();
        body["checked"] != body["deskExempt"]
    } || case["body"].as_str().unwrap().contains("mass_pull")
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn nights_with_nothing_to_judge_as_typescript() {
    assert_eq!(nights(|case| !judges(case)).await, 20);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn nights_as_typescript() {
    assert_eq!(nights(|_| true).await, 40);
}
