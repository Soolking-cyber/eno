//! Every sitemap as the server mounts it, behind the guard, with the service's own login and its rights: that each one answers, and what
//! asking for all of them at once costs the database. What they hold is compared with TypeScript in eno-pages.
//! `SITEMAPS_DB` is the address of a throwaway database, as its owner; the login (`eno_rust`, or `SITEMAPS_LOGIN`) must have
//! scripts/db-gate/grants.toml, and the functions of scripts/rust-login-reads.sql must be there.
#![allow(clippy::unwrap_used)]

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use eno_guard::Guard;
use eno_server::{app, database, pilot, settings};
use sqlx::{Connection, PgConnection};
use tokio::task::JoinSet;
use tower::ServiceExt;

/// Enough rows that builds beside each other would be seen.
const SEED: &str = r#"
TRUNCATE "Profile", "Seller", "Category", "Listing", "Handle", "ForumPost", "PriceChange", "School", "SchoolAward", "SchoolAwardYear", "Translation" CASCADE;
INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt")
  VALUES ('00000000-0000-4000-8000-000000000001', 'desk@example.test', 't0', '2026-01-01');
INSERT INTO "Seller" (id, name, "ownerId") VALUES ('desk', 'n', '00000000-0000-4000-8000-000000000001'), ('a', 'n', NULL);
INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
  VALUES ('ce', 'n', 'n', 'electronics', 'i', 'c'), ('cr', 'n', 'n', 'rentals', 'i', 'c');
INSERT INTO "Listing" (id, title, description, price, "categoryId", "sellerId", "listingType", verified, status, district, city, location, images, "updatedAt")
  SELECT 'l' || g, 'Thing ' || g, repeat('word ', 60) || g, 1000 + g, CASE WHEN g % 2 = 0 THEN 'cr' ELSE 'ce' END,
         CASE WHEN g % 50 = 0 THEN 'desk' ELSE 'a' END, CASE WHEN g % 2 = 0 THEN 'rent' ELSE 'sell' END, true, 'active',
         'Quận ' || (1 + g % 12), 'Hồ Chí Minh', 'x', '[]', '2026-01-01'
    FROM generate_series(1, 5000) g;
"#;

fn server(owner: &str) -> Router {
    let login = std::env::var("SITEMAPS_LOGIN").unwrap_or_else(|_| "eno_rust".to_owned());
    let db = owner.replacen("postgres@", &format!("{login}@"), 1);
    let env = move |name: &str| {
        let value = match name {
            "EDGE_SECRET" => "edge",
            "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
            "ENO_RS_DATABASE_URL" => &db,
            "ENO_RS_FAKE_SERVICES" => "http://127.0.0.1:1",
            "HIDDEN_DESK_OWNER_EMAILS" => "desk@example.test",
            "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            _ => return None,
        };
        Some(value.to_owned())
    };
    let guard = Guard::new(settings(&env).unwrap()).unwrap();
    app(guard, pilot(&env).unwrap(), database(&env).unwrap()).unwrap()
}

async fn get(app: Router, path: String) -> (String, StatusCode, String) {
    let request = Request::builder()
        .uri(&path)
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", "203.0.113.7")
        .body(Body::empty())
        .unwrap();
    let answer = app.oneshot(request).await.unwrap();
    let status = answer.status();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (path, status, String::from_utf8(body.to_vec()).unwrap())
}

/// The most connections of the server that were busy at the same moment, until `done`.
async fn busiest(mut watcher: PgConnection, done: Arc<AtomicBool>) -> i64 {
    let mut most = 0;
    while !done.load(Ordering::SeqCst) {
        let busy: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
              WHERE datname = current_database() AND usename <> current_user AND state = 'active'",
        )
        .fetch_one(&mut watcher)
        .await
        .unwrap();
        most = most.max(busy);
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    most
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a throwaway database"]
async fn all_files_at_once_after_a_start() {
    let url = std::env::var("SITEMAPS_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(SEED).execute(&mut admin).await.unwrap();

    let app = server(&url);
    let done = Arc::new(AtomicBool::new(false));
    let watch = tokio::spawn(busiest(admin, Arc::clone(&done)));
    let folders = eno_base::lang_pinned::VI_PILOT.folders.iter();
    let mut paths: Vec<String> = folders
        .map(|folder| {
            format!(
                "/sitemaps/{}.xml",
                eno_base::lang_pinned::folder_of(*folder)
            )
        })
        .collect();
    assert!(paths.len() > 15, "{paths:?}");
    for file in ["pages", "vi", "bing-folders", "listings-0", "listings-1"] {
        paths.push(format!("/sitemaps/{file}.xml"));
    }
    paths.push("/sitemap.xml".to_owned());
    let mut asked = JoinSet::new();
    for path in &paths {
        asked.spawn(get(app.clone(), path.clone()));
    }
    let answers = asked.join_all().await;
    done.store(true, Ordering::SeqCst);

    // The one snapshot of the rents dates its page in every file that names it.
    let mut stamps = HashSet::new();
    let mut named = 0;
    for (path, status, body) in &answers {
        assert_eq!(*status, StatusCode::OK, "{path}");
        assert!(body.contains("<urlset"), "{path}");
        // No folder is hidden from Google today, and then Bing's file is empty.
        assert!(
            body.contains("<loc>") || path.ends_with("/bing-folders.xml"),
            "{path}"
        );
        assert!(
            !body.contains("/listings/l50<"),
            "{path}: a row of the desk"
        );
        for line in body
            .lines()
            .filter(|line| line.contains("/hcmc-rent-index<"))
        {
            let (_, stamp) = line.split_once("<lastmod>").unwrap();
            stamps.insert(stamp.split('<').next().unwrap().to_owned());
            named += 1;
        }
    }
    assert!(named > 15, "{named}");
    assert_eq!(stamps.len(), 1, "{stamps:?}");
    let most = watch.await.unwrap();
    assert!((1..=2).contains(&most), "{most} connections at once");
}
