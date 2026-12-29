//! The search of the AI agents' server with the service's own login under row security: the same answers as the owner's, whom Postgres lets
//! use its statistics, and in a time of the same size.

mod common;

use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedPayloads, PayloadOptions};
use eno_core::{
    cx::{Config, Cx},
    edition_scope::{EditionScope, RequestMemo},
};
use eno_db::{Db, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use js_compat::url::Query;

/// Words of `bench/seed.sql` from everywhere to nowhere, the filters an agent sends, and no words at all.
const ASKED: [&str; 12] = [
    "q=minh",
    "q=warranty",
    "q=minh+warranty+clean",
    "q=can+ho+cho+thue",
    "q=0a",
    "q=zzqx",
    "q=balcony&category=real-estate",
    "q=warranty&category=electronics&priceMax=5000000",
    "q=minh&sort=price_asc",
    "q=warranty&offset=40",
    "category=vehicles&priceMax=20000000",
    "sort=newest",
];

fn payloads(db: Db) -> FeedPayloads {
    let env = |name: &str| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("user375@example.invalid".to_owned()),
        _ => None,
    };
    let edition = EditionConfig::from_env(env).expect("edition");
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().expect("fetch"),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).expect("bridge"),
        storage: None,
        config: Arc::new(Config::new([])),
    };
    let scope = EditionScope::new(db, &edition);
    FeedPayloads::without_ads(&cx, Feeds::without_teachers(&cx, scope))
}

/// The answer with nothing remembered, and what it cost Postgres: the milliseconds of its statements, the fastest of three. No cost where
/// the server does not count (CI's has no pg_stat_statements; `common_words.rs` looks at the plan there).
async fn asked(db: &Db, login: &str, question: &str) -> (serde_json::Value, f64) {
    let query = Query::parse(&format!("{question}&limit=10&facets=0"));
    let options = PayloadOptions {
        no_ai: true,
        ads: false,
        no_commission: true,
    };
    let mut watch = common::owner().await;
    let mut fastest = f64::MAX;
    let mut answer = serde_json::Value::Null;
    for _ in 0..3 {
        let reset = "SELECT watch.pg_stat_statements_reset()";
        let counts = sqlx::query(reset).execute(&mut watch).await.is_ok();
        let feeds = payloads(db.clone());
        let memo = RequestMemo::new();
        let payload = feeds.build_feed_payload(&memo, &query, options).await;
        answer = serde_json::to_value(&payload.expect(question).body).expect("json");
        if !counts {
            return (answer, 0.0);
        }
        let spent: f64 = sqlx::query_scalar(
            "SELECT coalesce(sum(total_exec_time + total_plan_time), 0) FROM watch.pg_stat_statements WHERE userid = $1::text::regrole",
        )
        .bind(login)
        .fetch_one(&mut watch)
        .await
        .expect("spent");
        fastest = fastest.min(spent);
    }
    (answer, fastest)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_search_is_the_owners_and_as_fast() {
    let service = common::connect_as("eno_rust", RoleCheck::LeastPrivilege);
    let owner = common::connect_as("postgres", RoleCheck::Off);
    let (service, owner) = (service.await.expect("service"), owner.await.expect("owner"));
    let mut login = common::owner().await;
    // In a schema of its own: `role.mjs` counts what everybody may call in `public`.
    for sql in [
        "CREATE SCHEMA IF NOT EXISTS watch",
        "CREATE EXTENSION IF NOT EXISTS pg_stat_statements SCHEMA watch",
    ] {
        let _ = sqlx::query(sql).execute(&mut login).await;
    }
    let (mut slow, mut common) = (Vec::new(), 0);
    let counted = sqlx::query("SELECT watch.pg_stat_statements_reset()")
        .execute(&mut login)
        .await;
    if counted.is_err() {
        println!(
            "only the answers are compared: this server does not count the cost of a statement"
        );
    }
    for question in ASKED {
        let (theirs, owners_ms) = asked(&owner, "postgres", question).await;
        let (ours, ms) = asked(&service, "eno_rust", question).await;
        let total = &ours["total"];
        println!("{question}: {total} found, owner {owners_ms:.0} ms, service {ms:.0} ms");
        assert_eq!(ours, theirs, "{question}");
        common += usize::from(total.as_u64() > Some(5000));
        if ms > 2.0 * owners_ms + 100.0 {
            slow.push(question);
        }
    }
    assert!(common > 3, "the seeded words are not there");
    assert!(slow.is_empty(), "{slow:?}");
}
