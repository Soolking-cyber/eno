//! The feed itself as a [`CategoryFeed`]: `adEligibleListings` asks it once for each category.

use eno_db::{DbTime, sqlx::QueryBuilder};
use eno_listings::feed_query::{FeedOptions, Feeds};
use js_compat::url::Query;

use super::{AdError, CategoryFeed};

impl CategoryFeed for Feeds {
    async fn shown(&self, category: &str, ids: &[String]) -> Result<Vec<String>, AdError> {
        let mut params = Query::default();
        params.append("category", category);
        let options = FeedOptions::at(DbTime::now());
        let filters = self.build_feed_filters(None, &params, &options).await;
        let feed = filters.map_err(AdError::Feed)?.all();
        let mut sql = QueryBuilder::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
        feed.push_sql(&mut sql, "l");
        sql.push(" AND l.id = ANY(");
        sql.push_bind(ids.to_vec());
        sql.push(")");
        let shown = sql.build_query_scalar();
        Ok(shown.fetch_all(&self.listings().db).await?)
    }
}
