//! `src/lib/map-area.ts` and the rows' part of `src/lib/map-points.ts`: where a listing stands on the browse map, and the area a
//! reader searches there: what the map draws inside it, not only the listings with a point of their own.

use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
    time::{Duration, Instant},
};

use eno_base::district_canonical::canonical_district_slug;
use eno_base::geo::{has_real_coords, place_coordinates, unplaced_ward, ward_area_key};
use eno_base::geo_radius::{BBox, RadiusQuery, radius_bounding_box};
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::Db;
use eno_db::sqlx::QueryBuilder;
use eno_geo::WardCentres;
use indexmap::IndexSet;
use js_compat::number::from_text;
use js_compat::url::Query;
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::feed_query::FeedError;

const TTL: Duration = Duration::from_mins(5);
/// How long names stand that were placed without the centres of wards.
const RETRY: Duration = Duration::from_secs(10);
/// A read that failed is the answer of all who waited for it.
const SHARED: Duration = Duration::from_secs(1);
/// Past this many wards a row stands on its city.
const MAX_WARDS: usize = 400;

#[derive(Deserialize)]
struct Tower {
    slug: String,
    lat: f64,
    lng: f64,
}

/// `REVER_BUILDINGS`: the projects the building pins draw.
static TOWERS: LazyLock<BTreeMap<String, Tower>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/rever-buildings.json")).unwrap_or_default()
});

/// The area is one searched from the map: half its width in km.
#[must_use]
pub fn map_area_width(p: &Query) -> Option<f64> {
    let wide = from_text(p.get("mapArea").filter(|value| !value.is_empty())?);
    (wide > 0.0 && wide <= 25.0).then_some(wide)
}

fn number(value: f64) -> Scalar {
    Scalar::Number(value.into())
}

/// `NO_POINT`
#[must_use]
pub fn no_point() -> ListingWhere {
    let zero = |column| ListingWhere::Is(column, Test::Equals(number(0.0)));
    ListingWhere::Or(vec![
        ListingWhere::Is(Column::Lat, Test::Null),
        ListingWhere::Is(Column::Lng, Test::Null),
        ListingWhere::And(vec![zero(Column::Lat), zero(Column::Lng)]),
    ])
}

/// The listings that are no unit of a project the building pins draw.
#[must_use]
pub fn outside_towers() -> ListingWhere {
    let towers = TOWERS.keys().cloned().map(Scalar::Text).collect();
    ListingWhere::Or(vec![
        ListingWhere::Is(Column::BuildingKey, Test::Null),
        ListingWhere::Is(Column::BuildingKey, Test::NotIn(towers)),
    ])
}

/// What a listing says of its place.
#[derive(Clone, Copy, Debug)]
pub struct Named<'a> {
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub city: &'a str,
    pub district: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lat: f64,
    pub lng: f64,
    /// The centre of the area the listing names, never an address.
    pub approx: bool,
}

/// The centres of wards, by [`ward_area_key`].
#[derive(Clone, Debug, Default)]
pub struct Wards {
    areas: HashMap<String, (f64, f64)>,
    /// They could not be read, so an answer without them is not kept.
    pub failed: bool,
}

/// `rowPlace`: the stored point, else the centre of the area; `None` where the city is not one we know.
#[must_use]
pub fn row_place(row: &Named<'_>, wards: &Wards) -> Option<Place> {
    if let (true, Some(lat), Some(lng)) = (has_real_coords(row.lat, row.lng), row.lat, row.lng) {
        return Some(Place {
            lat,
            lng,
            approx: false,
        });
    }
    let named = row.district.filter(|district| !district.is_empty());
    let ward = named.and_then(|_| {
        let key = ward_area_key(Some(row.city), row.district);
        wards.areas.get(&key)
    });
    if let Some(&(lat, lng)) = ward {
        return Some(Place {
            lat,
            lng,
            approx: true,
        });
    }
    let p = place_coordinates(Some(row.city), row.district, &canonical_district_slug);
    p.matched.then_some(Place {
        lat: p.lat,
        lng: p.lng,
        approx: true,
    })
}

/// A (city, district) that listings without a point name, and where the map stands it.
struct Unplaced {
    city: String,
    district: Option<String>,
    lat: f64,
    lng: f64,
}

/// What the process remembers of the map's areas.
pub struct MapAreas {
    centres: WardCentres<Db>,
    /// Until when they stand. Held while it is read, so that one reads for all who wait.
    unplaced: Mutex<Option<(Instant, Result<Vec<Unplaced>, FeedError>)>>,
}

impl MapAreas {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self {
            centres: WardCentres::new(db),
            unplaced: Mutex::default(),
        }
    }

    /// `wardsOf`: the centres for the rows that name a ward and have no point.
    pub async fn wards_of<'a>(&self, rows: impl Iterator<Item = Named<'a>>) -> Wards {
        let mut pairs = IndexSet::new();
        for row in rows {
            if row.lat.is_none_or(|lat| lat == 0.0)
                && let Some((ward, province)) =
                    unplaced_ward(Some(row.city), row.district, &canonical_district_slug)
            {
                pairs.insert((province, ward));
            }
        }
        if pairs.is_empty() {
            return Wards::default();
        }
        let pairs: Vec<_> = pairs.into_iter().take(MAX_WARDS).collect();
        match self.centres.of(&pairs).await {
            Ok(areas) => Wards {
                areas,
                failed: false,
            },
            Err(_) => Wards {
                failed: true,
                ..Wards::default()
            },
        }
    }

    /// The names of [`Unplaced`] inside `area`, as a filter.
    async fn named_inside(
        &self,
        db: &Db,
        edition: &EditionScope,
        memo: Option<&RequestMemo>,
        area: &BBox,
    ) -> Result<Vec<ListingWhere>, FeedError> {
        let mut kept = self.unplaced.lock().await;
        let stands = kept.as_ref().filter(|(until, _)| Instant::now() <= *until);
        if stands.is_none() {
            let read = self.read_unplaced(db, edition, memo).await;
            let life = match &read {
                Ok((_, true)) => TTL,
                Ok((_, false)) => RETRY,
                Err(_) => SHARED,
            };
            *kept = Some((Instant::now() + life, read.map(|(rows, _)| rows)));
        }
        let rows = match &*kept {
            Some((_, Ok(rows))) => rows.as_slice(),
            Some((_, Err(error))) => return Err(error.clone()),
            None => &[],
        };
        let inside = rows.iter().filter(|row| within(area, row.lat, row.lng));
        let named = inside.map(|row| named(&row.city, row.district.as_deref()));
        Ok(named.collect())
    }

    /// `true`: with the centres of the wards.
    async fn read_unplaced(
        &self,
        db: &Db,
        edition: &EditionScope,
        memo: Option<&RequestMemo>,
    ) -> Result<(Vec<Unplaced>, bool), FeedError> {
        let scope = edition.scoped_listing(memo, false).await?;
        let mut sql = QueryBuilder::new(r#"SELECT l.city, l.district FROM "Listing" l WHERE "#);
        scope.and_onto(no_point()).push_sql(&mut sql, "l");
        sql.push(" GROUP BY 1, 2");
        let names: Vec<(String, Option<String>)> = sql.build_query_as().fetch_all(db).await?;
        let names = names.iter().map(|(city, district)| Named {
            lat: None,
            lng: None,
            city,
            district: district.as_deref(),
        });
        let wards = self.wards_of(names.clone()).await;
        let placed = names.filter_map(|name| {
            let place = row_place(&name, &wards)?;
            Some(Unplaced {
                city: name.city.to_owned(),
                district: name.district.map(str::to_owned),
                lat: place.lat,
                lng: place.lng,
            })
        });
        Ok((placed.collect(), !wards.failed))
    }

    /// `mapAreaWhere`: a stored point in the box, a listing without one whose area's centre is in it, and the units of a building whose
    /// pin is.
    ///
    /// # Errors
    /// The scope of the edition or the names cannot be read.
    pub async fn filter(
        &self,
        db: &Db,
        edition: &EditionScope,
        memo: Option<&RequestMemo>,
        area: &RadiusQuery,
        wide_km: f64,
    ) -> Result<ListingWhere, FeedError> {
        let wide = radius_bounding_box(&RadiusQuery {
            lat: area.lat,
            lng: area.lng,
            radius_km: wide_km,
        });
        let area = BBox {
            min_lng: wide.min_lng,
            max_lng: wide.max_lng,
            ..radius_bounding_box(area)
        };
        let named = self.named_inside(db, edition, memo, &area).await?;
        let is =
            |column, test: fn(Scalar) -> Test, value| ListingWhere::Is(column, test(number(value)));
        let mut any = vec![ListingWhere::And(vec![
            is(Column::Lat, Test::AtLeast, area.min_lat),
            is(Column::Lat, Test::AtMost, area.max_lat),
            is(Column::Lng, Test::AtLeast, area.min_lng),
            is(Column::Lng, Test::AtMost, area.max_lng),
            outside_towers(),
        ])];
        if !named.is_empty() {
            any.push(ListingWhere::And(vec![
                no_point(),
                outside_towers(),
                ListingWhere::Or(named),
            ]));
        }
        let towers = TOWERS.values().filter(|t| within(&area, t.lat, t.lng));
        let towers: Vec<Scalar> = towers.map(|t| Scalar::Text(t.slug.clone())).collect();
        if !towers.is_empty() {
            any.push(ListingWhere::Is(Column::BuildingKey, Test::In(towers)));
        }
        Ok(ListingWhere::Or(any))
    }
}

fn within(area: &BBox, lat: f64, lng: f64) -> bool {
    (area.min_lat..=area.max_lat).contains(&lat) && (area.min_lng..=area.max_lng).contains(&lng)
}

/// The listings that name exactly this city and district.
#[must_use]
pub fn named(city: &str, district: Option<&str>) -> ListingWhere {
    let equals = |text: &str| Test::Equals(Scalar::Text(text.to_owned()));
    ListingWhere::And(vec![
        ListingWhere::Is(Column::City, equals(city)),
        ListingWhere::Is(Column::District, district.map_or(Test::Null, equals)),
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_project_is_read() {
        assert!(TOWERS.len() > 10);
        assert!(TOWERS.iter().all(|(key, tower)| *key == tower.slug));
    }

    #[test]
    fn only_a_width_in_km_makes_it_an_area_of_the_map() {
        let width = |query: &str| map_area_width(&Query::parse(query));
        assert_eq!(width("mapArea=2.5"), Some(2.5));
        assert_eq!(width("mapArea=%2025%20"), Some(25.0));
        for none in [
            "",
            "mapArea=",
            "mapArea=0",
            "mapArea=25.1",
            "mapArea=x",
            "mapArea=-1",
        ] {
            assert_eq!(width(none), None, "{none}");
        }
    }

    #[test]
    fn a_row_stands_on_its_point_then_its_ward_then_its_city() {
        let row = |lat, lng, city, district| Named {
            lat,
            lng,
            city,
            district,
        };
        let key = ward_area_key(Some("Đà Nẵng"), Some("Hội An"));
        let wards = Wards {
            areas: HashMap::from([(key, (15.88, 108.33))]),
            failed: false,
        };
        let at = |row| row_place(&row, &wards).map(|p| (p.lat, p.lng, p.approx));
        let exact = row(Some(10.5), Some(106.5), "Đà Nẵng", Some("Hội An"));
        assert_eq!(at(exact), Some((10.5, 106.5, false)));
        let ward = row(Some(0.0), Some(0.0), "Đà Nẵng", Some("Hội An"));
        assert_eq!(at(ward), Some((15.88, 108.33, true)));
        let city = at(row(None, None, "Đà Nẵng", None)).unwrap();
        assert!(city.2 && (city.0, city.1) != (15.88, 108.33));
        assert_eq!(at(row(None, None, "Atlantis", Some("Hội An"))), None);
    }
}
