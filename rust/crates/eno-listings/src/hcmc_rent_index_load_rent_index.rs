//! `src/app/[lang]/hcmc-rent-index/load-rent-index.ts`; unit `shared:app/[lang]/hcmc-rent-index#1`, note `shared-app_lang_hcmc-rent-index-1.md`.
//!
//! The one read behind /hcmc-rent-index and its CSV: one snapshot for the process, fresh for a day, one computation at a time,
//! and a failed cold read holds `Unknown` for a minute.

use crate::rent_index::{
    RentIndex, RentRow, RentSource, compute_rent_index, dedupe_candidate_ids, is_import_source,
};
use eno_core::edition_scope::{EditionScope, ListingScope, ScopeError};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use indexmap::IndexSet;
use js_compat::{json, text};
use serde_json::Value;
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// `revalidate` of the `unstable_cache` entry.
const REVALIDATE: Duration = Duration::from_secs(86_400);
const FAILURE_HOLD: Duration = Duration::from_millis(60_000);
/// Ids in one `IN` list.
const PHOTO_CHUNK: usize = 5_000;

#[derive(Clone, Debug)]
pub enum RentIndexLookup {
    Known(Arc<RentIndex>),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaleMode {
    /// A reader rendered per request: the old value at once, the refresh behind it.
    ServeStale,
    /// A reader whose output is itself cached: waits for the refresh; the old value only if it fails.
    WaitForFresh,
}

/// Where each read gets the edition's listing filter (`scopedListingWhere`): asked again before every read, never kept.
pub trait ScopeSource: Send + Sync + 'static {
    fn listing_scope(&self) -> BoxFuture<'_, Result<ListingScope, ScopeError>>;
}

impl ScopeSource for EditionScope {
    fn listing_scope(&self) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        Box::pin(self.scoped_listing(None, false))
    }
}

/// Clones share the snapshot: build one for the process.
#[derive(Clone)]
pub struct RentIndexLoader {
    inner: Arc<Inner>,
}

impl fmt::Debug for RentIndexLoader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RentIndexLoader").finish_non_exhaustive()
    }
}

struct Inner {
    db: Db,
    scope: Arc<dyn ScopeSource>,
    state: Mutex<State>,
}

/// `None` while the computation runs; then its snapshot, or `Some(None)` if it failed.
type Flight = Option<Option<Arc<RentIndex>>>;

#[derive(Default)]
struct State {
    /// The last snapshot and when it was stored.
    cached: Option<(Instant, Arc<RentIndex>)>,
    flight: Option<watch::Receiver<Flight>>,
    failed_at: Option<Instant>,
}

#[derive(Debug)]
enum LoadError {
    Scope(ScopeError),
    Db(DbError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(e) => e.fmt(f),
            Self::Db(e) => e.fmt(f),
        }
    }
}

impl From<ScopeError> for LoadError {
    fn from(e: ScopeError) -> Self {
        Self::Scope(e)
    }
}

impl From<sqlx::Error> for LoadError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e.into())
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl RentIndexLoader {
    pub fn new(db: Db, scope: Arc<dyn ScopeSource>) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                scope,
                state: Mutex::default(),
            }),
        }
    }

    /// Never fails. Dropping the future (a caller's time limit) leaves the computation running, and it fills the cache.
    pub async fn load(&self, stale: StaleMode) -> RentIndexLookup {
        let (old, mut flight) = {
            let mut state = self.inner.state();
            // Before the cache is looked at, as in TypeScript.
            if state
                .failed_at
                .is_some_and(|at| at.elapsed() < FAILURE_HOLD)
            {
                return RentIndexLookup::Unknown;
            }
            let old = match &state.cached {
                Some((at, index)) if at.elapsed() <= REVALIDATE => {
                    return RentIndexLookup::Known(index.clone());
                }
                Some((_, index)) => Some(index.clone()),
                None => None,
            };
            let flight = self.join_or_start(&mut state);
            if stale == StaleMode::ServeStale
                && let Some(index) = old
            {
                return RentIndexLookup::Known(index);
            }
            (old, flight)
        };
        let fresh = match flight.wait_for(Option::is_some).await {
            Ok(done) => done.clone().flatten(),
            // The runtime is shutting down.
            Err(_) => None,
        };
        fresh
            .or(old)
            .map_or(RentIndexLookup::Unknown, RentIndexLookup::Known)
    }

    fn join_or_start(&self, state: &mut State) -> watch::Receiver<Flight> {
        if let Some(flight) = state.flight.as_ref().filter(|f| f.has_changed().is_ok()) {
            return flight.clone();
        }
        let (done, flight) = watch::channel(None);
        state.flight = Some(flight.clone());
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let work = inner.clone();
            // A task of its own, so that a panic ends as a failed read and not as a flight that never lands.
            let outcome =
                tokio::spawn(async move { compute(&work.db, work.scope.as_ref()).await }).await;
            let result = {
                let mut state = inner.state();
                state.flight = None;
                let error = match outcome {
                    Ok(Ok(index)) => Ok(Arc::new(index)),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                };
                match error {
                    Ok(index) => {
                        state.cached = Some((Instant::now(), index.clone()));
                        Some(index)
                    }
                    // With an older snapshot nobody is told: it stays, and no hold starts.
                    Err(error) if state.cached.is_some() => {
                        tracing::error!(%error, "revalidating cache with key: hcmc-rent-index");
                        None
                    }
                    Err(error) => {
                        state.failed_at = Some(Instant::now());
                        tracing::error!(%error, "[hcmc-rent-index] snapshot failed");
                        None
                    }
                }
            };
            done.send_replace(Some(result));
        });
        flight
    }
}

/// `JSON.parse(json || '[]')`, the strings of an array; anything else is no photographs.
pub fn parse_images(json: &str) -> Vec<String> {
    match json::parse(json) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The scope's three parts as bind values; a part that is absent filters nothing.
fn scope_binds(scope: &ListingScope) -> (Option<&[String]>, Option<&[String]>, Option<&str>) {
    let seller = scope.seller.as_ref();
    (
        seller.and_then(|s| s.not_in.as_deref()),
        seller.and_then(|s| s.r#in.as_deref()),
        scope.category_not.as_deref(),
    )
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    price: f64,
    price_unit: Option<String>,
    currency: Option<String>,
    listing_type: Option<String>,
    subcategory_slug: Option<String>,
    district: Option<String>,
    #[sqlx(rename = "areaM2")]
    area_m2: Option<f64>,
    seller_id: String,
    attributes: Option<String>,
}

/// Phase 1: the small fields of every live HCMC rental, in the order that decides which cross-post is kept.
/// The four patterns are `provinceWhere('Ho Chi Minh')`: the sent spelling on city or location, the others on city.
async fn read_rows(db: &Db, scope: &ListingScope) -> Result<Vec<RentRow>, sqlx::Error> {
    let (not_in, allowed, category_not) = scope_binds(scope);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l.price, l."priceUnit", l.currency, l."listingType", l."subcategorySlug", l.district,
                  l."areaM2", l."sellerId", l.attributes
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
            WHERE c.slug = 'rentals' AND l.status = 'active' AND l.verified
              AND (l.city LIKE $1 OR l.location LIKE $1 OR l.city LIKE $2 OR l.city LIKE $3 OR l.city LIKE $4)
              AND ($5::text[] IS NULL OR l."sellerId" <> ALL($5))
              AND ($6::text[] IS NULL OR l."sellerId" = ANY($6))
              AND ($7::text IS NULL OR l."categoryId" <> $7)
            ORDER BY l.id ASC"#,
    )
    .bind("%Ho Chi Minh%")
    .bind("%Hồ Chí Minh%")
    .bind("%TP. Hồ Chí Minh%")
    .bind("%Ho Chi Minh City%")
    .bind(not_in)
    .bind(allowed)
    .bind(category_not)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| RentRow {
            id: r.id,
            price: r.price,
            price_unit: r.price_unit,
            currency: r.currency,
            listing_type: r.listing_type,
            subcategory_slug: r.subcategory_slug,
            district: r.district,
            area_m2: r.area_m2,
            seller_id: r.seller_id,
            attributes: r.attributes,
        })
        .collect())
}

/// Phase 2: the photographs of one chunk of candidates. Scoped like phase 1, and by nothing else.
async fn read_photos(
    db: &Db,
    scope: &ListingScope,
    ids: &[String],
    photos: &mut HashMap<String, Vec<String>>,
) -> Result<(), sqlx::Error> {
    let (not_in, allowed, category_not) = scope_binds(scope);
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT id, images FROM "Listing"
            WHERE id = ANY($1)
              AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
              AND ($3::text[] IS NULL OR "sellerId" = ANY($3))
              AND ($4::text IS NULL OR "categoryId" <> $4)"#,
    )
    .bind(ids)
    .bind(not_in)
    .bind(allowed)
    .bind(category_not)
    .fetch_all(db)
    .await?;
    photos.extend(
        rows.into_iter()
            .map(|(id, images)| (id, parse_images(&images))),
    );
    Ok(())
}

/// The official partners among the sellers of phase 1, id to storefront name. An import storefront is never asked.
async fn read_partners(db: &Db, rows: &[RentRow]) -> Result<HashMap<String, String>, sqlx::Error> {
    let ids: IndexSet<&str> = rows
        .iter()
        .map(|r| r.seller_id.as_str())
        .filter(|id| !is_import_source(id))
        .collect();
    let ids: Vec<&str> = ids.into_iter().collect();
    let mut names = HashMap::new();
    for chunk in ids.chunks(PHOTO_CHUNK) {
        let partners: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT id, name FROM "Seller" WHERE id = ANY($1) AND "officialPartner""#,
        )
        .bind(chunk)
        .fetch_all(db)
        .await?;
        names.extend(
            partners
                .into_iter()
                .map(|(id, name)| (id, text::trim(&name).to_owned())),
        );
    }
    Ok(names)
}

/// The line written for each computed snapshot.
fn summary(index: &RentIndex, rows: usize, candidates: usize, ms: u128) -> String {
    let sources: Vec<&str> = index
        .sources
        .iter()
        .map(|s| match s {
            RentSource::Import { name } if name.is_empty() => "import",
            RentSource::Partner { name } if name.is_empty() => "partner",
            RentSource::Import { name } | RentSource::Partner { name } => name,
            RentSource::Members => "members",
        })
        .collect();
    let sources = if sources.is_empty() {
        "none".to_owned()
    } else {
        sources.join(" + ")
    };
    let cross = index.excluded.get("crossPosted").copied().unwrap_or(0.0);
    format!(
        "[hcmc-rent-index] snapshot v{}: {rows} rows, {candidates} photo candidates, {cross} cross-posts, sources {sources}, {ms} ms",
        index.rules_version
    )
}

/// The reads one after another, not in one transaction.
async fn compute(db: &Db, scope: &dyn ScopeSource) -> Result<RentIndex, LoadError> {
    let started = Instant::now();
    let rows = read_rows(db, &scope.listing_scope().await?).await?;
    let candidates = dedupe_candidate_ids(&rows);
    let mut photos = HashMap::new();
    for chunk in candidates.chunks(PHOTO_CHUNK) {
        read_photos(db, &scope.listing_scope().await?, chunk, &mut photos).await?;
    }
    let partners = read_partners(db, &rows).await?;
    // The time of the snapshot is taken after all the reads.
    let now = DbTime::now().millis() as f64;
    let index = compute_rent_index(&rows, &photos, now, &partners);
    tracing::info!(
        "{}",
        summary(
            &index,
            rows.len(),
            candidates.len(),
            started.elapsed().as_millis()
        )
    );
    Ok(index)
}

#[cfg(test)]
#[path = "hcmc_rent_index_load_rent_index_tests.rs"]
mod tests;
