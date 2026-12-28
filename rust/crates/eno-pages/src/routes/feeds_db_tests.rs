//! The five routes on the rows the TypeScript routes read, answer for answer (`w/area-feeds-1/oracle/x.ts`).

use std::{io::Read, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
    response::Response,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use flate2::read::GzDecoder;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use tower::ServiceExt;

use crate::{
    chatgpt_feed_body::{BodyCache, FeedSettings},
    routes::{
        feeds_chatgpt, feeds_chatgpt_jsonl_gz, feeds_facebook_catalog, feeds_facebook_rentals,
        feeds_google_shopping,
    },
};

fn database() -> String {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    url
}

fn router(db: Db, desk: &str, values: &[(&str, &str)]) -> Router {
    let edition = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(desk.to_owned()),
        _ => None,
    });
    let settings = FeedSettings::new(Some(edition.unwrap()), Arc::<BodyCache>::default());
    let values = values
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(values)),
    };
    feeds_chatgpt::router(settings.clone())
        .merge(feeds_chatgpt_jsonl_gz::router(settings.clone()))
        .merge(feeds_facebook_catalog::router(settings.clone()))
        .merge(feeds_facebook_rentals::router(settings.clone()))
        .merge(feeds_google_shopping::router(settings))
        .with_state(cx)
}

const SETTINGS: [(&str, &str); 2] = [
    ("NEXT_PUBLIC_APP_URL", "https://shop.example.test"),
    ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9"),
];

async fn ask(router: &Router, uri: &str, authorization: Option<&str>) -> Response {
    let mut request = Request::builder().uri(uri);
    if let Some(value) = authorization {
        request = request.header("authorization", value);
    }
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap()
}

async fn text(response: Response) -> String {
    let gz = response
        .headers()
        .get("content-type")
        .is_some_and(|v| v == "application/gzip");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    if !gz {
        return String::from_utf8(bytes.to_vec()).unwrap();
    }
    let mut text = String::new();
    GzDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Writes the rows on a connection of its own: the service's pool refuses a write outside a transaction.
async fn run(db: &mut PgConnection, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_of_typescript() {
    let config = DbConfig::new(&database()).unwrap();
    let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
    let mut writer = PgConnection::connect(&database()).await.unwrap();
    for table in ["Listing", "Brand", "Seller", "Profile", "Category"] {
        run(&mut writer, &format!(r#"DELETE FROM "{table}""#)).await;
    }
    // A statement a case: a text may hold line ends of its own.
    for line in include_str!("../../tests/fixtures/area-feeds-1-seed.jsonl").lines() {
        run(&mut writer, &serde_json::from_str::<String>(line).unwrap()).await;
    }

    let cases = concat!(
        include_str!("../../tests/fixtures/area-feeds-1-routes-1.jsonl"),
        include_str!("../../tests/fixtures/area-feeds-1-routes-2.jsonl"),
    );
    let mut count = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let path = case["path"].as_str().unwrap();
        // A router of its own for each, so that no body is kept from one address to the next.
        let router = router(db.clone(), "desk@example.test", &SETTINGS);
        let answer = ask(&router, path, None).await;
        assert_eq!(
            u64::from(answer.status().as_u16()),
            case["status"],
            "{path}"
        );
        let want = case["headers"].as_object().unwrap();
        for (name, value) in want {
            let got = answer.headers().get(name).map(|v| v.to_str().unwrap());
            assert_eq!(got, value.as_str(), "{path} {name}");
        }
        for name in answer.headers().keys() {
            let known = name == "content-length" || want.contains_key(name.as_str());
            assert!(known, "{path} sends {name}");
        }
        assert_eq!(text(answer).await, case["body"].as_str().unwrap(), "{path}");
        count += 1;
    }
    println!("route cases: {count}");
    assert!(count >= 7, "{count}");

    // Rows that TypeScript fails on.
    for line in include_str!("../../tests/fixtures/area-feeds-1-broken.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        run(&mut writer, case["insert"].as_str().unwrap()).await;
        let router = router(db.clone(), "desk@example.test", &SETTINGS);
        for (at, name) in ["google-shopping", "facebook-catalog"].iter().enumerate() {
            let answer = ask(&router, &format!("/api/feeds/{name}"), None).await;
            let kind = &case["kind"];
            assert_eq!(
                u64::from(answer.status().as_u16()),
                case["status"][at],
                "{kind} {name}"
            );
            if answer.status() == 500 {
                assert_eq!(answer.headers()["content-type"], JSON_CONTENT_TYPE);
                assert_eq!(text(answer).await, r#"{"error":"Internal Server Error"}"#);
            }
        }
        run(&mut writer, r#"DELETE FROM "Listing" WHERE id = 'BAD'"#).await;
    }

    // No desk resolves: every feed fails, none goes out unscoped.
    let lost = router(db.clone(), "nobody@example.test", &SETTINGS);
    for name in [
        "google-shopping",
        "facebook-catalog",
        "facebook-rentals",
        "chatgpt",
        "chatgpt.jsonl.gz",
    ] {
        let answer = ask(&lost, &format!("/api/feeds/{name}"), None).await;
        assert_eq!(answer.status(), 500, "{name}");
    }

    // The failure is not kept: the same server answers once the desk is there. Then its body stays for the hour.
    for sql in [
        r#"INSERT INTO "Profile" ("id","email","unsubscribeToken","updatedAt") VALUES ('00000000-0000-4000-8000-0000000000f1','nobody@example.test','t-f1','2026-01-01')"#,
        r#"INSERT INTO "Seller" ("id","name","ownerId") VALUES ('desk-late','Late desk','00000000-0000-4000-8000-0000000000f1')"#,
    ] {
        run(&mut writer, sql).await;
    }
    let answer = ask(&lost, "/api/feeds/chatgpt", None).await;
    assert_eq!(answer.status(), 200);
    let first = text(answer).await;
    let gone = r#"UPDATE "Listing" SET status = 'gone' WHERE status = 'active'"#;
    run(&mut writer, gone).await;
    for name in ["chatgpt", "chatgpt.jsonl.gz"] {
        let answer = ask(&lost, &format!("/api/feeds/{name}"), None).await;
        assert_eq!(text(answer).await, first, "{name}");
    }
    let fresh = router(db.clone(), "nobody@example.test", &SETTINGS);
    let answer = ask(&fresh, "/api/feeds/chatgpt", None).await;
    assert_eq!(answer.status(), 503);
    let back = r#"UPDATE "Listing" SET status = 'active' WHERE status = 'gone'"#;
    run(&mut writer, back).await;
    run(
        &mut writer,
        r#"DELETE FROM "Seller" WHERE id = 'desk-late'"#,
    )
    .await;

    // The three feeds behind the password, before anything is read; ChatGPT's stay open.
    let mut values = SETTINGS.to_vec();
    values.extend([("FEED_USER", "u"), ("FEED_PASSWORD", "p w")]);
    let shut = router(db.clone(), "nobody@example.test", &values);
    for name in ["google-shopping", "facebook-catalog", "facebook-rentals"] {
        let answer = ask(&shut, &format!("/api/feeds/{name}"), None).await;
        assert_eq!(answer.status(), 401, "{name}");
        let uri = format!("/api/feeds/{name}?key=p+w");
        assert_eq!(ask(&shut, &uri, None).await.status(), 500, "{name}");
    }
    let open = router(db, "desk@example.test", &values);
    assert_eq!(ask(&open, "/api/feeds/chatgpt", None).await.status(), 200);
    let answer = ask(&open, "/api/feeds/facebook-rentals", Some("Basic dTpwIHc=")).await;
    assert_eq!(answer.status(), 200);
}
