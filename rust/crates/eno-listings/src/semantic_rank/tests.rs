#![allow(clippy::unwrap_used)]

use super::*;
use crate::ranked_page::tests::Fake;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::json;

fn args(q: &str) -> SemanticArgs<'_> {
    SemanticArgs {
        q: Some(q),
        loose_match: false,
        featured_only: false,
        sort: "newest",
        category: None,
        price_min: None,
        price_max: None,
        offset: 0,
        limit: 4,
        structural: &[],
        and_filters: &[],
        order_by: &[],
        teachers: false,
        no_ai: false,
    }
}

fn calls(fake: &Fake) -> usize {
    fake.ops().iter().filter(|op| *op == "vertex").count()
}

async fn found(ranker: &SemanticRanker<Fake, Fake>, q: &str) -> bool {
    ranker
        .semantic_rank(args(q))
        .await
        .unwrap()
        .listings
        .is_some()
}

#[tokio::test(start_paused = true)]
async fn a_slow_call_is_a_miss_that_is_remembered_for_fifteen_minutes() {
    let fake = Fake::new();
    fake.script.lock().unwrap().vertex = json!("hang");
    let ranker = SemanticRanker::new(Arc::new(fake.clone()), fake.clone());
    let start = Instant::now();
    assert!(!found(&ranker, "scooter").await);
    assert_eq!(start.elapsed(), VERTEX_WAIT);
    fake.script.lock().unwrap().vertex = json!(["r0001"]);
    tokio::time::advance(RANKED_SET_TTL - Duration::from_millis(1)).await;
    assert!(!found(&ranker, "scooter").await);
    assert_eq!(calls(&fake), 1);
    tokio::time::advance(Duration::from_millis(1)).await;
    assert!(found(&ranker, "scooter").await);
    assert_eq!(calls(&fake), 2);
}

#[tokio::test(start_paused = true)]
async fn a_refused_budget_is_not_remembered() {
    let fake = Fake::new();
    {
        let mut s = fake.script.lock().unwrap();
        s.vertex = json!(["r0001"]);
        s.budget = false;
    }
    let ranker = SemanticRanker::new(Arc::new(fake.clone()), fake.clone());
    assert!(!found(&ranker, "scooter").await);
    assert_eq!(calls(&fake), 0);
    fake.script.lock().unwrap().budget = true;
    assert!(found(&ranker, "scooter").await);
}

#[tokio::test(start_paused = true)]
async fn the_cache_drops_the_oldest_of_two_hundred() {
    let fake = Fake::new();
    fake.script.lock().unwrap().vertex = json!([]);
    let ranker = SemanticRanker::new(Arc::new(fake.clone()), fake.clone());
    for i in 0..200 {
        found(&ranker, &format!("query {i}")).await;
    }
    // A hit does not move an entry.
    found(&ranker, "query 0").await;
    found(&ranker, "query 200").await;
    assert_eq!(calls(&fake), 201);
    found(&ranker, "query 1").await;
    assert_eq!(calls(&fake), 201);
    found(&ranker, "query 0").await;
    assert_eq!(calls(&fake), 202);
}

/// The service with these settings. Nothing here may reach Google: no test gives it a key that can sign.
fn engine(db: &str, settings: &[(&str, &str)]) -> VertexEngine {
    let settings = settings
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    let config = DbConfig::new(db).unwrap().role_check(RoleCheck::Off);
    VertexEngine(Cx {
        db: Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    })
}

const NO_DB: &str = "postgresql://nobody@127.0.0.1:9/none";

#[tokio::test]
async fn the_service_without_settings_a_limiter_or_a_usable_key_leaves_the_words_to_postgres() {
    let project = ("GOOGLE_VERTEX_PROJECT", "p");
    let key = ("GOOGLE_VERTEX_CREDENTIALS", "{}");
    let store = ("VERTEX_SEARCH_DATASTORE_ID", "d");
    let configured = |settings: &[(&str, &str)]| engine(NO_DB, settings).configured();
    assert!(configured(&[project, key, store]));
    assert!(!configured(&[]));
    assert!(!configured(&[project, key]));
    assert!(!configured(&[project, store]));

    // Strict: a limiter that cannot be reached refuses the paid call.
    assert!(!engine(NO_DB, &[project, key, store]).charge().await);

    let filters = SearchFilters {
        category_slug: None,
        min_price_vnd: None,
        max_price_vnd: None,
        take: Some(TAKE),
        lang: Lang::En,
    };
    // `{}` cannot sign, which TypeScript throws and this path catches; text that is no JSON has no token at all.
    for credentials in ["{}", "{"] {
        let key = ("GOOGLE_VERTEX_CREDENTIALS", credentials);
        let vertex = engine(NO_DB, &[project, key, store]);
        let ids = vertex.search("scooter".into(), filters.clone()).await;
        assert_eq!(ids, None, "{credentials}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_day_has_five_thousand_paid_calls() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let vertex = engine(&url, &[]);
    let db = &vertex.0.db;
    let forget = r#"DELETE FROM rl_window WHERE name = 'listings-vertex'"#;
    sqlx::query(forget).execute(db.one_write()).await.unwrap();
    assert!(vertex.charge().await);
    let counted: (String, i32) =
        sqlx::query_as("SELECT key, count FROM rl_window WHERE name = 'listings-vertex'")
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(counted, ("global".to_owned(), 1));
    sqlx::query("UPDATE rl_window SET count = 4999 WHERE name = 'listings-vertex'")
        .execute(db.one_write())
        .await
        .unwrap();
    assert!(vertex.charge().await, "the 5,000th");
    assert!(!vertex.charge().await, "the 5,001st");
    sqlx::query(forget).execute(db.one_write()).await.unwrap();
}
