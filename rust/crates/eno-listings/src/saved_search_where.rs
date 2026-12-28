//! `src/lib/saved-search-where.ts`; unit `area:cron-saved-search-alerts#1`, note `area-cron-saved-search-alerts-1.md`.
//!
//! Which listings a saved search matches: the feed's own clauses, as a [`ListingWhere`].
//!
//! Where it differs from TypeScript: a stored value of the wrong type ([`refused_types`]) and a range bound that a 32-bit column cannot
//! hold are refused here, before any query; TypeScript refuses them in the query or on the way to it. Either way the search alerts
//! nobody.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::attr_match::{
    AttrClause, AttrNeedles, RangeClause, attr_filters_from, attr_where, range_where_from,
};
use eno_base::district_match::search_widened;
use eno_base::district_query::{
    DistrictInference, has_plain_text_fallback, infer_district_from_query,
    stripped_under_explicit_district,
};
use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::posted_filter::{POSTED_FACET_KEY, posted_offered};
use eno_base::rental_homes::HOME_RENTAL_SUBCATS;
use eno_base::taxonomy::RangeColumn;
use eno_base::video_filter::{VIDEO_FACET_KEY, video_offered};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError};
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime};
use js_compat::{text::trim, url::Query, value};
use serde_json::Value;

use crate::saved_search::{SavedSearchParams, to_url_params};

/// `ALERT_AREA_WIDENED_AT`, `2026-12-26T07:15:00+07:00`: an alert for District 2 or 9 counts the wider area's homes from then only.
const ALERT_AREA_WIDENED_AT_MS: i64 = 1_798_244_100_000;

/// Why a search has no filter, or its count no answer.
#[derive(Debug)]
pub enum WhereError {
    Scope(ScopeError),
    Db(DbError),
    /// A stored value that TypeScript cannot query with.
    Refused(&'static str),
}

impl std::fmt::Display for WhereError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
            Self::Refused(field) => {
                write!(f, "the stored search has a value no query takes: {field}")
            }
        }
    }
}

impl std::error::Error for WhereError {}

impl From<ScopeError> for WhereError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for WhereError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

/// What the reads of one run go through.
#[derive(Clone, Copy, Debug)]
pub struct Reads<'a> {
    pub db: &'a Db,
    pub edition: &'a EditionScope,
    pub districts: &'a DistrictDirectory,
    pub memo: &'a RequestMemo,
}

/// The field of the stored JSON that TypeScript fails on: a truthy value that is no text, where a text is queried with. Call it on the
/// stored text's value before [`build_listing_where`], whose parameters have lost the types.
#[must_use]
pub fn refused_types(stored: &Value) -> Option<&'static str> {
    [
        "category",
        "subcategory",
        "brand",
        "model",
        "listingType",
        "q",
        "district",
    ]
    .into_iter()
    .find(|name| {
        let field = stored.get(*name);
        value::truthy(field) && !field.is_some_and(Value::is_string)
    })
}

fn given(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|v| !v.is_empty())
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn equals(column: Column, value: &str) -> ListingWhere {
    is(column, Test::Equals(Scalar::Text(value.to_owned())))
}

fn contains(column: Column, text: &str) -> ListingWhere {
    let any_case = false;
    let text = text.to_owned();
    is(column, Test::Contains { text, any_case })
}

/// `buildListingWhere(p, { alert })`. The scope of the edition is the caller's to add.
///
/// # Errors
/// The district's names could not be read, or a stored value no query takes. The probes of the plain words fail into an answer.
pub async fn build_listing_where(
    reads: Reads<'_>,
    p: &SavedSearchParams,
    alert: bool,
) -> Result<ListingWhere, WhereError> {
    let district = given(&p.district).filter(|d| *d != "all");
    let parsed = given(&p.q).and_then(|q| infer_district_from_query(Some(q)));
    // Under an explicit district only a numbered phrase leaves the words, as on the feed.
    let phrase = parsed.filter(|i| district.is_none() || stripped_under_explicit_district(i));
    // An explicit district wins; a district typed into the words is read only without one.
    let inferred = phrase.as_ref().filter(|_| district.is_none());
    let slug = match (inferred, district) {
        (Some(i), _) => i.slug,
        (None, Some(d)) => d,
        (None, None) => "all",
    };
    let phrase = phrase.as_ref();
    let read = where_for(reads, p, phrase, slug, alert).await?;
    if !inferred.is_some_and(has_plain_text_fallback) {
        return Ok(read);
    }
    // The feed's safety net: a district reading that no live listing matches gives way to the plain words, when they match some.
    let no_band = SavedSearchParams {
        price_min: None,
        price_max: None,
        ..p.clone()
    };
    let narrow = where_for(reads, &no_band, phrase, slug, false).await?;
    if any_live(reads, narrow).await.unwrap_or(true) {
        return Ok(read);
    }
    let plain = where_for(reads, &no_band, None, "all", false).await?;
    if any_live(reads, plain).await.unwrap_or(false) {
        where_for(reads, p, None, "all", false).await
    } else {
        Ok(read)
    }
}

/// `whereFor`: the words read through `phrase`, the district scope of `district_slug`.
async fn where_for(
    reads: Reads<'_>,
    p: &SavedSearchParams,
    phrase: Option<&DistrictInference>,
    district_slug: &str,
    alert: bool,
) -> Result<ListingWhere, WhereError> {
    let mut and = vec![
        is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        equals(Column::Status, "active"),
    ];
    if let Some(category) = given(&p.category) {
        and.push(ListingWhere::CategorySlug(vec![category.to_owned()]));
    }
    if let Some(sub) = given(&p.subcategory) {
        and.push(equals(Column::SubcategorySlug, sub));
    } else if p.homes_only == Some(true) {
        let homes = HOME_RENTAL_SUBCATS.iter();
        let homes = homes.map(|s| Scalar::Text((*s).to_owned())).collect();
        and.push(is(Column::SubcategorySlug, Test::In(homes)));
    }
    for (column, field) in [
        (Column::BrandSlug, &p.brand),
        (Column::Model, &p.model),
        (Column::ListingType, &p.listing_type),
    ] {
        if let Some(word) = given(field) {
            and.push(equals(column, word));
        }
    }
    let new = || {
        ListingWhere::Or(vec![
            contains(Column::Condition, "new"),
            contains(Column::Condition, "mới"),
        ])
    };
    match p.condition.as_deref() {
        Some("new") => and.push(new()),
        Some("used") => and.push(ListingWhere::Not(Box::new(new()))),
        _ => {}
    }
    let number = |n: f64| Scalar::Number(n.into());
    let low = p.price_min.map(|n| Test::AtLeast(number(n)));
    let high = p.price_max.map(|n| Test::AtMost(number(n)));
    and.extend(low.into_iter().chain(high).map(|t| is(Column::Price, t)));
    let words = phrase.map_or_else(|| given(&p.q), |i| Some(i.rest.as_str()));
    if let Some(words) = words.filter(|w| !w.is_empty()) {
        and.push(contains(Column::SearchText, &fold(words)));
    }
    let memo = Some(reads.memo);
    let wide = reads.districts.search_scope(memo, district_slug).await?;
    let own = if alert && search_widened(trim(district_slug)).is_some() {
        reads.districts.scope(memo, district_slug).await?
    } else {
        None
    };
    if let Some(wide) = wide {
        and.push(match own {
            Some(own) => {
                let from = DbTime::from_millis(ALERT_AREA_WIDENED_AT_MS)
                    .ok_or(WhereError::Refused("the widening date"))?;
                let since = is(Column::CreatedAt, Test::AtLeast(Scalar::Time(from)));
                ListingWhere::Or(vec![own, ListingWhere::And(vec![wide, since])])
            }
            None => wide,
        });
    }
    // The facet filters by the feed's rules, read off the alert's own link.
    let link = Query::parse(&to_url_params(p));
    let link: Vec<(String, String)> = link
        .iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let (category, sub) = (p.category.as_deref(), p.subcategory.as_deref());
    for (key, value) in attr_filters_from(&link) {
        if (key == POSTED_FACET_KEY && !posted_offered(category, sub))
            || (key == VIDEO_FACET_KEY && !video_offered(category, sub))
        {
            continue;
        }
        // Each build reads the clock for itself, as `attrWhere` without `now` does.
        and.push(attr_clause(attr_where(
            &key,
            &value,
            DbTime::now().millis(),
        )));
    }
    for range in range_where_from(&link) {
        and.push(range_clause(range)?);
    }
    Ok(ListingWhere::And(and))
}

fn attr_clause(clause: AttrClause) -> ListingWhere {
    match clause {
        AttrClause::NoFilter => ListingWhere::And(Vec::new()),
        AttrClause::PostedSince(at) => is(Column::PostedAt, Test::AtLeast(Scalar::Time(at))),
        AttrClause::HasVideo => is(Column::Video, Test::NotNull),
        AttrClause::All(picks) => ListingWhere::And(picks.into_iter().map(needle_clause).collect()),
    }
}

/// `needleWhere`: any of the needles, or a rent priced by one of the units.
fn needle_clause(needles: AttrNeedles) -> ListingWhere {
    let attributes = needles.attributes.iter();
    let tokens = needles.tokens.iter();
    let mut any: Vec<ListingWhere> = attributes
        .map(|n| contains(Column::Attributes, n))
        .chain(tokens.map(|n| contains(Column::FacetTokens, n)))
        .collect();
    if let Some(units) = needles.units {
        let units = units.iter().map(|u| Scalar::Text((*u).to_owned()));
        any.push(ListingWhere::And(vec![
            equals(Column::ListingType, "rent"),
            is(Column::PriceUnit, Test::In(units.collect())),
        ]));
    }
    ListingWhere::Or(any)
}

/// A range over a numeric column. For a whole-number column Prisma cuts the fraction off, and fails on what a 32-bit column cannot hold.
fn range_clause(range: RangeClause) -> Result<ListingWhere, WhereError> {
    let (column, whole) = match range.column {
        RangeColumn::Year => (Column::Year, true),
        RangeColumn::MileageKm => (Column::MileageKm, true),
        RangeColumn::EngineCc => (Column::EngineCc, true),
        RangeColumn::SalaryM => (Column::SalaryM, true),
        RangeColumn::EngineL => (Column::EngineL, false),
        RangeColumn::AreaM2 => (Column::AreaM2, false),
    };
    let scalar = |n: f64| {
        if !whole {
            return Ok(Scalar::Number(n.into()));
        }
        let cut = n.trunc();
        if cut < f64::from(i32::MIN) || cut > f64::from(i32::MAX) {
            return Err(WhereError::Refused(range.column.as_str()));
        }
        // Exact: a whole number inside the range of i32.
        #[allow(clippy::cast_possible_truncation)]
        let cut = cut as i64;
        Ok(Scalar::Whole(cut))
    };
    let mut both = Vec::new();
    if let Some(n) = range.gte {
        both.push(is(column, Test::AtLeast(scalar(n)?)));
    }
    if let Some(n) = range.lte {
        both.push(is(column, Test::AtMost(scalar(n)?)));
    }
    Ok(ListingWhere::And(both))
}

/// `anyLive`: whether a live listing of the edition matches.
async fn any_live(reads: Reads<'_>, filter: ListingWhere) -> Result<bool, WhereError> {
    let filter = scoped(reads, filter).await?;
    let mut q = QueryBuilder::<Postgres>::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
    filter.push_sql(&mut q, "l");
    q.push(" LIMIT 1");
    let found: Option<String> = q
        .build_query_scalar()
        .fetch_optional(reads.db)
        .await
        .map_err(DbError::from)?;
    Ok(found.is_some())
}

/// `scopedListingWhere`, teachers left out.
///
/// # Errors
/// As [`EditionScope::scoped_listing`].
pub async fn scoped(reads: Reads<'_>, filter: ListingWhere) -> Result<ListingWhere, ScopeError> {
    let scope = reads
        .edition
        .scoped_listing(Some(reads.memo), false)
        .await?;
    Ok(scope.and_onto(filter))
}

/// `db.listing.count({ where })`.
///
/// # Errors
/// The database.
pub async fn count(db: &Db, filter: &ListingWhere) -> Result<i64, DbError> {
    let mut q = QueryBuilder::<Postgres>::new(r#"SELECT count(*) FROM "Listing" l WHERE "#);
    filter.push_sql(&mut q, "l");
    let n: i64 = q.build_query_scalar().fetch_one(db).await?;
    Ok(n)
}

#[cfg(test)]
#[path = "saved_search_where_tests.rs"]
pub(crate) mod tests;
