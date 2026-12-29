#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_ads::serve::AdPick;
use eno_base::edition::{Edition, EditionConfig};
use eno_base::listing_where::ListingWhere;
use eno_browse::listings_feed_payload::{FeedError, Feeds, Neighbours};
use eno_core::cx::{Config, Cx};
use eno_core::edition_scope::EditionScope;
use eno_core::vertex_search::SearchFilters;
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::page_state::{PageOpts, PageState};

/// The rows of `w/area-concierge-5/oracle/db.ts`, and what the TypeScript answered on them: its feed, scope and reads.
const SEED: &str = include_str!("../../tests/fixtures/area-concierge-5-seed.sql");
const WANT: &str = include_str!("../../tests/fixtures/area-concierge-5-db.jsonl");

/// Vertex is not configured, as for the recording.
struct NoVertex;

impl Engine for NoVertex {
    fn configured(&self) -> bool {
        false
    }
    fn charge(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }
    fn search(&self, _: String, _: SearchFilters) -> BoxFuture<'static, Option<Vec<String>>> {
        Box::pin(async { None })
    }
}

/// No rail and no ad: a read here looks at neither.
struct Nobody;

impl Neighbours for Nobody {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        Box::pin(async {
            AdPick {
                listing: None,
                creative: None,
            }
        })
    }
}

async fn reader() -> PageReader {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(SEED))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let desk = vec!["desk@example.test".to_owned()];
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: desk.clone(),
        allowed_emails: Vec::new(),
        visa_emails: desk,
        trip_emails: Vec::new(),
    };
    let edition = EditionScope::new(db.clone(), &edition);
    let cx = Cx {
        db: db.clone(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(std::iter::empty::<(String, String)>())),
    };
    let feeds = Feeds::new(&cx, edition.clone());
    let payloads = FeedPayloads::with_engine(feeds, Arc::new(Nobody), NoVertex);
    PageReader::new(
        payloads,
        LiveBrands::new(db, edition),
        VocabCache::default(),
    )
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_server_reads_as_type_script() {
    let reader = reader().await;
    let mut checked = 0;
    for line in WANT.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let hidden: Vec<String> =
            serde_json::from_value(case["hidden"].clone()).unwrap_or_default();
        let href = case["href"].as_str().unwrap();
        let cards = case["cards"].as_u64().map(|n| usize::try_from(n).unwrap());
        let o = PageOpts {
            lang: case["lang"].as_str().unwrap(),
            timeout_ms: Some(60_000),
            cards,
            rate_max: case["rateMax"].as_f64(),
            hidden: &hidden,
        };
        // One reader for all, as in one process: the reads differ by their keys.
        let got: PageState = reader.page_state_for(href, o).await;
        let got = js_compat::json::stringify(&got).unwrap();
        assert_eq!(got, case["out"].to_string(), "{href} {case}");
        checked += 1;
    }
    assert!(checked > 30, "{checked}");
}
