//! `src/lib/facet-counts.ts`; unit `shared:lib#16`, note `shared-lib-16.md`.
//!
//! The number on every chip of the feed: how many listings a tap on it would show. One rule for every rail: all the other filters stay,
//! the rail's own one is released, and the feed's own builder makes the filter from what is left.
//!
//! The feed's builder, the edition's scope and the SQL of a [`ListingWhere`] are other units' work, so they come in through
//! [`FacetSource`]; the statements around that SQL are [`read_groups`], [`read_count`] and [`read_categories`].

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use crate::question::Mark;
use eno_base::{
    attr_match::{AttrMatcher, AttrRow, RENTAL_PERIOD_FACET_KEY, attr_filters_from, view_scope},
    district_canonical::{longer_spellings, text_matches},
    district_match::search_widened,
    district_query::infer_district_from_query,
    listing_where::{Column, ListingWhere, Scalar, Test},
    multi_facet::{MULTI_SEP, multi_facet_values},
    posted_filter::{POSTED_FACET_KEY, posted_cutoff, posted_now},
    province_match::matches_province_row,
    rental_homes::HOMES_ONLY_PARAM_KEY,
    taxonomy::{
        CATEGORY_BY_SLUG, CategoryDef, FacetDef, LISTING_TYPES, ListingType, RangeColumn,
        category_has_brand, facets_for, range_facets_for, subcategories_for, types_for,
    },
    teachers_constants::TEACHERS_CATEGORY_SLUG,
    video_filter::{VIDEO_FACET_KEY, VIDEO_FACET_ON, video_filter_on},
};
use eno_core::edition_scope::{ListingScope, ScopeError};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use futures_util::future::{FutureExt, Shared};
use indexmap::IndexMap;
use js_compat::{json::as_javascript, text, url::Query};
use serde::{Deserialize, Serialize, Serializer, ser::Error as _};
use sqlx::{Postgres, QueryBuilder, Row};
use tokio::sync::Semaphore;

/// `YEAR_BAND_MIN`: where the year slider starts, too.
pub const YEAR_BAND_MIN: i32 = 1990;

const FACET_TTL: Duration = Duration::from_secs(60);
const FACET_CACHE_MAX: usize = 500;
/// Different questions counted at one time. One more gets no numbers, so that the feed keeps its connections.
const FACET_MAX_CONCURRENT: usize = 4;
const CATEGORY_MAP_TTL: Duration = Duration::from_secs(5 * 60);
/// Decision 5: all counts together hold at most this many of the pool's places.
const FAN_OUT: usize = 4;

/// Params of the page, not of the result; `histogram` would switch the price filter off.
const PRESENTATION_PARAMS: [&str; 7] = [
    "offset",
    "limit",
    "lang",
    "sort",
    "histogram",
    "priorityCategory",
    "ids",
];
/// The counts ignore the words, so the words must not make a question of their own.
const TEXT_PARAMS: [&str; 2] = ["q", "match"];

/// What a count releases: the rails, and [`ReleaseKey::Posted`], the base of one rail inside `Attr`. As a dimension to count `Posted`
/// means nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseKey {
    Category,
    Subcategory,
    Brand,
    Model,
    Condition,
    Type,
    Year,
    Area,
    Attr,
    Deal,
    Posted,
}

/// One rail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DimensionCounts {
    /// The chip "All": also the rows that are in none of `values`.
    pub all: i64,
    /// By the value the chip puts into the address. A lookup table, not a list of chips: it also has what only the rows know. Written
    /// with the whole-number keys first, as JavaScript does.
    #[serde(serialize_with = "as_object")]
    pub values: IndexMap<String, i64>,
}

fn as_object<S: Serializer>(values: &IndexMap<String, i64>, s: S) -> Result<S::Ok, S::Error> {
    let values = serde_json::to_value(values).map_err(S::Error::custom)?;
    as_javascript(values).serialize(s)
}

/// A rail that is not there was not counted: no numbers, which is not zero.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacetCounts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<DimensionCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<DimensionCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brand: Option<DimensionCounts>,
    /// Only under a chosen brand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<DimensionCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<DimensionCounts>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub listing_type: Option<DimensionCounts>,
    /// By the value of `range_year`, see [`year_bands`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<DimensionCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<DimensionCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub province: Option<DimensionCounts>,
    /// A rail for each facet of the filter panel, for the view `attr_scope` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attr: Option<IndexMap<String, DimensionCounts>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attr_scope: Option<String>,
    /// The rows that have a value in the column of a slider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_present: Option<IndexMap<&'static str, i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deal: Option<DimensionCounts>,
}

/// One chip of the year rail; `key` is the value of `range_year`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearBand {
    pub key: String,
    pub min: i32,
    pub max: i32,
}

/// The year chips, newest first. They move with the calendar (in UTC, decision 20); the newest reaches next year's models.
#[must_use]
pub fn year_bands(now: DbTime) -> Vec<YearBand> {
    let y = now.as_utc().year();
    let spans = [
        (y - 4, y + 1),
        (y - 9, y - 5),
        (y - 14, y - 10),
        (YEAR_BAND_MIN, y - 15),
    ];
    let kept = spans
        .into_iter()
        .filter(|(min, max)| max >= min && *max >= YEAR_BAND_MIN);
    kept.map(|(min, max)| {
        let min = min.max(YEAR_BAND_MIN);
        let key = format!("{min}-{max}");
        YearBand { key, min, max }
    })
    .collect()
}

/// The chip a stored condition belongs to, as the feed's filter reads it.
#[must_use]
pub fn condition_bucket(condition: Option<&str>) -> Option<&'static str> {
    let condition = text::to_lower_case(condition?);
    let new = condition.contains("new") || condition.contains("mới");
    Some(if new { "new" } else { "used" })
}

#[derive(Deserialize)]
struct District {
    slug: String,
    #[serde(rename = "match", default)]
    spellings: Vec<String>,
}

/// The districts with spellings; "all" has none. A test holds that the file reads.
static DISTRICTS: LazyLock<Vec<District>> = LazyLock::new(|| {
    let file = include_str!("../../../contract/listings-districts.json");
    let mut all: Vec<District> = serde_json::from_str(file).unwrap_or_else(|error| {
        tracing::error!(%error, "listings-districts.json");
        Vec::new()
    });
    all.retain(|d| !d.spellings.is_empty());
    all
});

/// The district chips that find a row, with the feed's own rule. A row can be in two.
#[must_use]
pub fn district_slugs_for(district: Option<&str>, location: Option<&str>) -> Vec<&'static str> {
    let district = district.unwrap_or_default();
    let hay = [district, location.unwrap_or_default()];
    let mut out: Vec<&'static str> = Vec::new();
    for d in DISTRICTS.iter() {
        let named = |spelling: &String| hay.iter().any(|h| text_matches(h, spelling));
        if d.spellings.iter().any(named)
            && !longer_spellings(&d.slug)
                .iter()
                .any(|l| district.contains(l))
        {
            out.push(&d.slug);
        }
    }
    // The search widens some districts to the one they became part of, so a row of that one counts for them too.
    for d in DISTRICTS.iter() {
        if search_widened(&d.slug).is_some_and(|wide| out.contains(&wide))
            && !out.contains(&d.slug.as_str())
        {
            out.push(&d.slug);
        }
    }
    out
}

/// The params without the choice of `d` itself, and without what the counts do not depend on.
///
/// `inferred`, `sale` and `intent` are what the feed read out of the words and applied; it is written back, because the words go.
/// `inferred` = `None` when the feed has not decided: then the words are read here.
#[must_use]
pub fn released_params(
    p: &Query,
    d: ReleaseKey,
    inferred: Option<Option<&str>>,
    sale: bool,
    intent: Option<&str>,
) -> Query {
    let mut out = p.clone();
    let mut names: Vec<&str> = match d {
        ReleaseKey::Category => vec![
            "category",
            "subcategory",
            HOMES_ONLY_PARAM_KEY,
            "brand",
            "model",
            "priceMin",
            "priceMax",
        ],
        ReleaseKey::Subcategory => vec!["subcategory", HOMES_ONLY_PARAM_KEY],
        ReleaseKey::Brand | ReleaseKey::Model => vec!["brand", "model"],
        ReleaseKey::Condition => vec!["condition"],
        ReleaseKey::Type => vec!["type"],
        ReleaseKey::Year => vec!["range_year"],
        ReleaseKey::Area => vec!["district", "province", "ward"],
        ReleaseKey::Deal => vec!["deal"],
        ReleaseKey::Attr | ReleaseKey::Posted => Vec::new(),
    };
    let is_posted = |name: &str| name.strip_prefix("attr_") == Some(POSTED_FACET_KEY);
    names.extend(p.iter().map(|(name, _)| name).filter(|name| match d {
        ReleaseKey::Category => name.starts_with("attr_") || name.starts_with("range_"),
        // `posted` filters a column, which the counts in memory cannot do: it stays, but for its own rail.
        ReleaseKey::Attr => name.starts_with("attr_") && !is_posted(name),
        ReleaseKey::Posted => is_posted(name),
        _ => false,
    }));
    for name in names {
        out.delete(name);
    }
    if d != ReleaseKey::Area && matches!(p.get("district"), None | Some("" | "all")) {
        let slug = match inferred {
            Some(decided) => decided,
            None => infer_district_from_query(p.get("q")).map(|found| found.slug),
        };
        if let Some(slug) = slug.filter(|slug| !slug.is_empty()) {
            out.set("district", slug);
        }
    }
    if d != ReleaseKey::Type {
        if sale {
            out.set("type", ListingType::Sell.as_str());
        }
        if let Some(intent) = intent.filter(|intent| !intent.is_empty()) {
            out.set("type", intent);
        }
    }
    for name in PRESENTATION_PARAMS.into_iter().chain(TEXT_PARAMS) {
        out.delete(name);
    }
    out
}

fn category_of(slug: &str) -> Option<&'static CategoryDef> {
    CATEGORY_BY_SLUG.get(slug).copied()
}

fn is_range(facet: &FacetDef) -> bool {
    facet.kind.as_deref() == Some("range")
}

/// The column of a range facet.
fn range_column(facet: &FacetDef) -> Option<RangeColumn> {
    let range = facet.range.as_ref().filter(|_| is_range(facet));
    range.map(|range| range.column)
}

/// For "All" (`""`) and each subcategory: the params of the filters a tap on it drops, because it does not offer them. `None` when no tap
/// drops any, or the category is unknown.
#[must_use]
pub fn subcategory_drop_plan(p: &Query, category: &str) -> Option<Vec<(String, Vec<String>)>> {
    /// A filter of the category: by the key of its facet, or by its column.
    enum Scoped<'a> {
        Attr(&'a str, String),
        Range(&'a str, &'a str),
    }
    fn offers(facets: &[FacetDef], filter: &Scoped<'_>) -> bool {
        facets.iter().any(|f| match filter {
            Scoped::Attr(_, key) => !is_range(f) && f.key == *key,
            Scoped::Range(_, column) => range_column(f).is_some_and(|c| c.as_str() == *column),
        })
    }

    let category = category_of(category)?;
    let mut seen = HashSet::new();
    let scoped: Vec<Scoped<'_>> = p
        .iter()
        // The first value of a name counts.
        .filter(|(name, _)| seen.insert(*name))
        .filter(|(_, value)| !matches!(*value, "" | "all"))
        .filter_map(|(name, _)| {
            if let Some(key) = name.strip_prefix("attr_") {
                let key = key.chars();
                let key = key.filter(|c| c.is_ascii_alphanumeric() || *c == '_');
                Some(Scoped::Attr(name, key.collect()))
            } else {
                let column = name.strip_prefix("range_")?;
                Some(Scoped::Range(name, column))
            }
        })
        .filter(|filter| offers(&category.facets, filter))
        .collect();
    let subcategories = category.subcategories.iter().map(|s| s.slug.as_str());
    let plan: Vec<(String, Vec<String>)> = std::iter::once("")
        .chain(subcategories)
        .map(|target| {
            let facets = facets_for(&category.slug, Some(target).filter(|t| !t.is_empty()));
            let dropped = scoped.iter().filter(|filter| !offers(&facets, filter));
            let names = dropped.map(|filter| match filter {
                Scoped::Attr(name, _) | Scoped::Range(name, _) => (*name).to_owned(),
            });
            (target.to_owned(), names.collect())
        })
        .collect();
    plan.iter()
        .any(|(_, names)| !names.is_empty())
        .then_some(plan)
}

/// What the filter panel shows for a request.
#[derive(Clone, Debug, PartialEq)]
pub struct AttrView {
    pub scope: String,
    /// The facets with chips; the condition is a rail of its own.
    pub facets: Vec<FacetDef>,
    pub range_columns: Vec<RangeColumn>,
    /// The view offers "Has video".
    pub video: bool,
}

/// `category`, or `priorityCategory`, which the explorer sends instead once a brand is chosen without a model.
fn chosen_category(p: &Query) -> Option<&str> {
    let given = |name| p.get(name).filter(|value| !value.is_empty());
    given("category")
        .or_else(|| given("priorityCategory"))
        .filter(|slug| *slug != "all" && category_of(slug).is_some())
}

/// `None` where the panel has neither chips nor sliders.
#[must_use]
pub fn attr_view(p: &Query) -> Option<AttrView> {
    let category = chosen_category(p)?;
    let subcategory = p.get("subcategory").unwrap_or_default();
    let all = facets_for(
        category,
        Some(subcategory).filter(|s| !matches!(*s, "" | "all")),
    );
    let range_columns: Vec<RangeColumn> = all.iter().filter_map(range_column).collect();
    let facets: Vec<FacetDef> = all
        .into_iter()
        .filter(|f| !is_range(f) && f.key != "condition" && !f.options.is_empty())
        .collect();
    if facets.is_empty() && range_columns.is_empty() {
        return None;
    }
    Some(AttrView {
        scope: view_scope(category, Some(subcategory)),
        video: facets.iter().any(|f| f.key == VIDEO_FACET_KEY),
        facets,
        range_columns,
    })
}

/// The rails of the request's category. Without the subcategories, which the feed has already counted.
#[must_use]
pub fn default_dimensions(p: &Query) -> Vec<ReleaseKey> {
    let mut out = vec![
        ReleaseKey::Category,
        ReleaseKey::Condition,
        ReleaseKey::Type,
        ReleaseKey::Area,
        ReleaseKey::Deal,
    ];
    let Some(category) = chosen_category(p) else {
        return out;
    };
    if attr_view(p).is_some() {
        out.push(ReleaseKey::Attr);
    }
    if category_has_brand(Some(category)) {
        out.push(ReleaseKey::Brand);
        if p.get("brand").is_some_and(|brand| !brand.is_empty()) {
            out.push(ReleaseKey::Model);
        }
    }
    let subcategory = p.get("subcategory").filter(|s| !s.is_empty());
    if range_facets_for(category, subcategory)
        .iter()
        .any(|f| range_column(f) == Some(RangeColumn::Year))
    {
        out.push(ReleaseKey::Year);
    }
    out
}

/// The subcategory rail from counts the caller has: every subcategory of the category is there, if only with 0.
#[must_use]
pub fn subcategory_dimension(
    category: &str,
    all: i64,
    counts: &[(String, i64)],
) -> DimensionCounts {
    let known = subcategories_for(category).iter();
    let mut values: IndexMap<String, i64> = known.map(|s| (s.slug.clone(), 0)).collect();
    values.extend(counts.iter().cloned());
    DimensionCounts { all, values }
}

/// One row of a grouping.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The values of the grouped columns, as text.
    pub keys: Vec<Option<String>>,
    /// `count(*)`
    pub n: i64,
    /// For each column asked for: how many of the rows have a value in it.
    pub present: Vec<i64>,
}

impl Group {
    fn key(&self, at: usize) -> Option<&str> {
        self.keys.get(at)?.as_deref()
    }

    /// The key where JavaScript's `if (key)` takes it.
    fn some_key(&self, at: usize) -> Option<&str> {
        self.key(at).filter(|key| !key.is_empty())
    }

    fn present(&self, at: Option<usize>) -> i64 {
        at.and_then(|at| self.present.get(at))
            .copied()
            .unwrap_or_default()
    }
}

/// What the counts need for one request. The scope and the filters may keep what they looked up for as long as the request lasts.
pub trait FacetSource: Send + Sync + 'static {
    /// `buildFeedFilters(params, { includeTeachers, now }).andFilters` without the clause of the words.
    fn filters(
        &self,
        params: Query,
        include_teachers: bool,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Vec<ListingWhere>, ScopeError>>;

    /// What `scopedListingWhere(where, { teachers })` adds.
    fn scope(&self, teachers: bool) -> BoxFuture<'_, Result<ListingScope, ScopeError>>;

    /// [`read_groups`] with the SQL of `where_`.
    fn groups(
        &self,
        where_: ListingWhere,
        by: &'static [&'static str],
        present: Vec<&'static str>,
    ) -> BoxFuture<'_, Result<Vec<Group>, ScopeError>>;

    /// [`read_count`] with the SQL of `where_`.
    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, ScopeError>>;

    /// [`read_categories`]
    fn categories(&self) -> BoxFuture<'_, Result<Vec<(String, String)>, ScopeError>>;
}

/// `groupBy({ by, where, _count: { _all, ...present } })` over `"Listing"`. The largest group first, then by the keys: TypeScript leaves
/// the order to Postgres.
///
/// # Errors
/// [`DbError`]
pub async fn read_groups(
    db: &Db,
    by: &[&'static str],
    present: &[&'static str],
    push_where: impl FnOnce(&mut QueryBuilder<Postgres>) + Send,
) -> Result<Vec<Group>, DbError> {
    let mut sql = QueryBuilder::new("SELECT ");
    for column in by {
        sql.push('"').push(column).push(r#""::text, "#);
    }
    sql.push("count(*)");
    for column in present {
        sql.push(r#", count(""#).push(column).push(r#"")"#);
    }
    sql.push(r#" FROM "Listing" WHERE "#);
    push_where(&mut sql);
    for (before, after) in [(" GROUP BY ", ""), (" ORDER BY count(*) DESC, ", "")] {
        sql.push(before);
        for (at, column) in by.iter().enumerate() {
            let comma = if at == 0 { "" } else { ", " };
            sql.push(comma).push('"').push(column).push('"');
        }
        sql.push(after);
    }
    let rows = sql.build().fetch_all(db).await?;
    let group = |row: &sqlx::postgres::PgRow| -> Result<Group, sqlx::Error> {
        let n = by.len();
        let keys = (0..n).map(|at| row.try_get(at));
        let counts = (n + 1..=n + present.len()).map(|at| row.try_get(at));
        Ok(Group {
            keys: keys.collect::<Result<_, _>>()?,
            n: row.try_get(n)?,
            present: counts.collect::<Result<_, _>>()?,
        })
    };
    Ok(rows.iter().map(group).collect::<Result<_, _>>()?)
}

/// `count({ where })` over `"Listing"`.
///
/// # Errors
/// [`DbError`]
pub async fn read_count(
    db: &Db,
    push_where: impl FnOnce(&mut QueryBuilder<Postgres>) + Send,
) -> Result<i64, DbError> {
    let mut sql = QueryBuilder::new(r#"SELECT count(*) FROM "Listing" WHERE "#);
    push_where(&mut sql);
    Ok(sql.build_query_scalar().fetch_one(db).await?)
}

/// The id and the slug of every category.
///
/// # Errors
/// [`DbError`]
pub async fn read_categories(db: &Db) -> Result<Vec<(String, String)>, DbError> {
    let sql = r#"SELECT id, slug FROM "Category" ORDER BY id"#;
    Ok(sqlx::query_as(sql).fetch_all(db).await?)
}

#[derive(Clone, Debug)]
pub struct FacetCountOptions {
    /// The request's params, as they came.
    pub search_params: Query,
    /// The district the feed read out of the words, `Some(None)` when it read none; `None`: read them here.
    pub inferred_district: Option<Option<String>>,
    /// The words were only a condition, which the feed answers with what is for sale.
    pub sale_scope_from_words: bool,
    /// The listing type the feed read out of the words.
    pub intent_scope_from_words: Option<String>,
    /// `None`: [`default_dimensions`].
    pub dimensions: Option<Vec<ReleaseKey>>,
    /// The provinces to count, `PROVINCE_NAMES_EN` for the feed. None of them: no province rail.
    pub province_values: Option<Vec<String>>,
    /// The feed's moment, so that both read the same time windows.
    pub now: Option<DbTime>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Bases {
    category: Option<ListingWhere>,
    subcategory: Option<ListingWhere>,
    brand: Option<ListingWhere>,
    condition: Option<ListingWhere>,
    listing_type: Option<ListingWhere>,
    year: Option<ListingWhere>,
    area: Option<ListingWhere>,
    attr: Option<ListingWhere>,
    deal: Option<ListingWhere>,
    posted: Option<ListingWhere>,
}

/// The whole question. The filters and not the params, so that a param nobody reads cannot ask it again; then what shapes the answer
/// without shaping a filter.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    dimensions: Vec<ReleaseKey>,
    provinces: Option<Vec<String>>,
    brand: Option<String>,
    category: Option<String>,
    year: i32,
    view: Option<String>,
    /// The request's own attribute filters. They are released from the base and applied again in memory.
    active: Vec<(String, String)>,
    /// The category a tap on a model sets, when it is not a filter yet.
    model_category: Option<String>,
    bases: Bases,
    posted_step: Option<i64>,
}

/// A question with what is read off it.
struct Plan {
    key: Key,
    view: Option<AttrView>,
    /// The options of the rail "Posted", each with its filter; an unknown option has none.
    windows: Vec<(String, Option<ListingWhere>)>,
    /// The two rails have one filter, so one query answers both.
    type_and_deal: bool,
    now: DbTime,
}

impl Plan {
    fn wants(&self, d: ReleaseKey) -> bool {
        self.key.dimensions.contains(&d)
    }

    fn category(&self) -> &str {
        self.key.category.as_deref().unwrap_or_default()
    }

    /// The chosen brand, or none for "all".
    fn brand(&self) -> Option<&str> {
        chosen_brand(self.key.brand.as_deref())
    }
}

fn chosen_brand(brand: Option<&str>) -> Option<&str> {
    let brand = brand.map(text::trim);
    brand.filter(|brand| !matches!(*brand, "" | "all"))
}

/// One after the other: the first fills the memories that the others then read.
async fn plan<S: FacetSource>(source: &S, o: &FacetCountOptions) -> Result<Plan, ScopeError> {
    let p = &o.search_params;
    let now = o.now.unwrap_or_else(DbTime::now);
    let dimensions = o.dimensions.clone();
    let dimensions = dimensions.unwrap_or_else(|| default_dimensions(p));
    let wants = |d| dimensions.contains(&d);
    let on_teachers = p.get("category") == Some(TEACHERS_CATEGORY_SLUG);
    let base = async |d: ReleaseKey, wanted: bool| -> Result<Option<ListingWhere>, ScopeError> {
        if !wanted {
            return Ok(None);
        }
        // The category rail counts the teachers beside the others; they land in their own chip only.
        let everybody = d == ReleaseKey::Category;
        let inferred = o.inferred_district.as_ref().map(Option::as_deref);
        let intent = o.intent_scope_from_words.as_deref();
        let params = released_params(p, d, inferred, o.sale_scope_from_words, intent);
        let filters = source.filters(params, everybody, now).await?;
        let scope = source.scope(everybody || on_teachers).await?;
        Ok(Some(scope.and_onto(ListingWhere::And(filters))))
    };

    let view = attr_view(p).filter(|_| wants(ReleaseKey::Attr));
    let posted = view
        .as_ref()
        .and_then(|v| v.facets.iter().find(|f| f.key == POSTED_FACET_KEY));
    let bases = Bases {
        category: base(ReleaseKey::Category, wants(ReleaseKey::Category)).await?,
        subcategory: base(ReleaseKey::Subcategory, wants(ReleaseKey::Subcategory)).await?,
        brand: base(
            ReleaseKey::Brand,
            wants(ReleaseKey::Brand) || wants(ReleaseKey::Model),
        )
        .await?,
        condition: base(ReleaseKey::Condition, wants(ReleaseKey::Condition)).await?,
        listing_type: base(ReleaseKey::Type, wants(ReleaseKey::Type)).await?,
        year: base(ReleaseKey::Year, wants(ReleaseKey::Year)).await?,
        area: base(ReleaseKey::Area, wants(ReleaseKey::Area)).await?,
        attr: base(ReleaseKey::Attr, view.is_some()).await?,
        deal: base(ReleaseKey::Deal, wants(ReleaseKey::Deal)).await?,
        posted: base(ReleaseKey::Posted, posted.is_some()).await?,
    };

    // The windows move in steps of five minutes, and the question with them.
    let posted_step = posted.map(|_| posted_now(now.millis()));
    let mut windows = Vec::new();
    if let (Some(facet), Some(base), Some(step)) = (posted, &bases.posted, posted_step) {
        for option in &facet.options {
            let since = posted_cutoff(&option.value, step).and_then(DbTime::from_millis);
            let window = since.map(|since| {
                let since = Test::AtLeast(Scalar::Time(since));
                ListingWhere::And(vec![
                    base.clone(),
                    ListingWhere::Is(Column::PostedAt, since),
                ])
            });
            windows.push((option.value.clone(), window));
        }
    }

    // With a brand and no model the explorer sends the category as a wish only, but a tap on a model makes it a filter.
    let model_category = (wants(ReleaseKey::Model)
        && chosen_brand(p.get("brand")).is_some()
        && p.get("category").is_none_or(str::is_empty))
    .then(|| text::trim(p.get("priorityCategory").unwrap_or_default()))
    .filter(|category| !matches!(*category, "" | "all"));

    let pairs: Vec<(String, String)> = p
        .iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    Ok(Plan {
        type_and_deal: bases.listing_type.is_some() && bases.listing_type == bases.deal,
        key: Key {
            provinces: o.province_values.clone(),
            brand: p.get("brand").map(str::to_owned),
            category: p.get("category").map(str::to_owned),
            year: now.as_utc().year(),
            view: view.as_ref().map(|view| view.scope.clone()),
            active: attr_filters_from(&pairs),
            model_category: model_category.map(str::to_owned),
            dimensions,
            bases,
            posted_step,
        },
        view,
        windows,
        now,
    })
}

/// Why there are no numbers. Every request that waited for them says so in the log.
#[derive(Clone, Debug)]
enum Failed {
    Source(ScopeError),
    /// The task ended without an answer.
    Stopped,
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => error.fmt(f),
            Self::Stopped => f.write_str("the counts were not finished"),
        }
    }
}

impl From<ScopeError> for Failed {
    fn from(error: ScopeError) -> Self {
        Self::Source(error)
    }
}

type Counted = Result<Arc<FacetCounts>, Failed>;

#[derive(Default)]
struct Answers {
    /// In the order they first came in; the first goes when it is full.
    kept: IndexMap<Mark, (Instant, Arc<FacetCounts>)>,
    running: HashMap<Mark, Shared<BoxFuture<'static, Counted>>>,
}

impl Answers {
    fn keep(&mut self, key: Mark, counts: Arc<FacetCounts>) {
        self.kept.retain(|_, (at, _)| at.elapsed() < FACET_TTL);
        if self.kept.len() >= FACET_CACHE_MAX {
            self.kept.shift_remove_index(0);
        }
        self.kept.insert(key, (Instant::now(), counts));
    }
}

type CategoryNames = Arc<HashMap<String, String>>;

struct Shelf {
    answers: Mutex<Answers>,
    categories: Mutex<Option<(Instant, CategoryNames)>>,
    places: Semaphore,
}

fn lock<T>(shelf: &Mutex<T>) -> MutexGuard<'_, T> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The counts of the last minute, the ones being made, and the names of the categories. The server keeps one.
#[derive(Clone)]
pub struct FacetMemory(Arc<Shelf>);

impl fmt::Debug for FacetMemory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FacetMemory")
    }
}

impl Default for FacetMemory {
    fn default() -> Self {
        Self::new()
    }
}

/// Takes the question out of the running ones, also when its task panics.
struct Running {
    shelf: Arc<Shelf>,
    key: Mark,
}

impl Drop for Running {
    fn drop(&mut self) {
        lock(&self.shelf.answers).running.remove(&self.key);
    }
}

impl FacetMemory {
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(Shelf {
            answers: Mutex::default(),
            categories: Mutex::default(),
            places: Semaphore::new(FAN_OUT),
        }))
    }

    /// The kept answer, the one being made, or a new one in a task of its own, which a request that goes away does not stop. `None` when
    /// too many are being made.
    fn ask<S: FacetSource>(
        &self,
        source: &Arc<S>,
        plan: Plan,
    ) -> Option<Shared<BoxFuture<'static, Counted>>> {
        let key = Mark::of(&plan.key);
        let mut answers = lock(&self.0.answers);
        if let Some((at, counts)) = answers.kept.get(&key)
            && at.elapsed() < FACET_TTL
        {
            let counts = Arc::clone(counts);
            return Some(async move { Ok(counts) }.boxed().shared());
        }
        if let Some(running) = answers.running.get(&key) {
            return Some(running.clone());
        }
        if answers.running.len() >= FACET_MAX_CONCURRENT {
            return None;
        }
        let (shelf, source) = (Arc::clone(&self.0), Arc::clone(source));
        let task = tokio::spawn(async move {
            // It ends after the answer is kept; the lock is free only after the question is among the running ones. ⚠️ Made in here, not
            // before: a runtime that is closing drops the task on the spot, under the lock that this one's end asks for.
            let running = Running { shelf, key };
            let counts = Arc::new(count(&*source, &running.shelf, &plan).await?);
            lock(&running.shelf.answers).keep(running.key, Arc::clone(&counts));
            Ok(counts)
        });
        let counted = async move { task.await.unwrap_or(Err(Failed::Stopped)) };
        let counted = counted.boxed().shared();
        answers.running.insert(key, counted.clone());
        Some(counted)
    }
}

/// The counts of every rail asked for. When something fails there are none, and the feed goes on without them.
///
/// # Errors
/// [`ScopeError::Desk`] only: nothing may be counted without the edition's scope.
pub async fn compute_facet_counts<S: FacetSource>(
    memory: &FacetMemory,
    source: &Arc<S>,
    o: FacetCountOptions,
) -> Result<Arc<FacetCounts>, ScopeError> {
    let counted = match plan(&**source, &o).await {
        Ok(plan) => match memory.ask(source, plan) {
            Some(counted) => counted.await,
            None => return Ok(Arc::default()),
        },
        Err(error) => Err(Failed::Source(error)),
    };
    match counted {
        Ok(counts) => Ok(counts),
        Err(Failed::Source(desk @ ScopeError::Desk(_))) => Err(desk),
        Err(error) => {
            tracing::error!("[facet-counts] {error}");
            Ok(Arc::default())
        }
    }
}

/// The slug of each category id, remembered for five minutes.
async fn category_names<S: FacetSource>(
    source: &S,
    shelf: &Shelf,
) -> Result<CategoryNames, ScopeError> {
    let kept = lock(&shelf.categories).clone();
    if let Some((at, names)) = kept
        && at.elapsed() < CATEGORY_MAP_TTL
    {
        return Ok(names);
    }
    let _place = shelf.places.acquire().await;
    let names: CategoryNames = Arc::new(source.categories().await?.into_iter().collect());
    *lock(&shelf.categories) = Some((Instant::now(), Arc::clone(&names)));
    Ok(names)
}

/// The queries, then the rails.
async fn count<S: FacetSource>(
    source: &S,
    shelf: &Shelf,
    plan: &Plan,
) -> Result<FacetCounts, ScopeError> {
    let Bases {
        category,
        subcategory,
        brand,
        condition,
        listing_type,
        year,
        area,
        attr,
        deal,
        posted,
    } = &plan.key.bases;
    let groups = async |where_: Option<&ListingWhere>,
                        by: &'static [&'static str],
                        present: Vec<&'static str>|
           -> Result<Option<Vec<Group>>, ScopeError> {
        let Some(where_) = where_ else {
            return Ok(None);
        };
        // It is never closed.
        let _place = shelf.places.acquire().await;
        source.groups(where_.clone(), by, present).await.map(Some)
    };
    let in_model_category = plan.key.model_category.is_some();
    let names = async {
        if category.is_none() && !in_model_category {
            return Ok(CategoryNames::default());
        }
        category_names(source, shelf).await
    };
    let by_brand: &[&str] = if in_model_category {
        &["brandSlug", "model", "categoryId"]
    } else {
        &["brandSlug", "model"]
    };
    let by_type: &[&str] = if plan.type_and_deal {
        &["listingType", "marketPosition"]
    } else {
        &["listingType"]
    };
    let view = plan.view.as_ref();
    let rents = view.is_some_and(|v| v.facets.iter().any(|f| f.key == RENTAL_PERIOD_FACET_KEY));
    let by_attr: &[&str] = if rents {
        &["attributes", "facetTokens", "listingType", "priceUnit"]
    } else {
        &["attributes", "facetTokens"]
    };
    let counted_columns = view.map(counted_columns).unwrap_or_default();
    let windows =
        futures_util::future::try_join_all(plan.windows.iter().map(async |(option, window)| {
            let Some(window) = window else {
                return Ok((option.clone(), 0));
            };
            let _place = shelf.places.acquire().await;
            Ok((option.clone(), source.count(window.clone()).await?))
        }));
    let posted = async {
        let Some(posted) = posted else {
            return Ok(None);
        };
        let _place = shelf.places.acquire().await;
        source.count(posted.clone()).await.map(Some)
    };

    let (
        names,
        by_category,
        by_subcategory,
        by_brand,
        by_condition,
        by_type,
        by_year,
        by_area,
        by_attr,
        by_deal,
        posted,
        windows,
    ) = tokio::try_join!(
        names,
        groups(category.as_ref(), &["categoryId"], vec![]),
        groups(subcategory.as_ref(), &["subcategorySlug"], vec![]),
        groups(brand.as_ref(), by_brand, vec![]),
        groups(condition.as_ref(), &["condition"], vec![]),
        groups(listing_type.as_ref(), by_type, vec![]),
        groups(year.as_ref(), &["year"], vec![]),
        // The district and the province are also looked for in the location and the city.
        groups(area.as_ref(), &["district", "location", "city"], vec![]),
        groups(attr.as_ref(), by_attr, counted_columns.clone()),
        groups(
            deal.as_ref().filter(|_| !plan.type_and_deal),
            &["marketPosition"],
            vec![]
        ),
        posted,
        windows,
    )?;

    let mut out = FacetCounts::default();
    if let Some(groups) = &by_category {
        let seed = CATEGORY_BY_SLUG.keys().copied();
        out.category = Some(rail(seed, groups, |g| {
            let slug = g.key(0).and_then(|id| names.get(id));
            slug.map(String::as_str).filter(|s| !s.is_empty())
        }));
    }
    if let Some(groups) = &by_subcategory {
        let found = rail([], groups, |g| g.some_key(0));
        let counts: Vec<(String, i64)> = found.values.into_iter().collect();
        out.subcategory = Some(subcategory_dimension(plan.category(), found.all, &counts));
    }
    if let Some(groups) = &by_brand {
        if plan.wants(ReleaseKey::Brand) {
            out.brand = Some(rail([], groups, |g| g.some_key(0)));
        }
        if let Some(brand) = plan.brand().filter(|_| plan.wants(ReleaseKey::Model)) {
            let wanted = plan.key.model_category.as_deref();
            let of_brand = groups.iter().filter(|g| g.key(0) == Some(brand));
            out.model = Some(rail([], of_brand, |g| {
                let in_scope = || g.key(2).and_then(|id| names.get(id)).map(String::as_str);
                g.some_key(1)
                    .filter(|_| wanted.is_none() || in_scope() == wanted)
            }));
        }
    }
    if let Some(groups) = &by_condition {
        out.condition = Some(rail(["new", "used"], groups, |g| {
            condition_bucket(g.key(0))
        }));
    }
    if let Some(groups) = &by_type {
        let types = match category_of(plan.category()) {
            Some(category) => types_for(&category.slug),
            None => LISTING_TYPES.iter().map(|t| t.value).collect(),
        };
        let seed = types.into_iter().map(|t| t.as_str());
        out.listing_type = Some(rail(seed, groups, |g| g.key(0)));
    }
    if let Some(groups) = &by_year {
        let bands = year_bands(plan.now);
        let seed = bands.iter().map(|band| band.key.as_str());
        out.year = Some(rail(seed, groups, |g| {
            let year: Option<i32> = g.key(0).and_then(|year| year.parse().ok());
            let of = move |band: &&YearBand| {
                year.is_some_and(|year| (band.min..=band.max).contains(&year))
            };
            bands.iter().filter(of).map(|band| band.key.as_str())
        }));
    }
    if let Some(groups) = &by_area {
        let seed = DISTRICTS.iter().map(|d| d.slug.as_str());
        out.area = Some(rail(seed, groups, |g| {
            district_slugs_for(g.key(0), g.key(1))
        }));
        if let Some(provinces) = plan.key.provinces.as_deref().filter(|p| !p.is_empty()) {
            let seed = provinces.iter().map(String::as_str);
            out.province = Some(rail(seed.clone(), groups, |g| {
                seed.clone()
                    .filter(|p| matches_province_row(g.key(2), g.key(1), p))
            }));
        }
    }
    if let (Some(groups), Some(view)) = (&by_attr, view) {
        let (mut attr, present) =
            attr_rails(view, &plan.key.active, groups, &counted_columns).await;
        if let Some(all) = posted {
            let values = windows.into_iter().collect();
            attr.insert(POSTED_FACET_KEY.to_owned(), DimensionCounts { all, values });
        }
        out.attr = Some(attr);
        out.attr_scope = Some(view.scope.clone());
        out.range_present = Some(present);
    }
    let (rows, position) = match &by_deal {
        Some(groups) => (Some(groups), 0),
        None => (by_type.as_ref().filter(|_| plan.type_and_deal), 1),
    };
    if let Some(groups) = rows {
        out.deal = Some(rail(["good"], groups, |g| {
            (g.key(position) == Some("low")).then_some("good")
        }));
    }
    Ok(out)
}

/// Every group is in `all`, and in the chips that `chips` names.
fn rail<'a, I: IntoIterator<Item = &'a str>>(
    seed: impl IntoIterator<Item = &'a str>,
    groups: impl IntoIterator<Item = &'a Group>,
    chips: impl Fn(&'a Group) -> I,
) -> DimensionCounts {
    let mut out = DimensionCounts {
        all: 0,
        values: seed.into_iter().map(|chip| (chip.to_owned(), 0)).collect(),
    };
    for group in groups {
        out.all += group.n;
        for chip in chips(group) {
            match out.values.get_mut(chip) {
                Some(n) => *n += group.n,
                None => {
                    out.values.insert(chip.to_owned(), group.n);
                }
            }
        }
    }
    out
}

const VIDEO_COLUMN: &str = "video";

/// The columns whose values the query of the attributes counts, each once.
fn counted_columns(view: &AttrView) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let columns = view.range_columns.iter().map(|column| column.as_str());
    for column in columns.chain(view.video.then_some(VIDEO_COLUMN)) {
        if !out.contains(&column) {
            out.push(column);
        }
    }
    out
}

/// The rails of the filter panel but "Posted", and the rows with a value for each slider. The attribute filters are texts inside two
/// columns, so they are tried on the groups of those columns, not in the database.
async fn attr_rails(
    view: &AttrView,
    active: &[(String, String)],
    groups: &[Group],
    columns: &[&'static str],
) -> (
    IndexMap<String, DimensionCounts>,
    IndexMap<&'static str, i64>,
) {
    let rows: Vec<(AttrRow<'_>, &Group)> = groups
        .iter()
        .map(|group| {
            let row = AttrRow {
                attributes: group.key(0),
                facet_tokens: group.key(1),
                listing_type: group.key(2),
                price_unit: group.key(3),
            };
            (row, group)
        })
        .collect();
    let filters: Vec<(&str, AttrMatcher)> = active
        .iter()
        .map(|(key, value)| (key.as_str(), AttrMatcher::new(key, value)))
        .collect();
    // Every active filter but the rail's own.
    let survivors = |own: Option<&str>| {
        let passes = |row: &AttrRow<'_>| {
            filters
                .iter()
                .all(|(key, filter)| Some(*key) == own || filter.matches(row))
        };
        let left = rows.iter().filter(|(row, _)| passes(row));
        left.copied().collect::<Vec<(AttrRow<'_>, &Group)>>()
    };
    let at = |column: &str| columns.iter().position(|c| *c == column);
    let videos = at(VIDEO_COLUMN);
    // "Has video" is a column as well: while it is on, a group counts for its rows with a video.
    let video_on = view.video
        && active
            .iter()
            .any(|(key, value)| key == VIDEO_FACET_KEY && video_filter_on(Some(value)));

    let mut attr = IndexMap::new();
    for facet in view.facets.iter().filter(|f| f.key != POSTED_FACET_KEY) {
        // Thousands of groups and a hundred chips take a while: others get their turn between two rails.
        tokio::task::yield_now().await;
        let left = survivors(Some(&facet.key));
        let mut all = 0;
        let mut values = IndexMap::new();
        if facet.key == VIDEO_FACET_KEY {
            all = left.iter().map(|(_, group)| group.n).sum();
            let on = left.iter().map(|(_, group)| group.present(videos)).sum();
            values.insert(VIDEO_FACET_ON.to_owned(), on);
        } else {
            // A list of picks asks for every one of them: a chip counts the picks and itself, "All" the picks.
            let multi = facet.multi == Some(true);
            let mut picks = Vec::new();
            if multi {
                let own = active.iter().find(|(key, _)| *key == facet.key);
                picks = multi_facet_values(&facet.key, own.map(|(_, value)| value.as_str()));
            }
            let picked = multi.then(|| AttrMatcher::new(&facet.key, &picks.join(MULTI_SEP)));
            let weight = |group: &Group| {
                if video_on {
                    group.present(videos)
                } else {
                    group.n
                }
            };
            for (row, group) in &left {
                if picked.as_ref().is_none_or(|picked| picked.matches(row)) {
                    all += weight(group);
                }
            }
            for option in &facet.options {
                let mut wanted = picks.clone();
                wanted.push(option.value.clone());
                let chip = AttrMatcher::new(&facet.key, &wanted.join(MULTI_SEP));
                let found = left.iter().filter(|(row, _)| chip.matches(row));
                let n = found.map(|(_, group)| weight(group)).sum();
                values.insert(option.value.clone(), n);
            }
        }
        attr.insert(facet.key.clone(), DimensionCounts { all, values });
    }

    let left = survivors(None);
    let mut present: IndexMap<&'static str, i64> = IndexMap::new();
    for column in &view.range_columns {
        let at = at(column.as_str());
        let n: i64 = left.iter().map(|(_, group)| group.present(at)).sum();
        *present.entry(column.as_str()).or_insert(0) += n;
    }
    (attr, present)
}

#[cfg(test)]
#[path = "facet_counts_tests.rs"]
mod tests;
