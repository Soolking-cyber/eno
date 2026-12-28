//! `src/lib/categories.ts`; unit `area:search#2`, note `area-search-2.md`.
//!
//! The categories by live demand. The two raw reads are kept for five minutes under the listing scope they were made with, callers at
//! the same time share one read, and a failed read is not kept.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eno_base::category_lead::category_lead_rank;
use eno_base::edition::EditionConfig;
use eno_base::taxonomy::category_description_for;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError, SellerFilter};
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError};
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use serde::Serialize;
use tokio::sync::OnceCell;

const W_VIEW: i64 = 1;
const W_SAVE: i64 = 2;
const W_CONTACT: i64 = 5;
const DEMAND_TTL: Duration = Duration::from_secs(5 * 60);

/// The field order is the key order of the JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedCategory {
    pub id: String,
    pub name: String,
    pub name_vi: String,
    pub slug: String,
    pub icon: String,
    pub color: String,
    pub description: Option<String>,
    pub verified_count: i64,
}

/// Only a desk that cannot be resolved gets out: it must not become a silently empty list.
#[derive(Debug)]
pub enum CategoriesError {
    Desk(ScopeError),
}

#[derive(Debug)]
struct Category {
    id: String,
    name: String,
    name_vi: String,
    slug: String,
    icon: String,
    color: String,
    description: Option<String>,
    listings: i64,
}

/// What the database answered: the categories with their counts, and each category's demand.
#[derive(Debug)]
struct Rows {
    categories: Vec<Category>,
    demand: HashMap<String, i64>,
}

/// One read, running or done: when it finished and what it gave.
type Read = Arc<OnceCell<Option<(Instant, Arc<Rows>)>>>;

/// One for the process.
#[derive(Clone, Debug, Default)]
pub struct CategoryDemand {
    reads: Arc<Mutex<HashMap<Option<SellerFilter>, Read>>>,
}

impl CategoryDemand {
    /// `getCategoriesByDemand`: most wanted first, after the lead. A database that fails gives an empty list.
    ///
    /// # Errors
    /// [`CategoriesError::Desk`].
    pub async fn categories_by_demand(
        &self,
        db: &Db,
        scope: &EditionScope,
        memo: Option<&RequestMemo>,
    ) -> Result<Vec<SerializedCategory>, CategoriesError> {
        // Asked before the cache is looked at, on every call.
        let seller = match scope.marketplace_listing_scope(memo).await {
            Ok(seller) => seller,
            Err(error @ ScopeError::Desk(_)) => return Err(CategoriesError::Desk(error)),
            Err(error @ ScopeError::Db(_)) => {
                tracing::error!(%error, "[categories] scope not read");
                return Ok(Vec::new());
            }
        };
        Ok(self
            .rows(db, seller)
            .await
            .map_or_else(Vec::new, |rows| ranked(&rows)))
    }

    fn reads(&self) -> std::sync::MutexGuard<'_, HashMap<Option<SellerFilter>, Read>> {
        self.reads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `demandRows`; `None` is a read that failed, for every caller that waited for it.
    async fn rows(&self, db: &Db, seller: Option<SellerFilter>) -> Option<Arc<Rows>> {
        let read = {
            let mut reads = self.reads();
            let read = reads.entry(seller.clone()).or_default();
            let over = match read.get() {
                Some(Some((at, _))) => at.elapsed() >= DEMAND_TTL,
                Some(None) => true,
                None => false,
            };
            if over {
                *read = Read::default();
            }
            Arc::clone(read)
        };
        // A caller that leaves while it reads hands the read to the next one in line.
        let answer = read
            .get_or_init(|| async {
                // The line is Prisma's own of `log: ['error']`.
                match load(db, seller.as_ref()).await {
                    Ok(rows) => Some((Instant::now(), Arc::new(rows))),
                    Err(error) => {
                        tracing::error!(%error, "[categories] demand not read");
                        None
                    }
                }
            })
            .await;
        answer.as_ref().map(|(_, rows)| Arc::clone(rows))
    }
}

/// The listings the demand and the counts are over.
pub(crate) fn push_live(sql: &mut QueryBuilder<Postgres>, seller: Option<&SellerFilter>) {
    sql.push("verified = true AND status = 'active'");
    if let Some(ids) = seller.and_then(|s| s.r#in.as_ref()) {
        sql.push(r#" AND "sellerId" = ANY("#)
            .push_bind(ids.clone())
            .push(")");
    }
    if let Some(ids) = seller.and_then(|s| s.not_in.as_ref()) {
        sql.push(r#" AND "sellerId" <> ALL("#)
            .push_bind(ids.clone())
            .push(")");
    }
}

type CategoryTuple = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
);

async fn load(db: &Db, seller: Option<&SellerFilter>) -> Result<Rows, DbError> {
    let mut counts = QueryBuilder::new(
        r#"SELECT c.id, c.name, c."nameVi", c.slug, c.icon, c.color, c.description, COALESCE(n.n, 0)
FROM "Category" c LEFT JOIN (SELECT "categoryId", count(*) AS n FROM "Listing" WHERE "#,
    );
    push_live(&mut counts, seller);
    counts.push(r#" GROUP BY "categoryId") n ON n."categoryId" = c.id ORDER BY c.id"#);

    let mut demand = QueryBuilder::new(
        r#"SELECT "categoryId", COALESCE(SUM(views), 0)::bigint, COALESCE(SUM("contactCount"), 0)::bigint,
COALESCE(SUM("savedCount"), 0)::bigint FROM "Listing" WHERE "#,
    );
    push_live(&mut demand, seller);
    demand.push(r#" GROUP BY "categoryId""#);

    let (categories, demand) = tokio::try_join!(
        counts.build_query_as::<CategoryTuple>().fetch_all(db),
        demand
            .build_query_as::<(String, i64, i64, i64)>()
            .fetch_all(db),
    )
    .map_err(|error: sqlx::Error| DbError::from(error))?;

    Ok(Rows {
        categories: categories
            .into_iter()
            .map(
                |(id, name, name_vi, slug, icon, color, description, listings)| Category {
                    id,
                    name,
                    name_vi,
                    slug,
                    icon,
                    color,
                    description,
                    listings,
                },
            )
            .collect(),
        demand: demand
            .into_iter()
            .map(|(id, views, contacts, saved)| {
                (id, views * W_VIEW + contacts * W_CONTACT + saved * W_SAVE)
            })
            .collect(),
    })
}

/// `a.localeCompare(b)`.
fn by_name(order: Option<&LocaleOrder>, a: &str, b: &str) -> Ordering {
    order.map_or_else(|| compare_utf16(a, b), |order| order.compare(a, b))
}

/// The lead slugs in the lead's order, then by demand, count and name. New objects on every call.
fn ranked(rows: &Rows) -> Vec<SerializedCategory> {
    let order = LocaleOrder::new(Collation::Default);
    let mut all: Vec<(&Category, i64)> = rows
        .categories
        .iter()
        .map(|c| (c, rows.demand.get(&c.id).copied().unwrap_or(0)))
        .collect();
    // A slug is unique, so two lead categories never have one rank.
    all.sort_by(|(a, wanted_a), (b, wanted_b)| {
        category_lead_rank(&a.slug)
            .cmp(&category_lead_rank(&b.slug))
            .then_with(|| wanted_b.cmp(wanted_a))
            .then_with(|| b.listings.cmp(&a.listings))
            .then_with(|| by_name(order.as_ref(), &a.name, &b.name))
    });
    all.into_iter()
        .map(|(c, _)| SerializedCategory {
            id: c.id.clone(),
            name: c.name.clone(),
            name_vi: c.name_vi.clone(),
            slug: c.slug.clone(),
            icon: c.icon.clone(),
            color: c.color.clone(),
            description: category_description_for(&c.slug, c.description.as_deref(), true),
            verified_count: c.listings,
        })
        .collect()
}

static DEMAND: LazyLock<CategoryDemand> = LazyLock::new(CategoryDemand::default);

/// The listing scope of the settings in `cx`.
pub(crate) fn scope_of(cx: &Cx) -> Result<EditionScope, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(EditionScope::new(cx.db.clone(), &edition))
}

/// [`CategoryDemand::categories_by_demand`] with the process's cache.
///
/// # Errors
/// Only when the desks cannot be resolved, or the settings name another edition.
pub async fn get_categories_by_demand(cx: &Cx) -> Result<Vec<SerializedCategory>, Error> {
    DEMAND
        .categories_by_demand(&cx.db, &scope_of(cx)?, None)
        .await
        .map_err(|CategoriesError::Desk(error)| Error::Other(error.to_string()))
}

#[cfg(test)]
#[path = "categories_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests;
