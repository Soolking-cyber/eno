//! Both MCP servers against what the TypeScript routes answered with the same fake tools (`oracle/x.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use eno_base::publish_guard::{PublishBlockCode, PublishBlocked};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx, Error};
use eno_db::{Db, DbConfig, DbError, RoleCheck, sqlx};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use eno_oauth::{
    auth::ApiAuth,
    oauth::{AccessClaims, OAuth},
};
use serde::Deserialize as _;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use super::{At, Public, PublicFailure, ToolInfo, Tools, all_ended, methods_with, plain};
use crate::mcp_tool_types::{ToolAnswer, ToolError, ToolFailure};
use crate::routes::mcp_search::routes_with as search_with;

const SEARCH: [&str; 3] = ["search_listings", "get_listing_details", "list_categories"];
const DOCS: [&str; 2] = ["search_docs", "get_doc"];
const OFFER: &str = "Offers moved to make_offer.";
const SHOP: [(&str, &str); 7] = [
    ("list_listings", "listings:read"),
    ("create_listing", "listings:write"),
    ("send_message", "messages:write"),
    ("get_ad_offer", "ads:write"),
    ("promote_listing", "ads:write"),
    ("create_ad", "ads:write"),
    ("get_shop", "listings:read"),
];
const RETIRED: [(&str, &str); 2] = [
    ("offer_amount", OFFER),
    ("amount", "Offers moved to make_offer. (amount)"),
];

/// The tools of `oracle/x.ts`.
#[derive(Clone)]
struct Fake;

fn parse(arguments: &Value) -> Result<(), String> {
    if !arguments.is_object() {
        return Err("(root): Invalid input: expected object".to_owned());
    }
    if arguments.get("bad").is_some() {
        return Err("bad.x: nope; (root): root nope".to_owned());
    }
    Ok(())
}

impl Tools for Fake {
    type Args = (String, Value);

    fn descriptors(&self) -> Vec<Value> {
        let shop = SHOP.iter().map(|(name, _)| *name);
        SEARCH
            .into_iter()
            .chain(shop)
            .chain(DOCS)
            .map(|name| json!({ "name": name, "description": format!("d {name}") }))
            .collect()
    }

    fn ui_list(&self, _: &Cx, _: &str, uris: &[&str]) -> Vec<Value> {
        uris.iter()
            .map(|uri| json!({ "uri": uri, "name": "ui" }))
            .collect()
    }

    fn ui_read(&self, _: &Cx, _: &str, uri: Option<&Value>, uris: &[&str]) -> Option<Value> {
        let uri = uri?.as_str().filter(|uri| uris.contains(uri))?;
        Some(json!({ "contents": [{ "uri": uri }] }))
    }

    fn public(&self, name: &str) -> Option<Public> {
        if SEARCH.contains(&name) {
            Some(Public::Search)
        } else {
            DOCS.contains(&name).then_some(Public::Docs)
        }
    }

    fn parse_public(&self, name: &str, arguments: &Value) -> Result<Self::Args, String> {
        parse(arguments)?;
        Ok((name.to_owned(), arguments.clone()))
    }

    async fn call_public(
        &self,
        _: &Cx,
        _: &str,
        _: &str,
        (name, args): Self::Args,
    ) -> Result<Value, PublicFailure> {
        match args["mode"].as_str() {
            Some("tool_error") => Err(PublicFailure::Refused {
                code: "not_found",
                message: "No such listing.".to_owned(),
            }),
            Some("crash") => Err(PublicFailure::Internal("boom".to_owned())),
            _ => Ok(json!({ "tool": name, "args": args })),
        }
    }

    fn find(&self, name: &str) -> Option<ToolInfo> {
        let (name, scope) = SHOP.iter().find(|(shop, _)| *shop == name)?;
        let retired: &[_] = if *name == "send_message" {
            &RETIRED
        } else {
            &[]
        };
        Some(ToolInfo { scope, retired })
    }

    fn parse(&self, name: &str, arguments: Value) -> Result<Self::Args, String> {
        parse(&arguments)?;
        Ok((name.to_owned(), arguments))
    }

    async fn call(
        &self,
        _: &Cx,
        auth: &ApiAuth,
        (name, args): Self::Args,
        meta: Option<&Map<String, Value>>,
    ) -> Result<ToolAnswer, ToolFailure> {
        let refused = |detail: Option<&str>| {
            Err(ToolFailure::Tool(ToolError {
                code: "job_text".into(),
                message: "Refused.".into(),
                detail: detail.map(str::to_owned),
            }))
        };
        match args["mode"].as_str() {
            Some("tool_error") => Err(ToolError::new("not_found", "No such listing.").into()),
            Some("detail") => refused(Some("description:Visa")),
            Some("empty") => refused(Some("")),
            Some("pay") => Err(ToolFailure::PaymentRequired(json!(
                { "x402Version": 2, "accepts": [{ "amount": "100" }], "error": "payment required" }
            ))),
            Some("meta") => {
                let meta = json!({ "x402/payment-response": { "success": true } });
                let meta = meta.as_object().cloned().unwrap();
                Ok(ToolAnswer::WithMeta(json!({ "ok": true }), meta))
            }
            Some("blocked") => Err(ToolFailure::Publish(PublishBlocked {
                code: PublishBlockCode::deserialize(&args["code"]).unwrap(),
                detail: args["detail"].as_str().map(str::to_owned),
            })),
            Some("crash") => Err(ToolFailure::Internal(Error::Other("boom".to_owned()))),
            _ => Ok(ToolAnswer::Plain(json!(
                { "name": name, "args": args, "meta": meta, "who": auth.key_id }
            ))),
        }
    }
}

/// Made while the test runs: nothing key-shaped is in a file.
fn secret() -> String {
    "throwaway-".repeat(4)
}

fn cx(url: &str) -> Cx {
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn".to_owned()),
        ("SUPABASE_SECRET_KEY", secret()),
    ];
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.map(|(k, v)| (k.to_owned(), v)))),
    }
}

fn token(label: &str, key_id: &str) -> String {
    let all = "listings:read listings:write analytics:read messages:read messages:write ads:write";
    let (scopes, seller) = match label {
        "full" | "slow" => (all, "s1"),
        "chat" => ("messages:read messages:write", ""),
        "read" => ("listings:read", "s1"),
        other => return other.to_owned(),
    };
    let claims = AccessClaims {
        key_id: key_id.to_owned(),
        seller_id: seller.to_owned(),
        profile_id: "00000000-0000-0000-0000-000000000001".to_owned(),
        scopes: scopes.split(' ').map(str::to_owned).collect(),
        aud: None,
    };
    let now = eno_db::DbTime::now().millis().div_euclid(1000);
    let oauth = OAuth::new("https://eno.vn", Some(secret().as_bytes()));
    oauth.issue_access_token(&claims, now).unwrap()
}

fn lines(files: &[&str]) -> Vec<Value> {
    files
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn recorded() -> Vec<Value> {
    let texts: Vec<String> = lines(&[
        include_str!("../../tests/fixtures/mcp_server_texts-0.jsonl"),
        include_str!("../../tests/fixtures/mcp_server_texts-1.jsonl"),
    ])
    .into_iter()
    .map(|text| {
        let text = text.as_str().unwrap().to_owned();
        match text.find("<a*") {
            Some(at) => {
                let end = at + text[at..].find('>').unwrap();
                let count: usize = text[at + 3..end].parse().unwrap();
                format!("{}{}{}", &text[..at], "a".repeat(count), &text[end + 1..])
            }
            None => text,
        }
    })
    .collect();
    let mut rows = lines(&[
        include_str!("../../tests/fixtures/mcp_server-0.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-1.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-2.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-3.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-4.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-5.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-6.jsonl"),
        include_str!("../../tests/fixtures/mcp_server-7.jsonl"),
    ]);
    for row in &mut rows {
        for field in ["b", "body"] {
            if let Some(at) = row[field].as_u64() {
                row[field] = json!(texts[usize::try_from(at).unwrap()]);
            }
        }
    }
    rows
}

fn router(cx: &Cx, server: &str, ip: &str) -> Router {
    let router = match server {
        "search" => search_with(Fake),
        _ => {
            let (path, at) = match server {
                "main" => ("/api/mcp", At::Main),
                "chatgpt" => ("/api/mcp/chatgpt", At::Chatgpt),
                _ => ("/api/mcp/ads", At::Ads),
            };
            Router::new().route(path, methods_with(at, Fake))
        }
    };
    router
        .layer(Extension(ClientIp(ip.into())))
        .with_state(cx.clone())
}

/// Sends one recorded request and compares status, headers and body.
async fn ask(cx: &Cx, row: &Value) {
    let number = row["n"].as_u64().unwrap();
    let ip = format!("10.{}.{}.1", (number >> 8) & 255, number & 255);
    let server = row["s"].as_str().unwrap();
    let path = match server {
        "main" => "/api/mcp",
        "chatgpt" => "/api/mcp/chatgpt",
        "ads" => "/api/mcp/ads",
        _ => "/api/mcp/search",
    };
    let mut request = Request::builder()
        .method(row["m"].as_str().unwrap())
        .uri(path);
    for (name, value) in row["h"].as_object().unwrap() {
        let bytes: Vec<u8> = value
            .as_str()
            .unwrap()
            .chars()
            .map(|c| u8::try_from(c).unwrap())
            .collect();
        request = request.header(name, header::HeaderValue::from_bytes(&bytes).unwrap());
    }
    if let Some(label) = row["a"].as_str() {
        let credential = format!("Bearer {}", token(label, &format!("k{number}")));
        request = request.header(header::AUTHORIZATION, credential);
    }
    let body = row["b"]
        .as_str()
        .map_or_else(Body::empty, |text| Body::from(text.to_owned()));
    let response = router(cx, server, &ip).oneshot(request.body(body).unwrap());
    let response = response.await.unwrap();
    let about = format!(
        "case {number}: {server} {} {} {}",
        row["m"], row["a"], row["b"]
    );
    let about: String = about.chars().take(300).collect();
    assert_eq!(
        u64::from(response.status().as_u16()),
        row["status"],
        "{about}"
    );
    let mut got = BTreeMap::new();
    for (name, value) in response.headers() {
        if *name != header::CONTENT_LENGTH {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            got.insert(name.as_str().to_owned(), value);
        }
    }
    let mut want: BTreeMap<String, String> = row["rh"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
        .collect();
    // The header's bytes are UTF-8 here and Latin-1 in the recording only where they are ASCII.
    if let (Some(got), Some(want)) = (got.get_mut("retry-after"), want.get_mut("retry-after")) {
        got.clear();
        want.clear();
    }
    assert_eq!(got, want, "{about}");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    // Half of an emoji, left by a cut: JavaScript writes it as an escape, Rust text cannot hold it.
    let want = row["body"].as_str().unwrap().replace("\\ud83d", "\u{fffd}");
    assert_eq!(body, want, "{about}");
}

/// GET and OPTIONS ask no database.
#[tokio::test]
async fn pages_and_preflights_as_typescript() {
    let cx = cx("postgres://nobody@127.0.0.1:9/none");
    let mut compared = 0;
    for row in recorded().iter().filter(|row| row["m"] != "POST") {
        ask(&cx, row).await;
        compared += 1;
    }
    assert!(compared > 60, "{compared}");
}

/// The refusal that asks for a sign-in has the caller's id as JavaScript writes it.
#[tokio::test]
async fn the_id_of_a_call_without_a_credential_as_typescript() {
    let mut compared = 0;
    for row in recorded() {
        let want = row["body"].as_str().unwrap();
        let sent = row["b"].as_str().unwrap_or_default();
        if row["status"] != 401 || sent.starts_with('[') || !want.contains("This tool needs you") {
            continue;
        }
        let sent = js_compat::json::parse(sent).unwrap();
        let said: Value = serde_json::from_str(want).unwrap();
        let text = said["error"]["message"].as_str().unwrap();
        let answer = plain(StatusCode::UNAUTHORIZED, sent.get("id"), -32001, text);
        assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body, want, "case {}", row["n"]);
        compared += 1;
    }
    assert!(compared > 30, "{compared}");
}

async fn counts(db: &Db) -> BTreeMap<(String, String), i64> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT name, key, sum(count)::bigint FROM rl_window WHERE name LIKE 'mcp-%' AND key <> '192.0.2.1' GROUP BY name, key",
    )
    .fetch_all(db)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(name, key, count)| ((name, key), count))
        .collect()
}

/// A statement of the test that writes. The values are the test's own.
async fn write(db: &Db, sql: String) {
    let done: Result<(), DbError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                let statement = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
                statement.execute(&mut **tx).await.map_err(DbError::from)?;
                Ok(())
            })
        })
        .await;
    done.unwrap();
}

/// This window and the next are full.
async fn exhaust(db: &Db, name: &str, key: &str) {
    write(
        db,
        format!(
            "INSERT INTO rl_window (name, key, window_start, count, expires_at)
             SELECT '{name}', '{key}', to_timestamp(floor(extract(epoch from now()) / 60) * 60) + make_interval(mins => n),
                    1000000, now() + interval '1 hour' FROM generate_series(0, 1) AS n
             ON CONFLICT (name, key, window_start) DO UPDATE SET count = 1000000"
        ),
    )
    .await;
}

/// Every recorded request: the answer, and the same limiter buckets asked as often.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn requests_as_typescript() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/"),
        "only the throwaway database"
    );
    let cx = cx(&url);
    write(&cx.db, "DELETE FROM rl_window".to_owned()).await;
    write(
        &cx.db,
        r#"INSERT INTO "Profile" (id, email, "displayName", "updatedAt") VALUES
             ('00000000-0000-0000-0000-000000000001', 'mcp@example.test', 'x', now());
           INSERT INTO "Seller" (id, name) VALUES ('s1', 'x')"#
            .to_owned(),
    )
    .await;
    let mut compared = 0;
    for row in recorded() {
        let number = row["n"].as_u64().unwrap();
        let ip = format!("10.{}.{}.1", (number >> 8) & 255, number & 255);
        let kid = format!("k{number}");
        let keys = [
            (ip.clone(), "ip"),
            (kid.clone(), "kid"),
            (format!("key:{kid}"), "key"),
            ("all".to_owned(), "all"),
        ];
        let refused: Vec<&str> = row["refuse"]
            .as_array()
            .unwrap()
            .iter()
            .map(|bucket| bucket.as_str().unwrap())
            .collect();
        for bucket in &refused {
            for (key, _) in &keys {
                exhaust(&cx.db, bucket, key).await;
            }
        }
        if row["a"] == "slow" {
            exhaust(&cx.db, "apiv1", &kid).await;
        }
        if row["a"].is_string() {
            // The key that bought the token.
            write(
                &cx.db,
                format!(
                    r#"INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey") VALUES
                       ('{kid}', 's1', '00000000-0000-0000-0000-000000000001', 'x', '{kid}', '{kid}')"#
                ),
            )
            .await;
        }
        let before = counts(&cx.db).await;
        ask(&cx, &row).await;
        let mut asked: Vec<(String, String)> = Vec::new();
        for ((name, key), count) in counts(&cx.db).await {
            let more = count
                - before
                    .get(&(name.clone(), key.clone()))
                    .copied()
                    .unwrap_or(0);
            let shown = keys.iter().find(|(k, _)| *k == key);
            let shown = shown.map_or(key.as_str(), |(_, shown)| shown);
            for _ in 0..more {
                asked.push((name.clone(), shown.to_owned()));
            }
        }
        let mut want: Vec<(String, String)> = row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| serde_json::from_value(call.clone()).unwrap())
            .collect();
        asked.sort();
        want.sort();
        assert_eq!(asked, want, "case {number}");
        for bucket in refused {
            write(
                &cx.db,
                format!("DELETE FROM rl_window WHERE name = '{bucket}'"),
            )
            .await;
        }
        compared += 1;
    }
    assert!(compared > 700, "{compared}");
}

#[tokio::test]
async fn a_batch_ends_after_all_its_messages() {
    let written = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let slow = Arc::clone(&written);
    let running = vec![
        tokio::spawn(async { panic!("a tool") }),
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            slow.store(true, std::sync::atomic::Ordering::SeqCst);
            Some(1)
        }),
    ];
    assert!(all_ended(running).await.is_err());
    assert!(written.load(std::sync::atomic::Ordering::SeqCst));
    let quiet = vec![
        tokio::spawn(async { Some(1) }),
        tokio::spawn(async { None }),
    ];
    assert_eq!(all_ended(quiet).await.unwrap(), [1]);
}
