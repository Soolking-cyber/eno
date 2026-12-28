//! The route with the answers of TypeScript: `w/area-home-1/oracle/params.ts` (what reaches the readers) and `cards.ts` (the whole GET on
//! the rows of `area-home-1-seed.sql`).
#![allow(clippy::unwrap_used)]

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::Request,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::{Verdict, as_next_sends};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

struct Limiter {
    allowed: bool,
    asked: AtomicUsize,
}

impl Limiter {
    fn new(allowed: bool) -> Self {
        Self {
            allowed,
            asked: AtomicUsize::new(0),
        }
    }
}

impl RateLimiter for Limiter {
    async fn check(&self, limit: &Limit, key: &str) -> Verdict {
        assert_eq!((*limit, key), (LIMIT, "1.2.3.4"));
        self.asked.fetch_add(1, Ordering::SeqCst);
        Verdict {
            allowed: self.allowed,
            reset_sec: 42,
        }
    }
}

async fn parts(response: Response) -> (u16, Vec<(String, String)>, String) {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()))
        .collect();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

fn header_of<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn ids_and_language_are_read_as_typescript_reads_them() {
    let limiter = Limiter::new(true);
    // The whole recording in `HOME_CARDS_PARAMS` (`oracle/full/params.jsonl.gz`, unpacked), else the kept part.
    let lines = std::env::var("HOME_CARDS_PARAMS").map_or_else(
        |_| include_str!("../../tests/fixtures/area-home-1-params.jsonl").to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut calls = 0;
    for line in lines.lines() {
        let (query, status, ids, lang): (String, u16, Vec<String>, Option<String>) =
            serde_json::from_str(line).unwrap();
        let got = Mutex::new((Vec::new(), None));
        let response = serve(&limiter, "1.2.3.4", Some(&query), |ids, lang| {
            *got.lock().unwrap() = (ids, lang.map(str::to_owned));
            async { Ok(Vec::new()) }
        })
        .await;
        assert_eq!(response.status().as_u16(), status, "{query}");
        assert_eq!(got.into_inner().unwrap(), (ids, lang), "{query}");
        calls += 1;
    }
    println!("{calls} queries");
    assert!(calls > 200, "{calls}");
    assert_eq!(limiter.asked.load(Ordering::SeqCst), calls);
}

#[tokio::test]
async fn the_limit_comes_first_and_a_failed_read_says_nothing() {
    let refused = serve(
        &Limiter::new(false),
        "1.2.3.4",
        Some("rail=x"),
        |_, _| async { Err("read".to_owned()) },
    )
    .await;
    let (status, headers, body) = parts(refused).await;
    assert_eq!(status, 429);
    assert_eq!(body, r#"{"error":"rate_limited","retryAfterSeconds":42}"#);
    assert_eq!(header_of(&headers, "retry-after"), Some("42"));
    assert_eq!(header_of(&headers, "cache-control"), None);

    let failed = serve(
        &Limiter::new(true),
        "1.2.3.4",
        Some("rail=businesses&ids=a"),
        |_, _| async { Err("secret cause".to_owned()) },
    )
    .await;
    let (status, headers, body) = parts(failed).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
    assert_eq!(header_of(&headers, "cache-control"), None);

    let none = serve(&Limiter::new(true), "1.2.3.4", None, |_, _| async {
        Ok(vec![json!({})])
    })
    .await;
    assert_eq!(none.status().as_u16(), 400);
}

/// Without ids not even the edition is read: this database has nobody behind it, and the settings are empty.
#[tokio::test]
async fn no_ids_read_nothing() {
    let url = "postgresql://nobody@127.0.0.1:5571/nothing";
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let scope = OnceLock::new();
    let got = cards(&db, &Config::default(), &scope, Vec::new(), Some("ko")).await;
    assert_eq!(got, Ok(Vec::new()));
    assert!(scope.get().is_none());
}

/// `HOME_CARDS_DB="$(fleetdb area-home-1)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_are_those_of_typescript() {
    let url = std::env::var("HOME_CARDS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db_config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&db_config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../../tests/fixtures/area-home-1-seed.sql");
    let modes = [
        (
            "normal",
            include_str!("../../tests/fixtures/area-home-1-normal.jsonl"),
        ),
        (
            "allow",
            include_str!("../../tests/fixtures/area-home-1-allow.jsonl"),
        ),
        (
            "no-desk",
            include_str!("../../tests/fixtures/area-home-1-no-desk.jsonl"),
        ),
        (
            "no-teachers",
            include_str!("../../tests/fixtures/area-home-1-no-teachers.jsonl"),
        ),
    ];
    for (mode, lines) in modes {
        sqlx::raw_sql(AssertSqlSafe(seed))
            .execute(&mut admin)
            .await
            .unwrap();
        if mode == "no-teachers" {
            let gone = r#"DELETE FROM "Listing" WHERE "categoryId" = 'cte' AND id <> 'teacher';
                UPDATE "Category" SET slug = 'gone' WHERE id = 'cte'"#;
            sqlx::raw_sql(gone).execute(&mut admin).await.unwrap();
        }
        let desk = if mode == "no-desk" {
            "nobody@example.test"
        } else {
            "desk@example.test"
        };
        let mut settings = vec![
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", desk),
        ];
        if mode == "allow" {
            settings.push(("MARKETPLACE_ALLOWED_OWNER_EMAILS", "biz@example.test"));
        }
        let settings = Config::new(
            settings
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned())),
        );
        let scope = OnceLock::new();
        for (at, line) in lines.lines().enumerate() {
            let line: Value = serde_json::from_str(line).unwrap();
            let query = line[0].as_str().unwrap();
            let ip = format!("10.1.{}.{at}", mode.len());
            let response = serve(&db, &ip, Some(query), |ids, lang| {
                cards(&db, &settings, &scope, ids, lang)
            })
            .await;
            let (status, headers, body) = parts(response).await;
            let said = format!("{mode} {query} {body}");
            assert_eq!(u64::from(status), line[1].as_u64().unwrap(), "{said}");
            for name in ["cache-control", "content-type"] {
                assert_eq!(header_of(&headers, name), line[2][name].as_str(), "{said}");
            }
            if let Some(whole) = line[4].as_str() {
                assert_eq!(body, whole, "{mode} {query}");
            }
            let hash: String = Sha256::digest(&body)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(hash, line[3].as_str().unwrap(), "{said}");
        }
    }

    // One budget with TypeScript: 300 counted by its own SQL function, the next one is refused, a bad ask too.
    sqlx::raw_sql(
        "SELECT rl_check('home-cards', '10.9.9.9', 300, 60) FROM generate_series(1, 300)",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let refused = serve(&db, "10.9.9.9", Some("rail=x"), |_, _| async {
        Ok(Vec::new())
    })
    .await;
    assert_eq!(refused.status().as_u16(), 429);
}

/// The router as the service mounts it. Nobody listens at the database's address: the limiter lets through, and no ids read nothing.
#[tokio::test]
async fn the_methods_are_those_of_next() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let cx = Cx {
        db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    let router = as_next_sends(routes()).with_state(cx);
    for (method, query, status) in [
        ("GET", "rail=businesses&ids=", 200),
        ("HEAD", "rail=businesses&ids=", 200),
        ("GET", "rail=x", 400),
        // The edition is not configured here.
        ("GET", "rail=businesses&ids=a", 500),
        ("OPTIONS", "", 204),
        ("POST", "", 405),
        ("DELETE", "", 405),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/home/cards?{query}"))
            .extension(ClientIp("1.2.3.4".into()))
            .body(Body::empty())
            .unwrap();
        let answer = Handler::call(any_service(router.clone()), request, ()).await;
        let (got, headers, body) = parts(answer).await;
        assert_eq!(got, status, "{method} {query} {body}");
        if method == "GET" && status == 200 {
            assert_eq!(body, r#"{"cards":[]}"#);
            assert_eq!(header_of(&headers, "cache-control"), Some(CACHE));
        }
    }
}
