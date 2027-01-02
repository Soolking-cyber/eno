//! The server's own reads: the feed's builder, the spelling correction and the two reads of `"Listing"`.

use std::collections::HashMap;

use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::types::SerializedListingCard;
use eno_browse::listings_feed_payload::{FeedBody, FeedCard, FeedPayloads, PayloadOptions};
use eno_core::edition_scope::RequestMemo;
use eno_db::{BoxFuture, Db, DbTime, float15};
use eno_listings::live_brands::LiveBrands;
use eno_listings::semantic_rank::Engine;
use eno_listings::serialize::{CARD_COLUMNS, CardRow, LISTING_FROM, serialize_listing_card};
use eno_listings::spell_correct::{VocabCache, correct_query};
use js_compat::url::Query;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Postgres, QueryBuilder, Row};

use crate::converse::Counts;

use super::{FeedView, PageReader, PageSource, RowExtra, TeacherExtra};

const TEACHER_COLUMNS: &str = r#"tp."listingId" IS NOT NULL AS "tp.present", tp."hideFromSearch" AS "tp.hide", tp."coverOpen" AS "tp.open",
 tp."coverRateVnd" AS "tp.rate", tp."expectedSalaryM" AS "tp.salary", tp."jobTypes" AS "tp.jobs""#;

const TEACHER_JOIN: &str = r#" LEFT JOIN "TeacherProfile" tp ON tp."listingId" = l.id"#;

struct Live<E: Engine> {
    payloads: FeedPayloads<E>,
    live: LiveBrands,
    vocab: VocabCache,
    /// A visitor without an account asked: the words go to no outside ranking.
    guest: bool,
}

impl PageReader {
    /// The reader of the server: one per process. `payloads` is the process's feed, `live` and `vocab` its spelling data.
    #[must_use]
    pub fn new<E: Engine>(payloads: FeedPayloads<E>, live: LiveBrands, vocab: VocabCache) -> Self {
        Self::with_source(std::sync::Arc::new(Live {
            payloads,
            live,
            vocab,
            guest: false,
        }))
    }

    /// The reader of the mascot's search (`guest: true`), with a cache of its own.
    #[must_use]
    pub fn guest<E: Engine>(
        payloads: FeedPayloads<E>,
        live: LiveBrands,
        vocab: VocabCache,
    ) -> Self {
        Self::with_source(std::sync::Arc::new(Live {
            payloads,
            live,
            vocab,
            guest: true,
        }))
    }
}

fn extra(row: &PgRow) -> sqlx::Result<RowExtra> {
    let teacher = if row.try_get("tp.present")? {
        Some(TeacherExtra {
            hide_from_search: row.try_get("tp.hide")?,
            cover_open: row.try_get("tp.open")?,
            cover_rate_vnd: row.try_get("tp.rate")?,
            expected_salary_m: row.try_get::<Option<f64>, _>("tp.salary")?.map(float15),
            job_types: row.try_get("tp.jobs")?,
        })
    } else {
        None
    };
    Ok(RowExtra {
        attributes: row.try_get("attributes")?,
        facet_tokens: row.try_get("facetTokens")?,
        teacher,
    })
}

fn text(value: &str) -> Test {
    Test::Equals(Scalar::Text(value.to_owned()))
}

/// The scoped card of one live, published listing, with its own row.
async fn one_listing(
    db: &Db,
    r#where: &ListingWhere,
) -> Result<Option<(SerializedListingCard, RowExtra)>, String> {
    let mut sql: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        "SELECT {CARD_COLUMNS}, {TEACHER_COLUMNS} FROM {LISTING_FROM}{TEACHER_JOIN} WHERE "
    ));
    r#where.push_sql(&mut sql, "l");
    sql.push(" LIMIT 1");
    let row = sql
        .build()
        .fetch_optional(db)
        .await
        .map_err(|e| e.to_string())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let card = CardRow::from_row(&row).map_err(|e| e.to_string())?;
    let card = serialize_listing_card(&card, DbTime::now()).map_err(|e| e.to_string())?;
    let extra = extra(&row).map_err(|e| e.to_string())?;
    Ok(Some((card, extra)))
}

async fn row_extras(db: &Db, r#where: &ListingWhere) -> sqlx::Result<HashMap<String, RowExtra>> {
    let mut sql: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        r#"SELECT l.id, l.attributes, l."facetTokens", {TEACHER_COLUMNS} FROM "Listing" l{TEACHER_JOIN} WHERE "#
    ));
    r#where.push_sql(&mut sql, "l");
    let rows = sql.build().fetch_all(db).await?;
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, extra(row)?)))
        .collect()
}

impl<E: Engine> Live<E> {
    /// `scopedListingWhere(where, { teachers: true })`.
    async fn scoped(&self, r#where: ListingWhere) -> Result<ListingWhere, String> {
        let edition = &self.payloads.feeds().listings().edition;
        let scope = edition.scoped_listing(None, true).await;
        Ok(scope.map_err(|e| e.to_string())?.and_onto(r#where))
    }

    fn db(&self) -> &Db {
        &self.payloads.feeds().listings().db
    }
}

impl<E: Engine> PageSource for Live<E> {
    fn feed(&self, params: Query) -> BoxFuture<'_, Result<FeedView, String>> {
        Box::pin(async move {
            let memo = RequestMemo::new();
            let options = PayloadOptions {
                no_ai: self.guest,
                ..PayloadOptions::default()
            };
            let payload = self.payloads.build_feed_payload(&memo, &params, options);
            Ok(match payload.await.map_err(|e| e.to_string())?.body {
                FeedBody::Feed(page) => {
                    let page = *page;
                    let cards = page.listings.into_iter().filter_map(|card| match card {
                        FeedCard::Listing(card) => Some(*card),
                        // Paid ads are not asked for.
                        FeedCard::Ad(_) => None,
                    });
                    FeedView {
                        total: page.total,
                        inferred_district: page.inferred_district,
                        listings: cards.collect(),
                    }
                }
                FeedBody::Histogram(prices) => FeedView {
                    total: prices.total,
                    inferred_district: None,
                    listings: Vec::new(),
                },
            })
        })
    }

    fn counts(&self, params: Query, prices: bool) -> BoxFuture<'_, Result<Counts, String>> {
        Box::pin(async move {
            let options = PayloadOptions {
                no_ai: self.guest,
                ..PayloadOptions::default()
            };
            let mut all = params.clone();
            all.delete("facets");
            let mut bins = params;
            bins.set("histogram", "1");
            let feed = async {
                let memo = RequestMemo::new();
                let payload = self.payloads.build_feed_payload(&memo, &all, options);
                payload.await.map_err(|e| e.to_string())
            };
            let histogram = async {
                if !prices {
                    return Ok(None);
                }
                let memo = RequestMemo::new();
                let payload = self.payloads.build_feed_payload(&memo, &bins, options);
                payload.await.map(Some).map_err(|e| e.to_string())
            };
            let (feed, histogram) = tokio::join!(feed, histogram);
            let prices = match histogram?.map(|h| h.body) {
                Some(FeedBody::Histogram(prices)) => Some(prices),
                _ => None,
            };
            let mut counts = Counts {
                prices,
                ..Counts::default()
            };
            if let FeedBody::Feed(page) = feed?.body {
                let f = page.facets;
                for (name, dimension) in [
                    ("category", f.category),
                    ("subcategory", f.subcategory),
                    ("area", f.area),
                    ("province", f.province),
                    ("condition", f.condition),
                ] {
                    if let Some(dimension) = dimension {
                        let values = dimension.values.into_iter().collect();
                        counts.facets.insert(name.to_owned(), values);
                    }
                }
                for (key, dimension) in f.attr.unwrap_or_default() {
                    counts
                        .attr
                        .insert(key, dimension.values.into_iter().collect());
                }
            }
            Ok(counts)
        })
    }

    fn correct(&self, q: String) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move { correct_query(self.db(), &self.live, &self.vocab, &q).await })
    }

    fn listing(
        &self,
        id: String,
    ) -> BoxFuture<'_, Result<Option<(SerializedListingCard, RowExtra)>, String>> {
        Box::pin(async move {
            let r#where = ListingWhere::And(vec![
                ListingWhere::Is(Column::Id, text(&id)),
                ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
                ListingWhere::Is(Column::Status, text("active")),
            ]);
            let r#where = self.scoped(r#where).await?;
            one_listing(self.db(), &r#where).await
        })
    }

    fn rows(&self, ids: Vec<String>) -> BoxFuture<'_, Result<HashMap<String, RowExtra>, String>> {
        Box::pin(async move {
            // The mascot's search shows a count and no card, and the login of its routes may read no teacher's profile.
            if self.guest {
                return Ok(HashMap::new());
            }
            let ids = ids.into_iter().map(Scalar::Text).collect();
            let r#where = ListingWhere::Is(Column::Id, Test::In(ids));
            let r#where = self.scoped(r#where).await?;
            row_extras(self.db(), &r#where)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
