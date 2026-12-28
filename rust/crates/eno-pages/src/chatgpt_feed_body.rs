//! `src/lib/chatgpt-feed-body.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. The ChatGPT feed, built once an hour for both of
//! its addresses. Also what the five feed routes share: their settings, the goods query and the edition's scope in SQL.
//!
//! Rows with the same `postedAt` come by id (DECISIONS 5); TypeScript left their order open.
#![warn(clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use eno_base::{
    edition::{Edition, EditionConfig},
    eno_run_sellers::ENO_RUN_SELLER_IDS,
};
use eno_core::{
    cx::Cx,
    edition_scope::{EditionScope, ListingScope, ScopeError},
};
use eno_db::{Db, DbError};
use eno_listings::{
    product_feed::{FEED_EXCLUDED_PRICE_UNITS, feed_categories, feed_listing_types, row_loop},
    serialize::{FEED_COLUMNS, FEED_FROM, FeedRow, serialize_feed_listing},
};
use indexmap::IndexMap;
use js_compat::json;
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use tokio::{sync::OnceCell, time::Instant};

use crate::chatgpt_feed::{ChatgptRow, chatgpt_feed_item};

const BODY_TTL: Duration = Duration::from_secs(3600);

/// Why a feed answers 500. Never an unscoped feed: a scope that cannot be read is an error.
#[derive(Clone, Debug)]
pub enum FeedError {
    /// The server was started without a usable edition.
    Edition,
    Scope(ScopeError),
    Db(Arc<DbError>),
    /// `Listing.images` is no list, or holds what the XML or CSV writer cannot take; TypeScript throws there.
    BadImages,
}

impl std::fmt::Display for FeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Edition => f.write_str("the edition settings are not usable"),
            Self::Scope(error) => write!(f, "{error}"),
            Self::Db(error) => write!(f, "{error}"),
            Self::BadImages => f.write_str("Listing.images cannot be written"),
        }
    }
}

impl From<DbError> for FeedError {
    fn from(error: DbError) -> Self {
        Self::Db(Arc::new(error))
    }
}

impl From<sqlx::Error> for FeedError {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

/// `excluded[reason] += 1`, the reasons in the order they first came up.
pub(crate) type Excluded = IndexMap<&'static str, u64>;

/// The `X-Feed-Excluded` header, and the log line when something was left out.
pub(crate) fn tally(feed: &'static str, excluded: &Excluded, eligible: usize) -> String {
    let text = json::stringify(excluded).unwrap_or_else(|_| "{}".to_owned());
    if !excluded.is_empty() {
        tracing::info!("{feed}: withheld {text} of {eligible} eligible rows");
    }
    text
}

type Flight = Arc<OnceCell<Result<Arc<str>, FeedError>>>;

#[derive(Default)]
struct Variant {
    /// When it was stored, and the body.
    kept: Option<(Instant, Arc<str>)>,
    building: Option<Flight>,
}

/// The kept bodies and the builds in flight, by `exclude_mock`.
#[derive(Default)]
pub struct BodyCache {
    variants: Mutex<HashMap<bool, Variant>>,
}

impl BodyCache {
    fn variants(&self) -> MutexGuard<'_, HashMap<bool, Variant>> {
        self.variants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The kept body, or the one of the build in flight; `build` runs only when there is neither. An empty body is kept
    /// like any other; a failure is not.
    async fn body<F>(
        self: &Arc<Self>,
        db: &Db,
        exclude_mock: bool,
        build: F,
    ) -> Result<Arc<str>, FeedError>
    where
        F: Future<Output = Result<Arc<str>, FeedError>> + Send + 'static,
    {
        let flight = {
            let mut variants = self.variants();
            let variant = variants.entry(exclude_mock).or_default();
            if let Some((at, body)) = &variant.kept
                && at.elapsed() < BODY_TTL
            {
                return Ok(Arc::clone(body));
            }
            Arc::clone(variant.building.get_or_insert_default())
        };
        let bodies = Arc::clone(self);
        // In a task of its own: a caller who leaves does not stop the build the others wait for.
        db.run_to_end(async move {
            let built = flight.get_or_init(|| build).await.clone();
            let mut variants = bodies.variants();
            let variant = variants.entry(exclude_mock).or_default();
            if variant
                .building
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(now, &flight))
            {
                variant.building = None;
            }
            if let Ok(body) = &built {
                variant.kept = Some((Instant::now(), Arc::clone(body)));
            }
            built
        })
        .await
    }

    /// Keeps `body` for `exclude_mock` as if it had been stored `age` ago.
    #[cfg(test)]
    pub(crate) fn put(&self, exclude_mock: bool, body: &str, age: Duration) {
        let at = Instant::now().checked_sub(age);
        let mut variants = self.variants();
        variants.entry(exclude_mock).or_default().kept = at.map(|at| (at, body.into()));
    }
}

/// One cache for the process, as the module's maps were.
static BODIES: LazyLock<Arc<BodyCache>> = LazyLock::new(Arc::default);

/// What a feed route holds from the start of the server.
#[derive(Clone)]
pub struct FeedSettings {
    edition: Option<EditionConfig>,
    scope: Arc<OnceLock<EditionScope>>,
    bodies: Arc<BodyCache>,
}

impl FeedSettings {
    /// From the real environment and not from `Config`, which drops empty values: an empty `HIDDEN_DESK_OWNER_EMAILS`
    /// must refuse, not fall back to the desk lists.
    #[must_use]
    pub fn from_env() -> Self {
        let edition = EditionConfig::from_env(|name| std::env::var(name).ok());
        if let Err(error) = &edition {
            tracing::error!(%error, "the feeds cannot be served");
        }
        Self::new(edition.ok(), Arc::clone(&BODIES))
    }

    #[must_use]
    pub fn new(edition: Option<EditionConfig>, bodies: Arc<BodyCache>) -> Self {
        Self {
            edition,
            scope: Arc::default(),
            bodies,
        }
    }

    #[must_use]
    pub fn state(&self, cx: &Cx) -> FeedState {
        let scope = self.edition.as_ref().map(|edition| {
            let new = || EditionScope::new(cx.db.clone(), edition);
            self.scope.get_or_init(new).clone()
        });
        // `NEXT_PUBLIC_APP_URL || 'https://eno.vn'`; `Config` has no empty values.
        let host = cx.config.get("NEXT_PUBLIC_APP_URL");
        FeedState {
            db: cx.db.clone(),
            scope,
            host: host.unwrap_or("https://eno.vn").into(),
            bodies: Arc::clone(&self.bodies),
        }
    }
}

/// What a build reads.
#[derive(Clone)]
pub struct FeedState {
    pub(crate) db: Db,
    scope: Option<EditionScope>,
    pub(crate) host: Arc<str>,
    bodies: Arc<BodyCache>,
}

#[derive(Clone, Debug)]
pub struct ChatgptCtx<'a> {
    pub host: &'a str,
    pub brand_name: Option<&'a str>,
    pub exclude_mock: bool,
}

impl FeedState {
    /// What `scopedListingWhere` adds: the desks' sellers and the teachers' category.
    pub(crate) async fn scope(&self) -> Result<ListingScope, FeedError> {
        let scope = self.scope.as_ref().ok_or(FeedError::Edition)?;
        let read = scope.scoped_listing(None, false).await;
        read.map_err(FeedError::Scope)
    }
}

/// [`ListingScope`] on a query over `"Listing" l`.
pub(crate) fn push_scope(q: &mut QueryBuilder<Postgres>, scope: &ListingScope) {
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.r#in {
            q.push(r#" AND l."sellerId" = ANY("#);
            q.push_bind(ids.clone()).push(")");
        }
        if let Some(ids) = &seller.not_in {
            q.push(r#" AND l."sellerId" <> ALL("#);
            q.push_bind(ids.clone()).push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        q.push(r#" AND l."categoryId" <> "#);
        q.push_bind(category.clone());
    }
}

fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

/// Which goods feed reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goods {
    Google,
    /// Keeps the affiliate rows and the shops with a Buy button: Meta takes a page that sends the buyer on.
    Meta,
    /// Google's rows, each with its shop's name.
    Chatgpt,
}

/// ⛔ Never a LIMIT: a listing that is missing from a feed is taken off sale by the platform.
pub(crate) async fn goods_rows(st: &FeedState, feed: Goods) -> Result<Vec<PgRow>, FeedError> {
    let scope = st.scope().await?;
    let mut q = QueryBuilder::<Postgres>::new("SELECT ");
    q.push(FEED_COLUMNS);
    if feed == Goods::Chatgpt {
        q.push(r#", s.id AS "seller.id", s.name AS "seller.name""#);
    }
    q.push(" FROM ").push(FEED_FROM);
    if feed == Goods::Chatgpt {
        q.push(r#" JOIN "Seller" s ON s.id = l."sellerId""#);
    }
    q.push(" WHERE l.verified = true AND l.status = 'active'");
    if feed != Goods::Meta {
        q.push(r#" AND l."affiliateUrl" IS NULL AND l."sellerId" <> ALL("#);
        q.push_bind(owned(&ENO_RUN_SELLER_IDS)).push(")");
    }
    q.push(r#" AND l."listingType" = ANY("#);
    q.push_bind(owned(feed_listing_types(Edition::Marketplace)));
    q.push(") AND c.slug = ANY(");
    q.push_bind(owned(feed_categories(Edition::Marketplace)));
    q.push(r#") AND l."priceUnit" <> ALL("#);
    q.push_bind(owned(&FEED_EXCLUDED_PRICE_UNITS)).push(")");
    push_scope(&mut q, &scope);
    q.push(r#" ORDER BY l."postedAt" DESC, l.id"#);
    Ok(q.build().fetch_all(&st.db).await?)
}

/// Slug to name for the brands of these rows.
pub(crate) async fn brand_names<'a>(
    st: &FeedState,
    slugs: impl Iterator<Item = Option<&'a str>>,
) -> Result<HashMap<String, String>, FeedError> {
    let mut slugs: Vec<String> = slugs
        .flatten()
        .filter(|slug| !slug.is_empty())
        .map(str::to_owned)
        .collect();
    slugs.sort_unstable();
    slugs.dedup();
    if slugs.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT slug, name FROM "Brand" WHERE slug = ANY($1)"#,
    )
    .bind(slugs)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The lines of the feed: one bad row is withheld, never the whole catalogue.
fn lines(
    rows: Vec<(FeedRow, String, String)>,
    brands: &HashMap<String, String>,
    host: &str,
    exclude_mock: bool,
) -> (String, Excluded) {
    let mut body = String::new();
    let mut excluded = Excluded::new();
    for (row, seller_id, seller_name) in rows {
        let item = serialize_feed_listing(row)
            .map_err(|_| "row_error")
            .and_then(|listing| {
                let brand_slug = listing.brand_slug.as_deref();
                let ctx = ChatgptCtx {
                    host,
                    brand_name: brand_slug
                        .and_then(|slug| brands.get(slug))
                        .map(String::as_str),
                    exclude_mock,
                };
                let row = ChatgptRow {
                    listing,
                    seller_id,
                    seller_name,
                };
                let item = chatgpt_feed_item(&row, &ctx)?;
                json::stringify(&item).map_err(|_| "row_error")
            });
        match item {
            Ok(line) => {
                body.push_str(&line);
                body.push('\n');
            }
            Err(reason) => *excluded.entry(reason).or_insert(0) += 1,
        }
    }
    (body, excluded)
}

async fn build_body(st: &FeedState, exclude_mock: bool) -> Result<Arc<str>, FeedError> {
    let rows = goods_rows(st, Goods::Chatgpt).await?;
    let rows = rows
        .iter()
        .map(|row| {
            Ok((
                FeedRow::from_row(row)?,
                row.try_get("seller.id")?,
                row.try_get("seller.name")?,
            ))
        })
        .collect::<Result<Vec<(FeedRow, String, String)>, sqlx::Error>>()?;
    let brands = brand_names(st, rows.iter().map(|r| r.0.brand_slug.as_deref())).await?;
    let eligible = rows.len();
    let host = Arc::clone(&st.host);
    let (body, excluded) = row_loop(move || lines(rows, &brands, &host, exclude_mock)).await?;
    tally("chatgpt-feed", &excluded, eligible);
    Ok(body.into())
}

/// The feed body for `exclude_mock`, from the hour-long cache or one shared build.
///
/// # Errors
/// [`FeedError`], the same one for every caller that waited for the build.
pub async fn chatgpt_feed_body(st: &FeedState, exclude_mock: bool) -> Result<Arc<str>, FeedError> {
    let own = st.clone();
    let build = async move { build_body(&own, exclude_mock).await };
    st.bodies.body(&st.db, exclude_mock, build).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "chatgpt_feed_body_tests.rs"]
mod tests;
