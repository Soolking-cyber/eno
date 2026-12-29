//! `src/app/api/listings/map/route.ts`: every place the filtered listings stand on, with how many are there and what they cost; with
//! `at`, the cards of those places.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};

use axum::{
    Router,
    extract::RawQuery,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::translate::localize_listing_titles;
use eno_base::geo::has_real_coords;
use eno_base::listing_where::{
    Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test, push_order,
};
use eno_base::price_unit::price_unit_suffix;
use eno_base::taxonomy::migrate_legacy_category_params;
use eno_base::types::SerializedListingCard;
use eno_core::{cx::Cx, edition_scope::RequestMemo};
use eno_db::{DbTime, float15, sqlx::QueryBuilder};
use eno_guard::{Json, only_get};
use eno_listings::common_words::suited;
use eno_listings::feed_query::{FeedError, Feeds};
use eno_listings::listing_map_glyph::{MapGlyph, map_glyph_for};
use eno_listings::map_area::{Named, Place, Wards, named, no_point, outside_towers, row_place};
use eno_listings::serialize::{CardRow, LISTING_FROM, SHELF_COLUMNS, serialize_listing_card};
use indexmap::IndexMap;
use js_compat::number;
use js_compat::order::{Collation, LocaleOrder};
use js_compat::url::{Query, parse_query};
use regress::Regex;
use serde::Serialize;

use crate::job_logos::{job_logos, logo_key};

#[cfg(test)]
#[path = "listings_map_tests.rs"]
mod tests;

/// One tapped place's cards.
const CARDS: i64 = 12;
const MAX_POINTS: usize = 4000;
/// The jobs whose employers are looked up.
const MAX_JOBS: i64 = 300;
const MAX_AT: usize = 30;
const POINT_LOGOS: usize = 3;
const DONG: &str = "₫";
const KEPT: &str = "public, max-age=30, s-maxage=120, stale-while-revalidate=300";
const NO_STORE: &str = "no-store";

/// `None` only if the pattern is broken: the tests would fail.
static PLACE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(~?)(-?\d{1,3}(?:\.\d{1,20})?),(-?\d{1,3}(?:\.\d{1,20})?)$").ok()
});

/// `feeds`: the process's own, the one the feed answers from.
pub fn routes(feeds: Feeds) -> Router<Cx> {
    let get = async move |RawQuery(query): RawQuery| answer(&feeds, query.as_deref()).await;
    Router::new().route("/api/listings/map", only_get(get))
}

#[derive(Serialize)]
struct Cards {
    listings: Vec<SerializedListingCard>,
}

#[derive(Serialize)]
struct Points {
    points: Vec<Point>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    logos: IndexMap<String, String>,
}

/// `MapPoint`
#[derive(Debug, Serialize)]
struct Point {
    at: String,
    lat: f64,
    lng: f64,
    n: i64,
    min: Option<f64>,
    max: Option<f64>,
    glyph: MapGlyph,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    approx: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    logos: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    per: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mo: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    homes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cur: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    job: bool,
}

#[derive(Serialize)]
struct Failed {
    error: &'static str,
}

fn kept(wards: &Wards) -> &'static str {
    if wards.failed { NO_STORE } else { KEPT }
}

async fn answer(feeds: &Feeds, query: Option<&str>) -> Response {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let pairs = parse_query(&format!("?{}", query.unwrap_or_default()));
    let p = migrate_legacy_category_params(&pairs);
    let answered = if p.has("at") {
        cards(feeds, &p).await
    } else {
        points(feeds, &p)
            .await
            .map(|(points, cache)| ([(header::CACHE_CONTROL, cache)], Json(points)).into_response())
    };
    answered.unwrap_or_else(|error| {
        tracing::error!(%error, "[GET /api/listings/map] failed");
        error.note();
        // The map then keeps the pins of the rows the list has.
        let error = Json(Failed {
            error: "map_unavailable",
        });
        let cache = [(header::CACHE_CONTROL, NO_STORE)];
        (StatusCode::SERVICE_UNAVAILABLE, cache, error).into_response()
    })
}

async fn filters(
    feeds: &Feeds,
    memo: &RequestMemo,
    p: &Query,
) -> Result<Vec<ListingWhere>, FeedError> {
    let found = feeds.resolve_feed_filters(Some(memo), p, DbTime::now(), false);
    let found = found.await?.without(&[]);
    // The building pins count their own units; the map asks for them here when those pins could not be read.
    let outside = (p.get("towers") != Some("0")).then(outside_towers);
    let all = found.into_iter().chain(outside).collect();
    Ok(suited(&feeds.listings().db, all).await)
}

/// `scopedListingWhere({ AND: [...filters, ...more] })`
async fn scoped(
    feeds: &Feeds,
    memo: &RequestMemo,
    filters: &[ListingWhere],
    more: impl IntoIterator<Item = ListingWhere>,
) -> Result<ListingWhere, FeedError> {
    let edition = &feeds.listings().edition;
    let scope = edition.scoped_listing(Some(memo), false).await?;
    let all = filters.iter().cloned().chain(more).collect();
    Ok(scope.and_onto(ListingWhere::And(all)))
}

/// No teacher stands on this map, so their mark of a checked identity is not read.
async fn card_rows(
    feeds: &Feeds,
    filter: &ListingWhere,
    most: i64,
) -> Result<Vec<CardRow>, FeedError> {
    let mut sql = QueryBuilder::new(format!("SELECT {SHELF_COLUMNS} FROM {LISTING_FROM} WHERE "));
    filter.push_sql(&mut sql, "l");
    let by = |column, descending| ListingOrder { column, descending };
    let order = [by(OrderColumn::RankScore, true), by(OrderColumn::Id, false)];
    push_order(&mut sql, "l", &order);
    sql.push(" LIMIT ").push_bind(most);
    Ok(sql.build_query_as().fetch_all(&feeds.listings().db).await?)
}

// ── ?at= ──

/// `pointAt`: a place's key, its exact stored point, or `~` and the centre of its area.
fn point_at(place: Place) -> String {
    let mark = if place.approx { "~" } else { "" };
    let (lat, lng) = (number::to_string(place.lat), number::to_string(place.lng));
    format!("{mark}{lat},{lng}")
}

/// `parseAt`
fn parse_at(value: &str) -> Option<Place> {
    let found = PLACE.as_ref()?.find(value)?;
    let part = |n| found.group(n).and_then(|range| value.get(range));
    let (lat, lng) = (number::from_text(part(2)?), number::from_text(part(3)?));
    has_real_coords(Some(lat), Some(lng)).then(|| Place {
        lat,
        lng,
        approx: part(1) == Some("~"),
    })
}

#[derive(sqlx::FromRow)]
struct Name {
    city: String,
    district: Option<String>,
    lat: Option<f64>,
    lng: Option<f64>,
}

impl Name {
    fn named(&self) -> Named<'_> {
        Named {
            lat: self.lat.map(float15),
            lng: self.lng.map(float15),
            city: &self.city,
            district: self.district.as_deref(),
        }
    }
}

fn equals(column: Column, value: Option<f64>) -> ListingWhere {
    let test = value.map_or(Test::Null, |v| Test::Equals(Scalar::Number(v.into())));
    ListingWhere::Is(column, test)
}

async fn cards(feeds: &Feeds, p: &Query) -> Result<Response, FeedError> {
    let memo = RequestMemo::new();
    let filters = filters(feeds, &memo, p).await?;
    let places: Vec<Place> = p.all("at").take(MAX_AT).filter_map(parse_at).collect();
    let none = || {
        Json(Cards {
            listings: Vec::new(),
        })
    };
    if places.is_empty() {
        return Ok((StatusCode::BAD_REQUEST, none()).into_response());
    }
    let point = |lat, lng| vec![equals(Column::Lat, lat), equals(Column::Lng, lng)];
    let exact = places.iter().filter(|place| !place.approx);
    let mut any: Vec<ListingWhere> = exact
        .map(|place| ListingWhere::And(point(Some(place.lat), Some(place.lng))))
        .collect();
    let mut cache = KEPT;
    let centres = places.iter().filter(|place| place.approx);
    let centres: HashSet<String> = centres.map(|place| point_at(*place)).collect();
    if !centres.is_empty() {
        // Which districts fall back to that centre is known here alone, so the names are read and asked back.
        let filter = scoped(feeds, &memo, &filters, [no_point()]).await?;
        let mut sql =
            QueryBuilder::new(r#"SELECT l.city, l.district, l.lat, l.lng FROM "Listing" l WHERE "#);
        filter.push_sql(&mut sql, "l");
        sql.push(" GROUP BY 1, 2, 3, 4");
        let names: Vec<Name> = sql.build_query_as().fetch_all(&feeds.listings().db).await?;
        let wards = feeds
            .map_areas()
            .wards_of(names.iter().map(Name::named))
            .await;
        cache = kept(&wards);
        for name in &names {
            let place = row_place(&name.named(), &wards).filter(|place| place.approx);
            if place.is_some_and(|place| centres.contains(&point_at(place))) {
                let area = named(&name.city, name.district.as_deref());
                let point = ListingWhere::And(point(name.lat, name.lng));
                any.push(ListingWhere::And(vec![area, point]));
            }
        }
    }
    let cache = [(header::CACHE_CONTROL, cache)];
    if any.is_empty() {
        return Ok((cache, none()).into_response());
    }
    let filter = scoped(feeds, &memo, &filters, [ListingWhere::Or(any)]).await?;
    let now = DbTime::now();
    let rows = card_rows(feeds, &filter, CARDS).await?;
    let listings = rows.iter().map(|row| serialize_listing_card(row, now));
    let listings = listings.collect::<Result<Vec<_>, _>>()?;
    let lang = p.get("lang").filter(|lang| !lang.is_empty());
    let listings = localize_listing_titles(&feeds.listings().db, listings, lang).await;
    Ok((cache, Json(Cards { listings })).into_response())
}

// ── The points ──

#[derive(sqlx::FromRow)]
struct Group {
    #[sqlx(flatten)]
    name: Name,
    subcategory: Option<String>,
    listing_type: String,
    currency: String,
    unit: String,
    n: i64,
    low: Option<f64>,
    high: Option<f64>,
    id: Option<String>,
}

/// What is added up at one place.
struct Sum {
    place: Place,
    n: i64,
    min: Option<f64>,
    max: Option<f64>,
    kinds: IndexMap<MapGlyph, i64>,
    jobs: i64,
    price: f64,
    currency: String,
    monthly: i64,
    lowest_monthly: Option<f64>,
    priced: i64,
    /// The salaries apart: beside a sofa they are nobody's price.
    pay: Option<(f64, f64)>,
    pers: BTreeSet<String>,
    id: Option<String>,
    logos: Vec<String>,
}

impl Sum {
    fn at(place: Place) -> Self {
        Self {
            place,
            n: 0,
            min: None,
            max: None,
            kinds: IndexMap::new(),
            jobs: 0,
            price: 0.0,
            currency: DONG.to_owned(),
            monthly: 0,
            lowest_monthly: None,
            priced: 0,
            pay: None,
            pers: BTreeSet::new(),
            id: None,
            logos: Vec::new(),
        }
    }

    fn add(&mut self, r: &Group) {
        let given = |price: Option<f64>| price.map(float15).filter(|price| *price != 0.0);
        let least = |kept: Option<f64>, low: f64| Some(kept.map_or(low, |kept| kept.min(low)));
        let glyph = map_glyph_for(r.subcategory.as_deref());
        let (low, high) = (given(r.low), given(r.high));
        self.n += r.n;
        let high = high.filter(|_| r.currency == DONG);
        if r.listing_type == "job" {
            self.jobs += r.n;
            if let Some(high) = high {
                let (from, to) = self.pay.unwrap_or((f64::INFINITY, 0.0));
                self.pay = Some((from.min(low.unwrap_or(f64::INFINITY)), to.max(high)));
            }
        } else if let Some(high) = high {
            let per = price_unit_suffix(Some(&r.unit));
            self.max = Some(self.max.unwrap_or(0.0).max(high));
            self.priced += r.n;
            self.pers
                .insert(format!("{}/{}", r.listing_type, per.unwrap_or_default()));
            if let Some(low) = low {
                self.min = least(self.min, low);
                // A motorbike by the month is no home.
                let home = matches!(
                    glyph,
                    MapGlyph::Apartment | MapGlyph::House | MapGlyph::Room
                );
                if r.listing_type == "rent" && home && per == Some("month") {
                    self.monthly += r.n;
                    self.lowest_monthly = least(self.lowest_monthly, low);
                }
            }
        }
        *self.kinds.entry(glyph).or_default() += r.n;
        self.id.clone_from(&r.id);
        self.price = r.high.map(float15).unwrap_or_default();
        self.currency.clone_from(&r.currency);
    }

    /// The commonest kind; on a tie a named kind, then by the name.
    fn glyph(&self) -> MapGlyph {
        let name = |glyph: MapGlyph| format!("{glyph:?}").to_ascii_lowercase();
        let first = self.kinds.iter().min_by(|a, b| {
            let other = |glyph: MapGlyph| glyph == MapGlyph::Other;
            b.1.cmp(a.1)
                .then_with(|| other(*a.0).cmp(&other(*b.0)))
                .then_with(|| name(*a.0).cmp(&name(*b.0)))
        });
        first.map_or(MapGlyph::Other, |(glyph, _)| *glyph)
    }

    fn point(self, at: String) -> Point {
        let glyph = self.glyph();
        let (one, all_jobs) = (self.n == 1, self.jobs == self.n);
        let (mut min, mut max) = (self.min, self.max);
        if let Some((from, to)) = self.pay.filter(|_| all_jobs) {
            (min, max) = (Some(from), Some(to));
        }
        let foreign = one && self.currency != DONG;
        if foreign {
            min = Some(self.price);
        }
        // A price speaks for a place only where it is most of what is there.
        let one_kind = self.pers.len() == 1 && self.priced * 2 >= self.n;
        Point {
            at,
            lat: self.place.lat,
            lng: self.place.lng,
            n: self.n,
            min,
            max,
            glyph,
            approx: self.place.approx,
            logos: self.logos,
            per: self.pers.into_iter().next().filter(|_| one_kind),
            mo: self.lowest_monthly,
            homes: self.lowest_monthly.map(|_| self.monthly),
            id: self.id.filter(|id| one && !id.is_empty()),
            cur: foreign.then_some(self.currency),
            job: all_jobs,
        }
    }
}

/// `priced`: what has a price, or else what has none, so that one free item does not hide what the others start at.
async fn groups(
    feeds: &Feeds,
    memo: &RequestMemo,
    filters: &[ListingWhere],
    priced: bool,
) -> Result<Vec<Group>, FeedError> {
    let zero = Scalar::Number(0.0.into());
    let price = if priced {
        Test::Above(zero)
    } else {
        Test::AtMost(zero)
    };
    let price = ListingWhere::Is(Column::Price, price);
    let filter = scoped(feeds, memo, filters, [price]).await?;
    let mut sql = QueryBuilder::new(
        r#"SELECT l.lat, l.lng, l.city, l.district, l."subcategorySlug" AS subcategory, l."listingType" AS listing_type, l.currency,
 l."priceUnit" AS unit, count(*) AS n, min(l.price) AS low, max(l.price) AS high, min(l.id) AS id FROM "Listing" l WHERE "#,
    );
    filter.push_sql(&mut sql, "l");
    sql.push(" GROUP BY 1, 2, 3, 4, 5, 6, 7, 8");
    let db = &feeds.listings().db;
    Ok(sql.build_query_as().fetch_all(db).await?)
}

fn locale(a: &str, b: &str) -> Ordering {
    static ORDER: LazyLock<Option<LocaleOrder>> =
        LazyLock::new(|| LocaleOrder::new(Collation::Default));
    ORDER
        .as_ref()
        .map_or_else(|| a.cmp(b), |order| order.compare(a, b))
}

async fn points(feeds: &Feeds, p: &Query) -> Result<(Points, &'static str), FeedError> {
    let memo = RequestMemo::new();
    let filters = filters(feeds, &memo, p).await?;
    let (mut rows, unpriced) = tokio::try_join!(
        groups(feeds, &memo, &filters, true),
        groups(feeds, &memo, &filters, false)
    )?;
    rows.extend(unpriced);
    let names = rows.iter().map(|row| row.name.named());
    let wards = feeds.map_areas().wards_of(names).await;
    let mut sums: IndexMap<String, Sum> = IndexMap::new();
    for row in &rows {
        if let Some(place) = row_place(&row.name.named(), &wards) {
            let sum = sums.entry(point_at(place));
            sum.or_insert_with(|| Sum::at(place)).add(row);
        }
    }
    let logos = if rows.iter().any(|row| row.listing_type == "job") {
        hiring(feeds, &memo, &filters, &wards, &mut sums).await?
    } else {
        IndexMap::new()
    };
    let mut sums: Vec<(String, Sum)> = sums.into_iter().collect();
    sums.sort_by(|(a, x), (b, y)| y.n.cmp(&x.n).then_with(|| locale(a, b)));
    let points = sums.into_iter().take(MAX_POINTS);
    let points = points.map(|(at, sum)| sum.point(at)).collect();
    Ok((Points { points, logos }, kept(&wards)))
}

/// Who is hiring, by the logos /schools already shows. A failed read costs the logos alone.
async fn hiring(
    feeds: &Feeds,
    memo: &RequestMemo,
    filters: &[ListingWhere],
    wards: &Wards,
    sums: &mut IndexMap<String, Sum>,
) -> Result<IndexMap<String, String>, FeedError> {
    let jobs = [
        ListingWhere::Is(
            Column::ListingType,
            Test::Equals(Scalar::Text("job".to_owned())),
        ),
        ListingWhere::Is(Column::AffiliateUrl, Test::NotNull),
    ];
    let rows = match scoped(feeds, memo, filters, jobs).await {
        Ok(filter) => card_rows(feeds, &filter, MAX_JOBS).await,
        Err(error) => Err(error),
    };
    let rows = rows.unwrap_or_else(|error| {
        tracing::warn!(%error, "[GET /api/listings/map] the jobs could not be read");
        Vec::new()
    });
    let now = DbTime::now();
    let mut hirers = Vec::new();
    for row in &rows {
        // A row whose card cannot be made has no logo; its place stays.
        let Ok(card) = serialize_listing_card(row, now) else {
            tracing::warn!(id = %row.id, "[GET /api/listings/map] a job's card cannot be made");
            continue;
        };
        if let Some(employer) = card.job_employer.flatten().filter(|e| !e.is_empty()) {
            hirers.push((row, employer));
        }
    }
    let asked: Vec<_> = hirers
        .iter()
        .map(|(row, employer)| (employer.clone(), row.city.clone()))
        .collect();
    let logos = job_logos(&feeds.listings().db, &asked).await;
    let mut seen: HashMap<String, IndexMap<&str, i64>> = HashMap::new();
    for (row, employer) in &hirers {
        let place = row_place(
            &Named {
                lat: row.lat,
                lng: row.lng,
                city: &row.city,
                district: row.district.as_deref(),
            },
            wards,
        );
        if let (Some(place), Some(logo)) = (place, logos.get(&logo_key(employer, &row.city))) {
            let here = seen.entry(point_at(place)).or_default();
            *here.entry(logo).or_default() += 1;
        }
    }
    for (at, here) in seen {
        // Only where most of what is here are jobs.
        if let Some(sum) = sums.get_mut(&at).filter(|sum| sum.jobs * 2 >= sum.n) {
            let mut here: Vec<(&str, i64)> = here.into_iter().collect();
            here.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| locale(a.0, b.0)));
            let here = here.into_iter().take(POINT_LOGOS);
            sum.logos = here.map(|(logo, _)| logo.to_owned()).collect();
        }
    }
    Ok(logos)
}
