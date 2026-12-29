//! `src/app/api/listings/buildings/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! The map's building pins: one row for each project, counted over everything the feed's filters find. Name, picture and place
//! come from the table of projects; a project the table does not know is left out. Any failure is an empty list.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use axum::{
    Router,
    extract::RawQuery,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::listing_where::{Column, ListingWhere, Test};
use eno_base::taxonomy::migrate_legacy_category_params;
use eno_core::cx::Cx;
use eno_core::edition_scope::RequestMemo;
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_db::{DbError, DbTime, float15};
use eno_guard::{Json, only_get};
use indexmap::IndexMap;
use js_compat::url::{Query, parse_query};
use serde::{Deserialize, Serialize};

use crate::feed_query::{FeedError, Feeds};
use crate::listing_map_glyph::{MapGlyph, map_glyph_for};

const CACHE: &str = "public, max-age=30, s-maxage=120, stale-while-revalidate=300";

/// `REVER_BUILDINGS`, from `rust/contract/rever-buildings.json` (`scripts/contract/export.ts`). A test reads it.
static BUILDINGS: LazyLock<HashMap<String, Building>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/rever-buildings.json"))
        .unwrap_or_default()
});

#[derive(Debug, Deserialize)]
struct Building {
    slug: String,
    name: String,
    hero: Option<String>,
    lat: f64,
    lng: f64,
    district: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pin {
    key: &'static str,
    name: &'static str,
    hero: Option<&'static str>,
    lat: f64,
    lng: f64,
    district: Option<&'static str>,
    count: i64,
    min_price: Option<f64>,
    max_price: Option<f64>,
    glyph: MapGlyph,
}

#[derive(Debug, Default, Serialize)]
struct Pins {
    buildings: Vec<Pin>,
    total: i64,
}

/// `feeds`: the process's own, the one the feed answers from.
pub fn routes(feeds: Feeds) -> Router<Cx> {
    let get = async move |RawQuery(query): RawQuery| answer(&feeds, query.as_deref()).await;
    Router::new().route("/api/listings/buildings", only_get(get))
}

async fn answer(feeds: &Feeds, query: Option<&str>) -> Response {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let pairs = parse_query(&format!("?{}", query.unwrap_or_default()));
    let p = migrate_legacy_category_params(&pairs);
    match pins(feeds, &p).await {
        Ok(pins) => ([(header::CACHE_CONTROL, CACHE)], Json(pins)).into_response(),
        // The map falls back to ordinary pins. No Cache-Control, so the failure is not kept.
        Err(error) => {
            error.note();
            Json(Pins::default()).into_response()
        }
    }
}

/// One group of the query.
#[derive(sqlx::FromRow)]
struct Row {
    building: Option<String>,
    subcategory: Option<String>,
    count: i64,
    min: Option<f64>,
    max: Option<f64>,
}

#[derive(Default)]
struct Sum {
    count: i64,
    min: Option<f64>,
    max: Option<f64>,
    by_glyph: Vec<(MapGlyph, i64)>,
}

async fn pins(feeds: &Feeds, p: &Query) -> Result<Pins, FeedError> {
    let memo = RequestMemo::new();
    let resolved = feeds.resolve_feed_filters(Some(&memo), p, DbTime::now(), false);
    let filters = resolved.await?;
    let mut wanted = filters.without(&[]);
    wanted.push(ListingWhere::Is(Column::BuildingKey, Test::NotNull));
    let listings = feeds.listings();
    // Teachers are left out, as `scopedListingWhere` does when nothing asks for them.
    let scope = listings.edition.scoped_listing(Some(&memo), false).await?;
    let scoped = scope.and_onto(ListingWhere::And(wanted));
    let scoped = listings.suited(scoped, None).await?;
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT l."buildingKey" AS building, l."subcategorySlug" AS subcategory, count(*) AS count, min(l.price) AS min, max(l.price) AS max FROM "Listing" l WHERE "#,
    );
    scoped.push_sql(&mut sql, "l");
    // TypeScript gives no order; one here, so that equal counts keep their place from one request to the next.
    sql.push(r#" GROUP BY 1, 2 ORDER BY l."buildingKey", l."subcategorySlug""#);
    let rows: Vec<Row> = sql
        .build_query_as()
        .fetch_all(&listings.db)
        .await
        .map_err(DbError::from)?;
    Ok(merge(rows))
}

/// Most units first; on a tie a classified kind before `other`, then by name.
fn dominant(by_glyph: &[(MapGlyph, i64)]) -> MapGlyph {
    let name = |glyph: MapGlyph| format!("{glyph:?}").to_ascii_lowercase();
    by_glyph
        .iter()
        .min_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| (a.0 == MapGlyph::Other).cmp(&(b.0 == MapGlyph::Other)))
                .then_with(|| name(a.0).cmp(&name(b.0)))
        })
        .map_or(MapGlyph::Other, |(glyph, _)| *glyph)
}

fn merge(rows: Vec<Row>) -> Pins {
    let mut merged: IndexMap<String, Sum> = IndexMap::new();
    for row in rows {
        let Some(building) = row.building.filter(|b| !b.is_empty()) else {
            continue;
        };
        let sum = merged.entry(building).or_default();
        sum.count += row.count;
        if let Some(min) = row.min {
            sum.min = Some(sum.min.map_or(min, |kept| kept.min(min)));
        }
        if let Some(max) = row.max {
            sum.max = Some(sum.max.map_or(max, |kept| kept.max(max)));
        }
        let glyph = map_glyph_for(row.subcategory.as_deref());
        match sum.by_glyph.iter_mut().find(|(g, _)| *g == glyph) {
            Some((_, count)) => *count += row.count,
            None => sum.by_glyph.push((glyph, row.count)),
        }
    }
    let mut buildings: Vec<Pin> = merged
        .into_iter()
        .filter_map(|(key, sum)| {
            let meta = BUILDINGS.get(&key)?;
            Some(Pin {
                key: &meta.slug,
                name: &meta.name,
                hero: meta.hero.as_deref(),
                lat: meta.lat,
                lng: meta.lng,
                district: meta.district.as_deref(),
                count: sum.count,
                min_price: sum.min.map(float15),
                max_price: sum.max.map(float15),
                glyph: dominant(&sum.by_glyph),
            })
        })
        .collect();
    // Stable: equal counts stay in the order of the rows.
    buildings.sort_by_key(|pin| std::cmp::Reverse(pin.count));
    let total = buildings.iter().map(|pin| pin.count).sum();
    Pins { buildings, total }
}
