//! `src/app/api/listings/feed-answer.ts`; unit `area:listings#2`, note `area-listings-2.md`.

use eno_core::cx::Cx;
use eno_db::Db;
use eno_db::DbError;
use eno_listings::feed_query::FeedError;
use eno_listings::listing_counters::ListingCounter;
use js_compat::url::Query;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct FeedAnswer {}

pub async fn answer_feed(cx: &Cx, p: &Query, no_ai: bool) -> Result<FeedAnswer, FeedError> {
    todo!()
}

pub async fn record_publish_outcome(db: &Db, outcome: &str) {
    todo!()
}

pub async fn record_publish_outcomes(db: &Db, o: &[String]) {
    todo!()
}

pub fn publish_outcome(status: u16, error: Option<&Value>) -> String {
    todo!()
}

pub async fn bump_listing_counter(db: &Db, id: &str, c: ListingCounter) -> Result<u64, DbError> {
    todo!()
}

pub async fn drop_listing_save(db: &Db, id: &str) -> Result<u64, DbError> {
    todo!()
}
