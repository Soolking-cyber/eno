//! The whole route over the real feed, against a throwaway database. The expected answers are the TypeScript route's on the same
//! rows (`w/md-pages/oracle/dbhome.ts`).
#![allow(clippy::unwrap_used)]

use axum::{
    body::{Body, to_bytes},
    extract::Request,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
};
use eno_db::{Db, DbConfig, RoleCheck, sqlx};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use tower::ServiceExt;

use super::*;

const RECORDED: &str = include_str!("../../tests/fixtures/md-pages-home-db.jsonl");
const SEED: [&str; 2] = [
    include_str!("../../tests/fixtures/md-pages-seed.sql"),
    include_str!("../../tests/fixtures/md-pages-home-seed.sql"),
];

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_home_view_as_typescript_on_the_same_rows() {
    let url = std::env::var("MD_HOME_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "{url}"
    );
    let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
        .await
        .unwrap();
    for seed in SEED {
        sqlx::raw_sql(sqlx::AssertSqlSafe(seed.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    let facts = SiteFactsCache::new(db.clone(), scope.clone());
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(Vec::<(String, String)>::new())),
    };
    let feeds = FeedPayloads::without_ads(&cx, Feeds::new(&cx, scope));
    let routes = routes(feeds, facts).with_state(cx);
    let mut seen = 0;
    for (at, line) in RECORDED.lines().enumerate() {
        let want: Value = serde_json::from_str(line).unwrap();
        let mut request = Request::get(format!("/md/home?{}", want["q"].as_str().unwrap()))
            .body(Body::empty())
            .unwrap();
        request
            .extensions_mut()
            .insert(ClientIp(format!("198.51.101.{}", at + 1).into()));
        let response = routes.clone().oneshot(request).await.unwrap();
        assert_eq!(
            u64::from(response.status().as_u16()),
            want["status"].as_u64().unwrap(),
            "{line}"
        );
        for (name, value) in want["headers"].as_object().unwrap() {
            let got = response.headers().get(name).map(|v| v.to_str().unwrap());
            assert_eq!(got, value.as_str(), "{name} {line}");
        }
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            std::str::from_utf8(&body).unwrap(),
            want["body"].as_str().unwrap(),
            "{}",
            want["q"]
        );
        seen += 1;
    }
    assert!(seen > 8, "{seen}");
}
