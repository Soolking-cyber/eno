//! `src/lib/model-pages.ts`: which models have a price page (`/price/<slug>`, `/gia/<slug>`), and the asking band of one.
//!
//! One [`ModelPages`] for the process; the index is read once an hour. The pages themselves stay in Next (decision 9), and with them
//! `loadModelPage`, `modelPageMetadata`, `modelProductLd` and `guideModel`.
//!
//! A model page shows what the feed finds for `type=sell&priceMin=1` with its category, subcategory, brand and model. The parameters are
//! always these, so their SQL stands here ([`live!`] and [`ONE_MODEL`]). ⛔ It must stay what `build_feed_filters` makes of them: live,
//! verified, inside the edition's scope, without the teachers.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use eno_base::{
    feed_taxonomy::ACCESSORY_SHELVES, fold::fold, goods_surface::is_goods_category,
    retired_categories::is_retired_nav_category, taxonomy::POST_HIDDEN_ON_MARKETPLACE,
};
use eno_core::edition_scope::{EditionScope, ListingScope, ScopeError, SellerFilter};
use eno_db::{Db, DbError, DbTime};
use js_compat::{
    number,
    order::{Collation, LocaleOrder, compare_utf16},
    text,
};
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::{
    iphone_18_vietnam_lowest_prices::{IPHONE_18_MODELS, IPHONE_DUO_MODEL},
    price_fallback::FALLBACK_MIN_SELLERS,
    price_guidance::{BELOW_CREDIBLE_FRACTION, percentile_cont},
    price_stat::{PRICE_STAT_MAX_SPREAD, PRICE_STAT_MIN_SAMPLE},
};

/// A highest price above this many times P75 is a typing error.
const HIGH_CREDIBLE_MULTIPLE: f64 = 2.0;
const INDEX_TTL: Duration = Duration::from_secs(3600);

/// Apple's models with a page written by hand (`/iphone-18-vietnam`).
const HANDWRITTEN: [&str; 3] = [IPHONE_18_MODELS[0], IPHONE_18_MODELS[1], IPHONE_DUO_MODEL];

/// The product lines of a brand, and the spelling each other spelling of a model is folded onto.
#[derive(Debug, Deserialize)]
pub struct BrandLineage {
    pub lines: Vec<String>,
    pub aliases: HashMap<String, String>,
}

/// `MODEL_LINEAGE` of `src/generated/model-lineage.ts`, by the slug of the brand. The file is compiled in and a test reads it.
pub static MODEL_LINEAGE: LazyLock<HashMap<String, BrandLineage>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/model-lineage.json")).unwrap_or_else(
        |error| {
            tracing::error!(%error, "model-lineage.json");
            HashMap::new()
        },
    )
});

/// `canonicalModel`: the one spelling of a model, or the model itself.
#[must_use]
pub fn canonical_model<'a>(brand_slug: &str, model: &'a str) -> &'a str {
    let brand = MODEL_LINEAGE.get(brand_slug);
    brand
        .and_then(|brand| brand.aliases.get(model))
        .map_or(model, String::as_str)
}

/// `modelSpellings`: every stored spelling of a canonical model, that one first.
#[must_use]
pub fn model_spellings<'a>(brand_slug: &str, canonical: &'a str) -> Vec<&'a str> {
    let brand = MODEL_LINEAGE.get(brand_slug);
    let aliases = brand.into_iter().flat_map(|brand| &brand.aliases);
    let others = aliases.filter(|(_, to)| *to == canonical);
    let mut others: Vec<&str> = others.map(|(raw, _)| raw.as_str()).collect();
    others.sort_unstable();
    others.insert(0, canonical);
    others
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelPageLang {
    En,
    Vi,
}

/// "iPhone 13" of Apple is "Apple iPhone 13"; "Honda Wave" of Honda stays.
#[must_use]
pub fn model_page_name(brand_name: &str, model: &str) -> String {
    let rest = fold(model);
    let named = rest
        .strip_prefix(&fold(brand_name))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
    if named {
        model.to_owned()
    } else {
        format!("{brand_name} {model}")
    }
}

/// Empty for a name without a Latin letter or digit.
#[must_use]
pub fn model_page_slug(name: &str) -> String {
    let spelled = fold(name).replace('+', "-plus");
    let words = spelled.split(|c: char| !matches!(c, 'a'..='z' | '0'..='9'));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let mut slug = words.join("-");
    slug.truncate(80);
    slug.truncate(slug.trim_end_matches('-').len());
    slug
}

#[must_use]
pub fn model_page_path(slug: &str, lang: ModelPageLang) -> String {
    format!("{}/{slug}", model_hub_path(lang))
}

/// The page that lists all of them.
#[must_use]
pub const fn model_hub_path(lang: ModelPageLang) -> &'static str {
    match lang {
        ModelPageLang::En => "/price",
        ModelPageLang::Vi => "/gia",
    }
}

/// A shelf of things with an asking price of their own. A case carries the model of the phone it is made for.
#[must_use]
pub fn model_shelf_ok(category: &str, subcategory: &str) -> bool {
    let shelf = format!("{category}/{subcategory}");
    is_goods_category(Some(category))
        && !is_retired_nav_category(Some(category))
        && category != "tickets-travel"
        && !ACCESSORY_SHELVES.contains(&subcategory)
        && !POST_HIDDEN_ON_MARKETPLACE.contains(&shelf.as_str())
}

/// What the band reads of a listing.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct PriceRow {
    pub price: f64,
    pub currency: String,
    pub seller_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AskingBand {
    pub n: usize,
    pub sellers: usize,
    pub p25: f64,
    pub p75: f64,
    pub low: f64,
    pub high: f64,
    /// Enough listings of enough sellers, close enough together, to speak of a market.
    pub claim: bool,
    /// The lowest and the highest price are no bait and no typing error.
    pub ld_low: bool,
    pub ld_high: bool,
}

fn at_least(count: usize, least: i64) -> bool {
    usize::try_from(least).is_ok_and(|least| count >= least)
}

/// `askingBand`: as the nightly price statistics count. `None` without a row, or with one in another currency than the dong.
#[must_use]
pub fn asking_band<'a>(rows: impl IntoIterator<Item = &'a PriceRow>) -> Option<AskingBand> {
    let (mut prices, mut sellers) = (Vec::new(), HashSet::new());
    for row in rows {
        if row.currency != "₫" {
            return None;
        }
        prices.push(row.price);
        sellers.insert(row.seller_id.as_str());
    }
    prices.sort_by(f64::total_cmp);
    let (&low, &high) = (prices.first()?, prices.last()?);
    let p25 = number::round(percentile_cont(&prices, 0.25));
    let p75 = number::round(percentile_cont(&prices, 0.75));
    Some(AskingBand {
        n: prices.len(),
        sellers: sellers.len(),
        p25,
        p75,
        low,
        high,
        claim: at_least(prices.len(), PRICE_STAT_MIN_SAMPLE)
            && p75 <= p25 * PRICE_STAT_MAX_SPREAD as f64
            && at_least(sellers.len(), FALLBACK_MIN_SELLERS),
        ld_low: low >= (p25 * BELOW_CREDIBLE_FRACTION).ceil(),
        ld_high: high <= HIGH_CREDIBLE_MULTIPLE * p75,
    })
}

/// What the index reads of a listing.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct IndexRow {
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub subcategory_slug: Option<String>,
    pub category: String,
    #[sqlx(flatten)]
    pub price: PriceRow,
    /// No `affiliateUrl`: a listing of our own.
    pub own: bool,
    pub updated_at: DbTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPageEntry {
    pub slug: String,
    pub brand_slug: String,
    pub brand_name: String,
    pub model: String,
    pub name: String,
    pub category_slug: String,
    pub subcategory_slug: String,
    /// The listings on the model's shelf, and those of them that are our own.
    pub n: usize,
    pub own: usize,
    pub claim: bool,
    /// The last change of a listing of our own.
    pub lastmod: Option<DbTime>,
}

/// The pages, by slug and by brand and model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPageIndex {
    by_slug: HashMap<String, ModelPageEntry>,
    by_key: HashMap<String, String>,
}

fn key_of(brand_slug: &str, model: &str) -> String {
    format!("{brand_slug}|{model}")
}

/// A name that `?model=` reads back unchanged.
fn is_clean(model: &str) -> bool {
    !model.is_empty() && model == text::trim(model) && model != "all"
}

/// A row of the index with the four words that place it, and `None` for a row that belongs on no page.
fn placed(row: &IndexRow) -> Option<(&str, &str, &str, &str)> {
    let brand = row.brand_slug.as_deref()?;
    let model = row.model.as_deref().filter(|model| is_clean(model))?;
    let subcategory = row.subcategory_slug.as_deref().filter(|s| !s.is_empty())?;
    model_shelf_ok(&row.category, subcategory).then_some((brand, model, &row.category, subcategory))
}

/// `buildModelPageIndex`: each brand and model with its largest shelf. `brands` are pairs of slug and name. Two models that read as one
/// name get no page, neither of them, until the lineage folds them.
#[must_use]
pub fn build_model_page_index(rows: &[IndexRow], brands: &[(String, String)]) -> ModelPageIndex {
    type Shelves<'a> = HashMap<String, Vec<&'a IndexRow>>;
    let names: HashMap<&str, &str> = brands
        .iter()
        .map(|(slug, name)| (slug.as_str(), name.as_str()))
        .collect();
    let mut groups: HashMap<String, Shelves<'_>> = HashMap::new();
    for row in rows {
        let Some((brand, model, category, subcategory)) = placed(row) else {
            continue;
        };
        let model = canonical_model(brand, model);
        if brand.is_empty()
            || !names.contains_key(brand)
            || (brand == "apple" && HANDWRITTEN.contains(&model))
        {
            continue;
        }
        let shelves = groups.entry(key_of(brand, model)).or_default();
        let shelf = shelves.entry(format!("{category}/{subcategory}"));
        shelf.or_default().push(row);
    }
    let mut groups: Vec<(String, Shelves<'_>)> = groups.into_iter().collect();
    groups.sort_by(|(a, _), (b, _)| compare_utf16(a, b));

    let mut by_slug: HashMap<String, ModelPageEntry> = HashMap::new();
    let mut contested: HashSet<String> = HashSet::new();
    for (key, shelves) in &groups {
        let home = shelves.iter().min_by(|(a, x), (b, y)| {
            let larger = y.len().cmp(&x.len());
            larger.then_with(|| compare_utf16(a, b))
        });
        let Some((_, home)) = home else { continue };
        let Some((brand, _, category, subcategory)) = home.first().and_then(|row| placed(row))
        else {
            continue;
        };
        let model = key.split_once('|').map_or("", |(_, model)| model);
        let Some(brand_name) = names.get(brand).filter(|_| is_clean(model)) else {
            continue;
        };
        let name = model_page_name(brand_name, model);
        let slug = model_page_slug(&name);
        if slug.is_empty() || contested.contains(&slug) {
            continue;
        }
        let place = match by_slug.entry(slug.clone()) {
            Entry::Vacant(place) => place,
            Entry::Occupied(first) => {
                let (slug, first) = first.remove_entry();
                tracing::warn!(
                    slug,
                    first = first.model,
                    second = model,
                    "[model-pages] slug collision"
                );
                contested.insert(slug);
                continue;
            }
        };
        let own = home.iter().filter(|row| row.own);
        place.insert(ModelPageEntry {
            slug,
            brand_slug: brand.to_owned(),
            brand_name: (*brand_name).to_owned(),
            model: model.to_owned(),
            name,
            category_slug: category.to_owned(),
            subcategory_slug: subcategory.to_owned(),
            n: home.len(),
            own: own.clone().count(),
            claim: asking_band(home.iter().map(|row| &row.price)).is_some_and(|band| band.claim),
            lastmod: own.map(|row| row.updated_at).max(),
        });
    }
    let by_key = by_slug.values();
    let by_key = by_key.map(|page| (key_of(&page.brand_slug, &page.model), page.slug.clone()));
    ModelPageIndex {
        by_key: by_key.collect(),
        by_slug,
    }
}

/// A listing, as [`ModelPageIndex::slug_for`] asks about it.
#[derive(Clone, Copy, Debug)]
pub struct ListingOfModel<'a> {
    pub brand_slug: Option<&'a str>,
    pub model: Option<&'a str>,
    pub category_slug: &'a str,
    pub subcategory_slug: Option<&'a str>,
    pub listing_type: &'a str,
    pub status: &'a str,
}

impl ListingOfModel<'_> {
    /// `brand|model` in its one spelling; `None` for a listing that no price page can hold.
    fn key(&self) -> Option<String> {
        let brand = self.brand_slug.filter(|brand| !brand.is_empty())?;
        let model = self.model.filter(|model| !model.is_empty())?;
        (self.status == "active" && self.listing_type == "sell")
            .then(|| key_of(brand, canonical_model(brand, model)))
    }
}

impl ModelPageIndex {
    /// `bySlug.get(slug)`
    #[must_use]
    pub fn page(&self, slug: &str) -> Option<&ModelPageEntry> {
        self.by_slug.get(slug)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.by_slug.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_slug.is_empty()
    }

    /// The pages the sitemap has, by slug: a market, and enough listings of our own.
    #[must_use]
    pub fn submittable(&self) -> Vec<&ModelPageEntry> {
        let pages = self.by_slug.values();
        let mut pages: Vec<&ModelPageEntry> = pages
            .filter(|page| page.claim && at_least(page.own, PRICE_STAT_MIN_SAMPLE))
            .collect();
        pages.sort_by(|a, b| a.slug.cmp(&b.slug));
        pages
    }

    /// The same pages by name, for `/brands`.
    #[must_use]
    pub fn linked(&self) -> Vec<&ModelPageEntry> {
        by_name(self.submittable())
    }

    /// Those of the same pages that `keep` accepts, the fullest first and then by name, at most `take`.
    #[must_use]
    pub fn pages_where(
        &self,
        keep: impl Fn(&ModelPageEntry) -> bool,
        take: usize,
    ) -> Vec<&ModelPageEntry> {
        let mut pages = self.linked();
        pages.retain(|page| keep(page));
        pages.sort_by_key(|page| Reverse(page.n));
        pages.truncate(take);
        pages
    }

    /// The page of a live listing for sale that stands on its model's shelf, if the page names a price.
    #[must_use]
    pub fn slug_for(&self, listing: ListingOfModel<'_>) -> Option<&str> {
        let page = self.page(self.by_key.get(&listing.key()?)?)?;
        let there = page.claim
            && page.category_slug == listing.category_slug
            && Some(page.subcategory_slug.as_str()) == listing.subcategory_slug;
        there.then_some(page.slug.as_str())
    }
}

/// `a.name.localeCompare(b.name, 'en')`; equal names stay in their order.
fn by_name(mut pages: Vec<&ModelPageEntry>) -> Vec<&ModelPageEntry> {
    if let Some(order) = LocaleOrder::new(Collation::Default) {
        pages.sort_by(|a, b| order.compare(&a.name, &b.name));
    }
    pages
}

/// A page of the sitemap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmittedModelPage {
    pub slug: String,
    pub lastmod: Option<DbTime>,
}

/// A link to a price page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedModelPage {
    pub slug: String,
    pub name: String,
}

/// The feed's filters for `type=sell&priceMin=1`. $1 to $3 are the edition's scope.
macro_rules! live {
    () => {
        r#""Listing" l WHERE l.verified AND l.status = 'active' AND l."listingType" = 'sell' AND l.price >= 1 AND ($1::text[] IS NULL OR l."sellerId" = ANY($1)) AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2)) AND ($3::text IS NULL OR l."categoryId" <> $3)"#
    };
}

// The rows are counted and sorted here, so no order is asked for.
const INDEX_ROWS: &str = concat!(
    r#"SELECT l."brandSlug", l.model, l."subcategorySlug", c.slug AS category, l.price, l.currency, l."sellerId", l."affiliateUrl" IS NULL AS own, l."updatedAt" FROM "Category" c, "#,
    live!(),
    r#" AND c.id = l."categoryId" AND l."brandSlug" IS NOT NULL AND l.model IS NOT NULL AND l."subcategorySlug" IS NOT NULL"#
);
const BRANDS: &str =
    r#"SELECT slug, name FROM "Brand" WHERE status = 'active' AND slug = ANY($1) ORDER BY id"#;
const ONE_MODEL: &str = concat!(
    r#"SELECT l.price, l.currency, l."sellerId" FROM "#,
    live!(),
    r#" AND l."categoryId" = (SELECT id FROM "Category" WHERE slug = $4) AND l."subcategorySlug" = $5 AND l."brandSlug" = $6 AND l.model = ANY($7)"#
);

/// The ids of a [`ListingScope`] as [`live!`] binds them.
fn bound(scope: &ListingScope) -> (Option<&[String]>, Option<&[String]>, Option<&str>) {
    // Field by field: one that is added later must not be left out here.
    let ListingScope {
        seller,
        category_not,
    } = scope;
    let (only, hidden) = seller
        .as_ref()
        .map_or((None, None), |SellerFilter { r#in, not_in }| {
            (r#in.as_deref(), not_in.as_deref())
        });
    (only, hidden, category_not.as_deref())
}

type Loaded = Result<Arc<ModelPageIndex>, ScopeError>;

#[derive(Debug)]
struct Memo {
    started: Instant,
    index: Arc<OnceCell<Loaded>>,
}

/// Cheap to clone; all clones are one memory.
#[derive(Clone, Debug)]
pub struct ModelPages {
    db: Db,
    scope: EditionScope,
    keep: Duration,
    memo: Arc<Mutex<Option<Memo>>>,
}

impl ModelPages {
    #[must_use]
    pub fn new(db: Db, scope: EditionScope) -> Self {
        Self {
            db,
            scope,
            keep: INDEX_TTL,
            memo: Arc::default(),
        }
    }

    fn memo(&self) -> MutexGuard<'_, Option<Memo>> {
        self.memo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `modelPageIndex`: an hour old at most, counted from the start of the read. Callers at the same time share one read, and its failure;
    /// a failure is not kept.
    ///
    /// # Errors
    /// When the edition's scope cannot be resolved, or the database fails.
    pub async fn model_page_index(&self) -> Result<Arc<ModelPageIndex>, ScopeError> {
        let cell = {
            let mut memo = self.memo();
            match &*memo {
                Some(kept) if kept.started.elapsed() < self.keep => Arc::clone(&kept.index),
                _ => {
                    let index = Arc::default();
                    *memo = Some(Memo {
                        started: Instant::now(),
                        index: Arc::clone(&index),
                    });
                    index
                }
            }
        };
        let loaded = cell.get_or_init(|| self.load()).await.clone();
        if loaded.is_err() {
            let mut memo = self.memo();
            if memo
                .as_ref()
                .is_some_and(|kept| Arc::ptr_eq(&kept.index, &cell))
            {
                *memo = None;
            }
        }
        loaded
    }

    async fn load(&self) -> Loaded {
        let scope = self.scope.scoped_listing(None, false).await?;
        let (only, hidden, teachers) = bound(&scope);
        let rows: Vec<IndexRow> = sqlx::query_as(INDEX_ROWS)
            .bind(only)
            .bind(hidden)
            .bind(teachers)
            .fetch_all(&self.db)
            .await
            .map_err(DbError::from)?;
        let slugs: HashSet<&str> = rows
            .iter()
            .filter_map(|r| r.brand_slug.as_deref())
            .collect();
        let brands: Vec<(String, String)> = sqlx::query_as(BRANDS)
            .bind(slugs.into_iter().collect::<Vec<_>>())
            .fetch_all(&self.db)
            .await
            .map_err(DbError::from)?;
        Ok(Arc::new(build_model_page_index(&rows, &brands)))
    }

    /// `submittableModelPages`
    ///
    /// # Errors
    /// As [`ModelPages::model_page_index`].
    pub async fn submittable_model_pages(&self) -> Result<Vec<SubmittedModelPage>, ScopeError> {
        let index = self.model_page_index().await?;
        let pages = index.submittable().into_iter();
        let submitted = pages.map(|page| SubmittedModelPage {
            slug: page.slug.clone(),
            lastmod: page.lastmod,
        });
        Ok(submitted.collect())
    }

    /// `linkedModelPages`
    ///
    /// # Errors
    /// As [`ModelPages::model_page_index`].
    pub async fn linked_model_pages(&self) -> Result<Vec<LinkedModelPage>, ScopeError> {
        let index = self.model_page_index().await?;
        let pages = index.linked().into_iter();
        let linked = pages.map(|page| LinkedModelPage {
            slug: page.slug.clone(),
            name: page.name.clone(),
        });
        Ok(linked.collect())
    }

    /// `modelPagesWhere`
    ///
    /// # Errors
    /// As [`ModelPages::model_page_index`].
    pub async fn model_pages_where(
        &self,
        keep: impl Fn(&ModelPageEntry) -> bool,
        take: usize,
    ) -> Result<Vec<ModelPageEntry>, ScopeError> {
        let index = self.model_page_index().await?;
        Ok(index.pages_where(keep, take).into_iter().cloned().collect())
    }

    /// `modelPageSlugFor`. A listing that can have no page asks for no index.
    ///
    /// # Errors
    /// As [`ModelPages::model_page_index`].
    pub async fn model_page_slug_for(
        &self,
        listing: ListingOfModel<'_>,
    ) -> Result<Option<String>, ScopeError> {
        if listing.key().is_none() {
            return Ok(None);
        }
        let index = self.model_page_index().await?;
        Ok(index.slug_for(listing).map(str::to_owned))
    }

    /// `loadModelBand`: the band of what one page shows now. One statement, and nothing is remembered.
    ///
    /// # Errors
    /// As [`ModelPages::model_page_index`].
    pub async fn load_model_band(
        &self,
        page: &ModelPageEntry,
    ) -> Result<Option<AskingBand>, ScopeError> {
        let scope = self.scope.scoped_listing(None, false).await?;
        let (only, hidden, teachers) = bound(&scope);
        let rows: Vec<PriceRow> = sqlx::query_as(ONE_MODEL)
            .bind(only)
            .bind(hidden)
            .bind(teachers)
            .bind(&page.category_slug)
            .bind(&page.subcategory_slug)
            .bind(&page.brand_slug)
            .bind(model_spellings(&page.brand_slug, &page.model))
            .fetch_all(&self.db)
            .await
            .map_err(DbError::from)?;
        Ok(asking_band(&rows))
    }
}

#[cfg(test)]
#[path = "model_pages_tests.rs"]
mod tests;
