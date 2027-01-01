//! What an API key reads, on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`, through the
//! whole server. Every string of a shop carries its mark, so an answer with a mark of the other shop is a mix-up.

mod common;

use std::time::Duration;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, request},
};
use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tower::ServiceExt;

/// Address, and the scope it needs.
const PATHS: [(&str, &str); 4] = [
    ("/api/v1/shop", "listings:read"),
    ("/api/v1/webhooks", "listings:read"),
    ("/api/v1/listings", "listings:read"),
    ("/api/v1/analytics/listings", "analytics:read"),
];
/// In a row that these answers come from, or beside it, and in none of them.
const NEVER: &str = "never-shown";
const ALL_SCOPES: &str = "listings:read analytics:read";

fn key(letter: &str) -> String {
    format!("eno_live_{}", letter.repeat(32))
}

async fn server(switch: Option<&'static str>) -> Router {
    let env = move |name: &str| match name {
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(format!("gamma-{NEVER}@part.example.test")),
        "ENO_RS_PARTNER_KEYS" => switch.map(str::to_owned),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(env).expect("settings"));
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(env).expect("pilot");
    eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app")
}

#[derive(Debug, PartialEq)]
struct Answer {
    status: u16,
    headers: HeaderMap,
    body: String,
}

async fn ask(server: &Router, path: &str, credential: Option<&str>) -> Answer {
    send(server, Request::get(path), credential, Body::empty()).await
}

async fn send(
    server: &Router,
    request: request::Builder,
    credential: Option<&str>,
    body: Body,
) -> Answer {
    // As a partner's backend asks: past the edge.
    let mut request = request.header("host", "eno.vn");
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    let request = request.body(body).expect("request");
    let answer = server.clone().oneshot(request).await.expect("answer");
    let (parts, body) = answer.into_parts();
    let body = to_bytes(body, usize::MAX).await.expect("body");
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body: String::from_utf8(body.to_vec()).expect("text"),
    }
}

async fn by(server: &Router, path: &str, letter: &str) -> Answer {
    ask(server, path, Some(&format!("Bearer {}", key(letter)))).await
}

async fn run(statements: impl IntoIterator<Item = String>) {
    let mut db = common::owner().await;
    for sql in statements {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

fn clear() -> [String; 4] {
    [
        // Its hours go with an ad.
        r#"DELETE FROM "ListingAd" WHERE id LIKE 'part-%'"#.to_owned(),
        r#"DELETE FROM "Listing" WHERE id LIKE 'part-%'"#.to_owned(),
        // Its keys and webhooks go with a shop.
        r#"DELETE FROM "Seller" WHERE id LIKE 'part-%'"#.to_owned(),
        r#"DELETE FROM "Profile" WHERE email LIKE '%@part.example.test'"#.to_owned(),
    ]
}

/// A shop, its owner, its keys (`letter` is good, and its capital revoked) and a webhook.
fn shop(mark: &str, person: &str, letter: &str) -> Vec<String> {
    let listing = |id: &str, title: &str, verified: bool, status: &str| {
        format!(
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, district, images,
                 "categoryId", "subcategorySlug", "listingType", "sellerId", verified, status, "updatedAt", "searchText", views, "contactCount")
               VALUES ('part-{mark}-{id}', '{title}', '{mark} words', 5000000, 'VND', '₫', 'used', 'x', 'Hồ Chí Minh', 'Quận 1', '[]',
                 (SELECT id FROM "Category" WHERE slug = 'electronics'), 'phones-tablets', 'sell', 'part-{mark}', {verified}, '{status}', now(),
                 lower('{title}'), 7, 3)"#
        )
    };
    let hash = |letter: &str| format!("encode(sha256('{}'), 'hex')", key(letter));
    vec![
        format!(
            r#"INSERT INTO "Profile" (id, email, "displayName", "updatedAt") VALUES ('{person}', '{mark}-{NEVER}@part.example.test', 'x', now())"#
        ),
        format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId", bio, phone, "legalName", "idNumber")
               VALUES ('part-{mark}', '{mark} shop', '{person}', '{mark} bio', '{mark}-phone', '{NEVER}', '{mark}-{NEVER}')"#
        ),
        format!(
            r#"INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "revokedAt") VALUES
               ('part-{mark}-key', 'part-{mark}', '{person}', '{NEVER}', 'part-{mark}-1', {}, '{ALL_SCOPES}', NULL),
               ('part-{mark}-old', 'part-{mark}', '{person}', '{NEVER}', 'part-{mark}-2', {}, '{ALL_SCOPES}', now())"#,
            hash(letter),
            hash(&letter.to_uppercase()),
        ),
        format!(
            r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, secret, events) VALUES ('part-{mark}-hook', 'part-{mark}', 'https://x/{mark}', '{NEVER}', '*')"#
        ),
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
           SELECT 'part-c', 'x', 'x', 'electronics', 'i', 'c' WHERE NOT EXISTS (SELECT 1 FROM "Category" WHERE slug = 'electronics')"#
            .to_owned(),
        listing("one", &format!("{mark} thing"), true, "active"),
        listing("held", &format!("{mark} withheld"), false, "active"),
        listing("gone", NEVER, true, "removed"),
        format!(
            r#"INSERT INTO "ListingDailyStat" (id, "listingId", day, views, leads) VALUES
                 ('part-{mark}-day', 'part-{mark}-one', CURRENT_DATE, 5, 2), ('part-{mark}-day-1', 'part-{mark}-one', CURRENT_DATE - 1, 2, 1)"#
        ),
    ]
}

/// The headers of an answer without those that change with each.
fn steady(mut answer: Answer) -> Answer {
    for name in ["x-request-id", "x-ratelimit-remaining", "ratelimit"] {
        answer.headers.remove(name);
    }
    answer
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_reads_its_own_shop() {
    run(clear()).await;
    // Left by a run that failed.
    may_read_an_ad(false).await;
    // One of eno's own desks, whose listings the site does not show. Without one a search refuses to answer.
    run(shop("gamma", "00000000-0000-4000-8000-0000000000c3", "g")).await;
    run(shop("alpha", "00000000-0000-4000-8000-0000000000c1", "a")).await;
    run(shop("beta", "00000000-0000-4000-8000-0000000000c2", "b")).await;
    let on = server(Some("on")).await;

    for (path, _) in PATHS {
        for (letter, mine, other) in [
            ("a", "alpha", "beta"),
            ("b", "beta", "alpha"),
            ("a", "alpha", "beta"),
        ] {
            let answer = by(&on, path, letter).await;
            assert_eq!(answer.status, 200, "{path}: {}", answer.body);
            assert!(answer.body.contains(mine), "{path}: {}", answer.body);
            assert!(!answer.body.contains(other), "{path}: {}", answer.body);
            assert!(!answer.body.contains(NEVER), "{path}: {}", answer.body);
            assert!(answer.headers.contains_key("x-ratelimit-limit"), "{path}");
        }
        // A key that was revoked, one nobody has, and nobody.
        for letter in ["A", "z"] {
            let answer = by(&on, path, letter).await;
            assert_eq!(answer.status, 401, "{path}: {}", answer.body);
            assert!(
                answer.body.contains("Invalid or revoked API key."),
                "{}",
                answer.body
            );
        }
        let nobody = ask(&on, path, None).await;
        assert_eq!(nobody.status, 401, "{path}");
        assert!(nobody.headers.contains_key("www-authenticate"), "{path}");
        // Somebody else's proof is Next's to read. Nothing in this answer may reach the visitor: nginx copies some headers.
        for credential in ["Bearer aaaa.bbbb", "Basic YTpi", "Bearer eno_live_x"] {
            let moved = ask(&on, path, Some(credential)).await;
            assert_eq!(
                moved.headers.get("x-accel-redirect").expect(path),
                "@eno_rs_to_next"
            );
            assert_eq!((moved.status, moved.body.as_str()), (200, ""), "{path}");
            for copied in [
                "cache-control",
                "content-disposition",
                "content-type",
                "expires",
                "set-cookie",
                "accept-ranges",
                "refresh",
                "last-modified",
            ] {
                assert!(!moved.headers.contains_key(copied), "{path}: {copied}");
            }
        }
    }
    a_listing_by_its_id(&on).await;
    the_figures_of_an_ad(&on).await;
    let summary = by(&on, "/api/v1/analytics/summary", "a").await;
    let said: Value = serde_json::from_str(&summary.body).expect("json");
    assert_eq!(
        said["summary"],
        json!({ "total_listings": 2, "total_views": 14, "total_leads": 6, "active": 2, "sold": 0, "hidden": 0, "held": 1 })
    );
    let days = by(&on, "/api/v1/analytics/listings", "a").await;
    let said: Value = serde_json::from_str(&days.body).expect("json");
    let listings = said["listings"].as_array().expect("listings");
    let one = listings.iter().find(|row| row["id"] == "part-alpha-one");
    // The rows hold sums, the answer what each day added.
    let daily = one.expect("the listing")["daily"].as_array().cloned();
    let today = daily.unwrap_or_default().pop().expect("a day");
    assert_eq!((&today["views"], &today["leads"]), (&json!(3), &json!(1)));
    the_tools_of_an_agent(&on).await;
    a_missing_scope(&on).await;
    the_last_use_is_noted(&on).await;
    each_right_is_needed(&on).await;
    what_the_login_itself_may_ask().await;
    may_read_an_ad(false).await;

    // Without the switch, or with a word that is none, nothing of it is there.
    for switch in [None, Some("off"), Some(""), Some("yes")] {
        let off = server(switch).await;
        for (path, _) in PATHS {
            assert_eq!(by(&off, path, "a").await.status, 404, "{switch:?} {path}");
        }
        // The MCP server is there for strangers, and hands every key on.
        let handed = call(&off, Some("a"), "get_shop", json!({})).await;
        assert_eq!(handed, Said::ByNext, "{switch:?}");
        let found = call(&off, None, "search_listings", json!({ "q": "alpha" })).await;
        assert!(matches!(found, Said::Here(_)), "{switch:?}");
    }
    run(clear()).await;
}

/// The login may not call them yet (`scripts/db-gate/grants.toml`), so the rights last as long as this test.
const OF_AN_AD: [&str; 2] = ["ad_of_key(text, text)", "ad_hours_of_key(text, text)"];

async fn may_read_an_ad(may: bool) {
    let (word, link) = if may {
        ("GRANT", "TO")
    } else {
        ("REVOKE", "FROM")
    };
    run(OF_AN_AD.map(|f| format!("{word} EXECUTE ON FUNCTION public.{f} {link} eno_rust"))).await;
}

/// Its own ad, with all its hours; of the other shop, and of an order that nobody paid, nothing. Nothing of the order in the answer.
async fn the_figures_of_an_ad(on: &Router) {
    let ad = |mark: &str, id: &str, status: &str| {
        format!(
            r#"INSERT INTO "ListingAd" (id, "listingId", "sellerId", "bookedByKeyId", via, status, "startsAt", "endsAt", "durationSec", amount, asset, network,
                 "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature, "payloadJson", impressions, clicks, "updatedAt")
               VALUES ('part-{mark}-{id}', 'part-{mark}-one', 'part-{mark}', '{NEVER}', 'bank', '{status}', now() - interval '8 days', now() - interval '1 day',
                 604800, '99000', 'VND', '{NEVER}', '{NEVER}', '{mark}-{id}-{NEVER}', '{NEVER}', '{mark}-{id}-{NEVER}', '1', '{NEVER}', '{{}}', 30, 6, now())"#
        )
    };
    run([
        ad("alpha", "ad", "active"),
        ad("alpha", "waits", "awaiting_transfer"),
        ad("alpha", "off", "cancelled"),
        ad("beta", "ad", "active"),
        r#"INSERT INTO "AdStat" ("adId", bucket, impressions, clicks, invalid, "reachNew") VALUES
             ('part-alpha-ad', '2026-01-01T01:00:00Z', 10, 2, 1, 5), ('part-alpha-ad', '2026-01-01T02:00:00Z', 20, 4, 0, 5)"#
            .to_owned(),
    ])
    .await;
    let path = |id: &str| format!("/api/v1/ads/{id}/stats");
    let without = by(on, &path("part-alpha-ad"), "a").await;
    assert_eq!(without.status, 500, "{}", without.body);
    may_read_an_ad(true).await;
    let own = by(on, &path("part-alpha-ad"), "a").await;
    assert_eq!(own.status, 200, "{}", own.body);
    assert!(!own.body.contains(NEVER), "{}", own.body);
    assert_eq!(own.headers["cache-control"], "private, no-store");
    let said: Value = serde_json::from_str(&own.body).expect("json");
    let (stats, totals) = (&said["stats"], &said["stats"]["totals"]);
    assert_eq!(stats["hourly"].as_array().map(Vec::len), Some(2));
    let figures = ["impressions", "clicks", "invalid", "reach", "paid_vnd"].map(|n| &totals[n]);
    assert_eq!(
        json!(figures),
        json!([30, 6, 1, 10, 99_000]),
        "{}",
        own.body
    );
    for id in [
        "part-beta-ad",
        "part-alpha-waits",
        "part-alpha-off",
        "none",
        "a%201",
    ] {
        let answer = by(on, &path(id), "a").await;
        assert_eq!(answer.status, 404, "{id}: {}", answer.body);
    }
    for letter in ["A", "z"] {
        let answer = by(on, &path("part-alpha-ad"), letter).await;
        assert_eq!(answer.status, 401, "{letter}: {}", answer.body);
    }
    let moved = ask(on, &path("part-alpha-ad"), Some("Bearer aaaa.bbbb")).await;
    assert!(moved.headers.contains_key("x-accel-redirect"));
    let mut owner = common::owner().await;
    for function in OF_AN_AD {
        for (word, link, status) in [("REVOKE", "FROM", 500), ("GRANT", "TO", 200)] {
            let sql = format!("{word} EXECUTE ON FUNCTION public.{function} {link} eno_rust");
            owner.execute(AssertSqlSafe(sql)).await.expect(word);
            let answer = by(on, &path("part-alpha-ad"), "a").await;
            assert_eq!(answer.status, status, "{word} {function}: {}", answer.body);
        }
    }
}

async fn a_listing_by_its_id(on: &Router) {
    let own = by(on, "/api/v1/listings/part-alpha-one", "a").await;
    assert_eq!(own.status, 200, "{}", own.body);
    assert!(own.body.contains("alpha thing"), "{}", own.body);
    for other in ["part-beta-one", "part-alpha-gone", "part-nothing"] {
        let path = format!("/api/v1/listings/{other}");
        let answer = by(on, &path, "a").await;
        assert_eq!(answer.status, 404, "{path}: {}", answer.body);
    }
    // Next's own routes beside it, which only write.
    for path in ["/api/v1/listings/bulk", "/api/v1/listings/sync"] {
        let answer = by(on, path, "a").await;
        assert!(answer.headers.contains_key("x-accel-redirect"), "{path}");
    }
}

/// What came of a call to `/api/mcp`.
#[derive(Debug, PartialEq)]
enum Said {
    ByNext,
    /// The status, and the `result` or the `error`.
    Here((u16, Value)),
}

async fn call(on: &Router, letter: Option<&str>, tool: &str, arguments: Value) -> Said {
    call_at("/api/mcp", on, letter, tool, arguments).await
}

async fn call_at(
    path: &str,
    on: &Router,
    letter: Option<&str>,
    tool: &str,
    arguments: Value,
) -> Said {
    let params = json!({ "name": tool, "arguments": arguments });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
    let mut request = Request::post(path).header("content-type", "application/json");
    // The documents are not for those who come past the edge.
    if path == "/api/mcp/docs" {
        request = request.header("x-eno-edge", "edge");
    }
    let credential = letter.map(|letter| format!("Bearer {}", key(letter)));
    let answer = send(
        on,
        request,
        credential.as_deref(),
        Body::from(body.to_string()),
    )
    .await;
    if answer.headers.contains_key("x-accel-redirect") {
        assert_eq!((answer.status, answer.body.as_str()), (200, ""), "{tool}");
        return Said::ByNext;
    }
    let said: Value = serde_json::from_str(&answer.body).unwrap_or_else(|_| {
        let (status, body) = (answer.status, &answer.body);
        panic!("{path} {letter:?} {tool}: {status} {body}")
    });
    let part = said.get("result").or(said.get("error")).cloned();
    Said::Here((answer.status, part.expect("a result or an error")))
}

/// How many rows were written since the start, by table. A quiet connection tells what it wrote up to ten seconds later.
async fn written() -> Vec<(String, i64)> {
    let mut owner = common::owner().await;
    tokio::time::sleep(Duration::from_secs(11)).await;
    let sql = r#"SELECT relname::text, n_tup_ins + n_tup_upd + n_tup_del FROM pg_stat_user_tables
                  WHERE schemaname = 'public' ORDER BY 1"#;
    sqlx::query_as(sql)
        .fetch_all(&mut owner)
        .await
        .expect("counts")
}

/// `/api/mcp` with a key, without one, and what goes to Next.
async fn the_tools_of_an_agent(on: &Router) {
    let before = written().await;
    let found = |said: Said| match said {
        Said::Here((200, result)) => {
            assert_ne!(result["isError"], true, "{result}");
            result["structuredContent"].clone()
        }
        other => panic!("{other:?}"),
    };
    // Strangers search what is public.
    let query = json!({ "q": "thing", "limit": 20 });
    let public = found(call(on, None, "search_listings", query).await);
    let shown = public.to_string();
    assert!(shown.contains("alpha thing"), "{shown}");
    assert!(shown.contains("beta thing"), "{shown}");
    assert!(!shown.contains("withheld"), "{shown}");
    assert!(!shown.contains("gamma"), "{shown}");
    for (id, there) in [
        ("part-alpha-one", true),
        ("part-alpha-held", false),
        ("part-alpha-gone", false),
        ("part-gamma-one", false),
    ] {
        let said = call(on, None, "get_listing_details", json!({ "id": id })).await;
        let Said::Here((200, result)) = said else {
            panic!("{said:?}")
        };
        assert_eq!(result["isError"] != true, there, "{id}: {result}");
    }
    // A shop reads itself, and nothing of the other.
    for (tool, arguments) in [
        ("get_shop", json!({})),
        ("list_listings", json!({})),
        ("get_listing", json!({ "id": "part-alpha-one" })),
        ("analytics_listings", json!({})),
        ("list_webhooks", json!({})),
    ] {
        let mine = found(call(on, Some("a"), tool, arguments).await).to_string();
        assert!(mine.contains("alpha"), "{tool}: {mine}");
        assert!(!mine.contains("beta"), "{tool}: {mine}");
        assert!(!mine.contains(NEVER), "{tool}: {mine}");
    }
    let summary = found(call(on, Some("a"), "analytics_summary", json!({})).await);
    assert_eq!(summary["summary"]["held"], 1);
    for id in ["part-beta-one", "part-alpha-gone"] {
        let said = call(on, Some("a"), "get_listing", json!({ "id": id })).await;
        let Said::Here((200, result)) = said else {
            panic!("{said:?}")
        };
        assert_eq!(result["isError"], true, "{id}: {result}");
    }
    for tool in ["get_shop", "create_listing", "list_ads", "get_conversation"] {
        let Said::Here((status, _)) = call(on, None, tool, json!({})).await else {
            panic!("{tool}")
        };
        assert_eq!(status, 401, "{tool}");
        let nobody = call(on, Some("z"), tool, json!({})).await;
        // A tool of Next's is Next's to refuse as well.
        let ours = tool == "get_shop";
        assert_eq!(nobody != Said::ByNext, ours, "{tool}: {nobody:?}");
    }
    for tool in [
        "update_shop",
        "create_listing",
        "delete_listing",
        "register_webhook",
        "list_ads",
        "list_conversations",
        "send_message",
        "search_docs",
        "no_such_tool",
    ] {
        let said = call(on, Some("a"), tool, json!({})).await;
        assert_eq!(said, Said::ByNext, "{tool}");
    }
    for tool in ["search_docs", "get_doc"] {
        let said = call(on, None, tool, json!({ "query": "x" })).await;
        assert_eq!(said, Said::ByNext, "{tool}");
    }
    // The addresses beside it: the same shop, the same tools handed on, and other names that nobody knows there.
    for path in ["/api/mcp/chatgpt", "/api/mcp/ads"] {
        let mine = found(call_at(path, on, Some("a"), "get_shop", json!({})).await).to_string();
        assert!(
            mine.contains("alpha") && !mine.contains("beta"),
            "{path}: {mine}"
        );
        let query = json!({ "q": "thing", "limit": 20 });
        let public = found(call_at(path, on, None, "search_listings", query).await).to_string();
        assert!(
            public.contains("alpha thing") && !public.contains("gamma"),
            "{path}: {public}"
        );
        for tool in ["create_listing", "send_message", "list_ads", "get_ad_offer"] {
            let said = call_at(path, on, Some("a"), tool, json!({})).await;
            assert_eq!(said, Said::ByNext, "{path} {tool}");
        }
        for letter in [None, Some("a")] {
            let said = call_at(path, on, letter, "search_docs", json!({ "query": "x" })).await;
            assert_eq!(
                said == Said::ByNext,
                path.ends_with("chatgpt"),
                "{path}: {said:?}"
            );
        }
        let Said::Here((status, _)) = call_at(path, on, None, "get_shop", json!({})).await else {
            panic!("{path}")
        };
        assert_eq!(status, 401, "{path}");
    }
    let said = call_at(
        "/api/mcp/docs",
        on,
        None,
        "search_docs",
        json!({ "query": "x" }),
    )
    .await;
    assert_eq!(said, Said::ByNext);
    let after = written().await;
    let changed: Vec<&str> = before
        .iter()
        .zip(&after)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    // The last use of the key, and the limiter's rows.
    assert_eq!(changed, ["ApiKey", "rl_window"]);
}

async fn a_missing_scope(on: &Router) {
    run(
        [
            r#"UPDATE "ApiKey" SET scopes = 'messages:read' WHERE id = 'part-alpha-key'"#
                .to_owned(),
        ],
    )
    .await;
    for (path, scope) in PATHS {
        let answer = by(on, path, "a").await;
        assert_eq!(answer.status, 403, "{path}");
        assert!(answer.body.contains(scope), "{path}: {}", answer.body);
    }
    run([format!(
        r#"UPDATE "ApiKey" SET scopes = '{ALL_SCOPES}' WHERE id = 'part-alpha-key'"#
    )])
    .await;
}

/// The one thing that is saved, and only on the key that was used.
async fn the_last_use_is_noted(on: &Router) {
    tokio::time::sleep(Duration::from_millis(500)).await;
    run([r#"UPDATE "ApiKey" SET "lastUsedAt" = NULL WHERE id LIKE 'part-%'"#.to_owned()]).await;
    by(on, "/api/v1/shop", "A").await;
    by(on, "/api/v1/shop", "a").await;
    let mut owner = common::owner().await;
    let mut used: Vec<String> = Vec::new();
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        used = sqlx::query_scalar(
            r#"SELECT id FROM "ApiKey" WHERE id LIKE 'part-%' AND "lastUsedAt" > (now() AT TIME ZONE 'UTC') - interval '1 minute'
                 AND "lastUsedAt" <= now() AT TIME ZONE 'UTC'"#,
        )
        .fetch_all(&mut owner)
        .await
        .expect("used");
        if !used.is_empty() {
            break;
        }
    }
    assert_eq!(used, ["part-alpha-key"]);
}

async fn all(on: &Router) -> Vec<Answer> {
    let mut all = Vec::new();
    for (path, _) in PATHS {
        all.push(steady(by(on, path, "a").await));
    }
    all
}

/// Without any one right that only these reads need, an answer is another one.
async fn each_right_is_needed(on: &Router) {
    let mut owner = common::owner().await;
    let whole = all(on).await;
    assert_eq!(whole, all(on).await, "the answers do not hold still");
    for right in [
        "api_key_caller(text)",
        "shop_of_key(text)",
        "webhooks_of_key(text)",
        "ListingDailyStat",
    ] {
        let right = if right.contains('(') {
            format!("EXECUTE ON FUNCTION public.{right}")
        } else {
            format!(r#"SELECT ("listingId", day, views, leads) ON public."{right}""#)
        };
        let taken = format!("REVOKE {right} FROM eno_rust");
        owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
        let without = all(on).await;
        let back = format!("GRANT {right} TO eno_rust");
        owner.execute(AssertSqlSafe(back)).await.expect("grant");
        assert_ne!(whole, without, "{right} is not needed");
        assert!(without.iter().any(|answer| answer.status >= 500), "{right}");
    }
    assert_eq!(whole, all(on).await, "the rights did not come back");
}

/// The functions and tables asked past the service, with its own login.
async fn what_the_login_itself_may_ask() {
    let login = PgConnection::connect(&common::url("eno_rust"));
    let mut db = login.await.expect("login");
    for (closed, why) in [
        (r#"SELECT count(id) FROM "ApiKey""#, "the keys"),
        (r#"UPDATE "ApiKey" SET "lastUsedAt" = now()"#, "the keys"),
        (
            r#"SELECT count(url) FROM "WebhookEndpoint""#,
            "the webhooks",
        ),
        (r#"SELECT count(phone) FROM "Seller""#, "the numbers"),
        // The feed shows ads that run (own_ads.rs names each column), and not which shop or key booked them or how often they were seen.
        (r#"SELECT count("sellerId") FROM "ListingAd""#, "whose ads"),
        (
            r#"SELECT count("bookedByKeyId") FROM "ListingAd""#,
            "the keys of ads",
        ),
        (
            r#"SELECT count(impressions) FROM "ListingAd""#,
            "the counts of ads",
        ),
        (r#"SELECT count("adId") FROM "AdStat""#, "their figures"),
    ] {
        let refused = sqlx::query(closed).execute(&mut db).await.expect_err(why);
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("42501"), "{why}");
    }
    // A revoked key opens nothing by its id either.
    for (key, shops) in [
        ("part-alpha-key", 1_i64),
        ("part-alpha-old", 0),
        ("part-alpha", 0),
    ] {
        for function in ["shop_of_key", "webhooks_of_key"] {
            let sql = format!("SELECT count(*) FROM public.{function}($1)");
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind(key)
                .fetch_one(&mut db)
                .await
                .expect(function);
            assert_eq!(found, shops, "{function} {key}");
        }
        for (function, rows) in [("ad_of_key", 1), ("ad_hours_of_key", 2)] {
            let sql = format!("SELECT count(*) FROM public.{function}($1, 'part-alpha-ad')");
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind(key)
                .fetch_one(&mut db)
                .await
                .expect(function);
            assert_eq!(found, shops * rows, "{function} {key}");
        }
    }
    // A key without the scope of the figures, whatever the service says.
    for (scopes, rows) in [("listings:read analytics:readx", 0_i64), (ALL_SCOPES, 1)] {
        run([format!(
            r#"UPDATE "ApiKey" SET scopes = '{scopes}' WHERE id = 'part-alpha-key'"#
        )])
        .await;
        for (function, each) in [("ad_of_key", 1), ("ad_hours_of_key", 2)] {
            let sql = format!(
                "SELECT count(*) FROM public.{function}('part-alpha-key', 'part-alpha-ad')"
            );
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_one(&mut db)
                .await
                .expect(function);
            assert_eq!(found, rows * each, "{function} {scopes}");
        }
    }
}
