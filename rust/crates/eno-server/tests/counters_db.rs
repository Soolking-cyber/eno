//! The counters as the server mounts them, behind the guard, with the service's own login and its rights: what each one writes, and that it
//! can. `COUNTERS_DB` is the address of a throwaway database, as its owner; the login `eno_rust` must have scripts/db-gate/grants.toml.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderName, HeaderValue, Request, StatusCode, header},
    response::Response,
};
use eno_guard::Guard;
use eno_server::{app, database, pilot, settings};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const ME: &str = "11111111-1111-4111-8111-111111111111";
const STAFF: &str = "22222222-2222-4222-8222-222222222222";
const DESK: &str = "33333333-3333-4333-8333-333333333333";
const CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

fn throwaway() -> String {
    let url = std::env::var("COUNTERS_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    url
}

/// Says yes to every token, as the auth server does to one it knows.
async fn auth_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut asked = [0; 16 * 1024];
                let _ = stream.read(&mut asked).await;
                let body = json!({ "id": ME, "aud": "authenticated", "email": "a@example.com" });
                let body = body.to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes()).await;
            });
        }
    });
    url
}

/// A token of the kind that this service lets the auth server judge.
fn token(id: &str, email: &str) -> String {
    let part = |value: Value| js_compat::base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256", "typ": "JWT" }));
    let body = part(json!({ "sub": id, "email": email, "exp": 4_102_444_800_u64 }));
    format!("Bearer {head}.{body}.{}", part(json!("signed")))
}

async fn server(owner: &str) -> Router {
    let auth = auth_server().await;
    let db = owner.replacen("postgres@", "eno_rust@", 1);
    let env = move |name: &str| {
        let value = match name {
            "EDGE_SECRET" => "edge",
            "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
            "ENO_RS_DATABASE_URL" => &db,
            "ENO_RS_FAKE_SERVICES" | "ENO_NEXT_URL" => "http://127.0.0.1:1",
            "ENO_RS_COUNT_BEACONS" => "true",
            "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
            "ADMIN_EMAILS" => "staff@example.com",
            "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => "desk@example.com",
            "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "NEXT_PUBLIC_SUPABASE_URL" => &auth,
            "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "public",
            "OUTCOME_SESSIONS" | "RENTAL_JOURNEY_EVENTS" => "1",
            _ => return None,
        };
        Some(value.to_owned())
    };
    let guard = Guard::new(settings(&env).unwrap()).unwrap();
    app(guard, pilot(&env).unwrap(), database(&env).unwrap()).unwrap()
}

async fn post(app: &Router, path: &str, more: &[(&str, &str)], body: Value) -> Response {
    let body = body.to_string();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let consent = format!(
        "eno-consent-v2=v2.111.{}.abcdefghijklmnop",
        now.unwrap().as_secs()
    );
    let mut request = Request::post(path)
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", "203.0.113.7")
        .header("origin", "https://eno.vn")
        .header("user-agent", CHROME)
        .header("content-type", "application/json")
        .header("content-length", body.len())
        .header("cookie", consent);
    let headers = request.headers_mut().unwrap();
    for (name, value) in more {
        headers.insert(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    let request = request.body(Body::from(body)).unwrap();
    app.clone().oneshot(request).await.unwrap()
}

async fn number(owner: &mut PgConnection, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(owner).await.unwrap()
}

/// A shop with one listing, its owner, a staff member, and the desk that no listing query may show.
async fn seed(owner: &mut PgConnection) {
    let person = |id: &str, email: &str| {
        format!(
            r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES ('{id}', '{email}', '{id}', now());"#
        )
    };
    let shop = |id: &str, owner: &str| {
        format!(r#"INSERT INTO "Seller" (id, "ownerId", name) VALUES ('{id}', '{owner}', '{id}');"#)
    };
    let listing = |id: &str, seller: &str| {
        format!(
            r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", verified, status, "updatedAt")
               VALUES ('{id}', 't', 'd', 5, '', '', '[]', 'cat', '{seller}', true, 'active', now());"#
        )
    };
    let all = [
        person(ME, "me@example.com"),
        person(STAFF, "staff@example.com"),
        person(DESK, "desk@example.com"),
        // Eno's own address is no member; somebody without an address is one.
        person("44444444-4444-4444-8444-444444444444", "support@eno.vn"),
        person("55555555-5555-4555-8555-555555555555", ""),
        r#"UPDATE "Profile" SET email = NULL WHERE email = '';"#.to_owned(),
        shop("shop", ME),
        shop("desk", DESK),
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('cat', 'c', 'c', 'c', '', ''), ('teach', 't', 't', 'teachers', '', '');"#.to_owned(),
        listing("mine", "shop"),
        listing("hidden", "desk"),
    ];
    let clean = r#"TRUNCATE "Profile", "Seller", "Listing", "Category", outcome_session, rum_daily, page_visits, site_presence, site_visit_day, site_visit_total, kv_store, rl_window CASCADE;"#;
    sqlx::raw_sql(AssertSqlSafe(clean.to_owned() + &all.concat()))
        .execute(owner)
        .await
        .unwrap();
}

async fn site_stats(app: &Router, more: &[(&str, &str)]) -> Value {
    let answer = post(app, "/api/site-stats", more, json!(null)).await;
    assert_eq!(answer.status(), StatusCode::OK);
    let body = to_bytes(answer.into_body(), 4096).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a throwaway database"]
async fn each_counter_writes_its_rows_with_the_rights_of_the_service() {
    let url = throwaway();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    seed(&mut owner).await;
    let app = server(&url).await;

    let answer = post(
        &app,
        "/api/csp-report",
        &[],
        json!({ "csp-report": { "blocked-uri": "https://c.clarity.ms/c.gif" } }),
    )
    .await;
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    let limited = "SELECT count(*) FROM rl_window WHERE name = 'csp-report'";
    assert_eq!(number(&mut owner, limited).await, 1);

    let shown = json!({ "e": "shown", "c": "browser.phone.vi" });
    post(&app, "/api/signup-prompt", &[], shown).await;
    let counted = "SELECT count(*) FROM kv_store WHERE key LIKE 'signup-prompt:%:marketplace:shown:browser.phone.vi' AND value = '1'";
    assert_eq!(number(&mut owner, counted).await, 1);

    // Three people with an address and one without, and one shop: the desk's own never counts. The second visit of a day adds nothing.
    let expected = json!({ "visits": 1, "now": 1, "members": 4, "sellers": 1 });
    assert_eq!(site_stats(&app, &[]).await, expected);
    assert_eq!(site_stats(&app, &[]).await, expected);
    let staff = [("x-eno-count", "0"), ("cf-connecting-ip", "203.0.113.8")];
    assert_eq!(site_stats(&app, &staff).await, expected);

    let sid = "counters-session-0001";
    let path = "/api/track/outcome";
    let landing = json!({ "op": "landing", "sid": sid, "path": "/", "lang": "vi" });
    let staff = token(STAFF, "staff@example.com");
    let me = token(ME, "me@example.com");
    let sessions = "SELECT count(*) FROM outcome_session";
    post(&app, path, &[("authorization", &staff)], landing.clone()).await;
    assert_eq!(number(&mut owner, sessions).await, 0);
    post(&app, path, &[], landing).await;
    assert_eq!(number(&mut owner, sessions).await, 1);
    let action =
        |kind: &str| json!({ "op": "action", "sid": sid, "kind": kind, "listingId": "mine" });
    let actions = "SELECT count(*) FROM outcome_action";
    // Nobody, and somebody without a chat about it.
    post(&app, path, &[], action("listing")).await;
    post(&app, path, &[("authorization", &me)], action("contact")).await;
    assert_eq!(number(&mut owner, actions).await, 0);
    post(&app, path, &[("authorization", &me)], action("listing")).await;
    assert_eq!(number(&mut owner, actions).await, 1);
    let event = json!({ "sid": sid, "kind": "empty_result" });
    post(&app, "/api/track/rental-journey", &[], event).await;
    let events = "SELECT count(*) FROM rental_journey_event";
    assert_eq!(number(&mut owner, events).await, 1);
    let revoke = json!({ "op": "revoke", "sid": "somebody-else-0000001" });
    // The owner's withdrawal takes the sessions of their own listings, whatever session it comes from.
    post(&app, path, &[("authorization", &me)], revoke).await;
    for table in [sessions, actions, events] {
        assert_eq!(number(&mut owner, table).await, 0, "{table}");
    }

    // The price of the listing for Meta: a refused read would look like a listing that is gone.
    let mut login = PgConnection::connect(&url.replacen("postgres@", "eno_rust@", 1))
        .await
        .unwrap();
    let price = r#"SELECT price FROM "Listing" WHERE id = 'mine' AND currency <> '' AND verified AND status = 'active'"#;
    let price: f64 = sqlx::query_scalar(price)
        .fetch_one(&mut login)
        .await
        .unwrap();
    assert!((price - 5.0).abs() < f64::EPSILON);
    let secret = r#"SELECT phone FROM "Profile""#;
    assert!(sqlx::query(secret).execute(&mut login).await.is_err());
}

/// Page views and page speed wait in memory for up to 30 seconds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a throwaway database"]
async fn what_waits_in_memory_reaches_its_table() {
    let url = throwaway();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("TRUNCATE page_visits, rum_daily")
        .execute(&mut owner)
        .await
        .unwrap();
    let app = server(&url).await;
    let staff = token(STAFF, "staff@example.com");
    let staff = [(header::AUTHORIZATION.as_str(), staff.as_str())];
    let page = json!({ "p": "/zz-counters-test" });
    let speed = json!({ "v": 1, "r": "other", "c": "pwa.desktop.vi", "n": [["other", 19_999]] });
    for more in [&staff[..], &[]] {
        post(&app, "/api/page-visits", more, page.clone()).await;
        post(&app, "/api/page-speed", more, speed.clone()).await;
    }
    tokio::time::sleep(Duration::from_secs(33)).await;
    let visits =
        "SELECT coalesce(sum(n), 0)::bigint FROM page_visits WHERE page = '/zz-counters-test'";
    assert_eq!(number(&mut owner, visits).await, 1);
    let views = "SELECT coalesce(sum(n), 0)::bigint FROM rum_daily WHERE family = 'nav' AND dims = 'other|pwa.desktop.vi' AND edition = 'marketplace'";
    assert_eq!(number(&mut owner, views).await, 1);
}
