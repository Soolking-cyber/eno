//! `src/lib/geo-radius.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::listing_where::{Column, ListingWhere, Scalar, Test};
use js_compat::url::Query;

/// The rectangle that is searched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lng: f64,
    pub max_lng: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiusQuery {
    pub lat: f64,
    pub lng: f64,
    pub radius_km: f64,
}

/// `lat`, `lng`, `radiusKm` of a query string; `None` where no search area was asked for. Nothing is clamped.
#[must_use]
pub fn parse_radius_params(q: &Query) -> Option<RadiusQuery> {
    // `Number('')` is 0, so a blank value is absent before it is read.
    let raw = |name: &str| {
        q.get(name)
            .filter(|v| !js_compat::text::trim(v).is_empty())
            .map(js_compat::number::from_text)
            .filter(|n| n.is_finite())
    };
    let (lat, lng, radius_km) = (raw("lat")?, raw("lng")?, raw("radiusKm")?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
        return None;
    }
    if radius_km <= 0.0 || radius_km > 25.0 {
        return None;
    }
    Some(RadiusQuery {
        lat,
        lng,
        radius_km,
    })
}

#[must_use]
pub fn radius_bounding_box(q: &RadiusQuery) -> BBox {
    const KM_PER_DEG_LAT: f64 = 110.574;
    const KM_PER_DEG_LNG: f64 = 111.320;
    let d_lat = q.radius_km / KM_PER_DEG_LAT;
    let cos = ((q.lat * std::f64::consts::PI) / 180.0).cos().max(0.01);
    let d_lng = q.radius_km / (KM_PER_DEG_LNG * cos);
    BBox {
        min_lat: (q.lat - d_lat).max(-90.0),
        max_lat: (q.lat + d_lat).min(90.0),
        min_lng: (q.lng - d_lng).max(-180.0),
        max_lng: (q.lng + d_lng).min(180.0),
    }
}

/// `radiusWhere`: four range bounds, and both columns there.
#[must_use]
pub fn radius_where(q: &RadiusQuery) -> ListingWhere {
    let b = radius_bounding_box(q);
    let is = |column, test| ListingWhere::Is(column, test);
    let number = |n: f64| Scalar::Number(n.into());
    ListingWhere::And(vec![
        is(Column::Lat, Test::NotNull),
        is(Column::Lat, Test::AtLeast(number(b.min_lat))),
        is(Column::Lat, Test::AtMost(number(b.max_lat))),
        is(Column::Lng, Test::NotNull),
        is(Column::Lng, Test::AtLeast(number(b.min_lng))),
        is(Column::Lng, Test::AtMost(number(b.max_lng))),
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_the_typescript_reads_and_draws() {
        let (mut n, mut some) = (0, 0);
        for line in include_str!("../tests/fixtures/geo-radius.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let ours = parse_radius_params(&Query::parse(case["q"].as_str().unwrap()));
            n += 1;
            let Some(q) = ours else {
                assert!(case["parsed"].is_null(), "{line}");
                continue;
            };
            some += 1;
            let close = |ours: f64, theirs: &Value| (ours - theirs.as_f64().unwrap()).abs() < 1e-9;
            let p = &case["parsed"];
            assert!(close(q.lat, &p["lat"]) && close(q.lng, &p["lng"]), "{line}");
            assert!(close(q.radius_km, &p["radiusKm"]), "{line}");
            let b = radius_bounding_box(&q);
            let t = &case["box"];
            assert!(
                close(b.min_lat, &t["minLat"]) && close(b.max_lat, &t["maxLat"]),
                "{line}"
            );
            assert!(
                close(b.min_lng, &t["minLng"]) && close(b.max_lng, &t["maxLng"]),
                "{line}"
            );
            let ListingWhere::And(all) = radius_where(&q) else {
                panic!("not an And");
            };
            assert_eq!(all.len(), 6);
        }
        assert!(n > 100 && some > 30, "{n} {some}");
    }
}
