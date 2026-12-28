//! `src/lib/geo.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.
//!
//! `getListingCoordinates` is used by browser components only and stays in TypeScript. `canonicalDistrictSlug`
//! (`district-canonical.ts`, another unit) comes in as a value: [`CanonicalDistrict`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `canonicalDistrictSlug`.
pub type CanonicalDistrict<'a> = &'a dyn Fn(&str) -> String;

/// The circle of a listing without a stored point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub lat: f64,
    pub lng: f64,
    pub radius_m: u32,
}

/// `placeCoordinates`. `matched: false` means the point is a guess.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    pub lat: f64,
    pub lng: f64,
    pub matched: bool,
    pub by_district: bool,
}

/// The fallback point: `PLACE_COORDS.hochiminhcity`.
const FALLBACK_KEY: &str = "hochiminhcity";

/// The three tables of `geo.ts`, exported (`rust/contract/geo-places.json`).
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    place_coords: HashMap<String, (f64, f64)>,
    districts: HashMap<String, (f64, f64)>,
    hcmc_district_centres: HashMap<String, (f64, f64)>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        // Compiled in, and read by the tests below: it cannot be broken where they pass.
        serde_json::from_str(include_str!("../../../contract/geo-places.json")).unwrap_or_default()
    })
}

/// A point on earth that is not the zero a writer left behind.
#[must_use]
pub fn has_real_coords(lat: Option<f64>, lng: Option<f64>) -> bool {
    let (Some(lat), Some(lng)) = (lat, lng) else {
        return false;
    };
    if !lat.is_finite() || !lng.is_finite() || (lat == 0.0 && lng == 0.0) {
        return false;
    }
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng)
}

/// `normalizePlace`; `None` is `""`.
#[must_use]
pub fn normalize_place(v: Option<&str>) -> String {
    eno_geo::normalize_place(v.unwrap_or_default())
}

#[must_use]
pub fn place_coordinates(
    city: Option<&str>,
    district: Option<&str>,
    canonical: CanonicalDistrict<'_>,
) -> Placed {
    let t = tables();
    let district_key = normalize_place(district);
    let by_district = match district {
        Some(district) if !district_key.is_empty() => t
            .districts
            .get(&district_key)
            .or_else(|| t.hcmc_district_centres.get(&canonical(district))),
        _ => None,
    };
    let by_city = t.place_coords.get(&normalize_place(city));
    // The district only wins inside its own city.
    let belongs = match (by_city, by_district) {
        (Some(c), Some(d)) => (c.0 - d.0).abs() < 0.6 && (c.1 - d.1).abs() < 0.6,
        _ => false,
    };
    let point = if belongs { by_district } else { by_city };
    let (lat, lng) = point
        .or_else(|| t.place_coords.get(FALLBACK_KEY))
        .copied()
        .unwrap_or_default();
    Placed {
        lat,
        lng,
        matched: by_city.is_some(),
        by_district: belongs,
    }
}

/// `approximateArea` of `{ city, district }`; `None` where the city is not recognised.
#[must_use]
pub fn approximate_area(
    city: Option<&str>,
    district: Option<&str>,
    canonical: CanonicalDistrict<'_>,
) -> Option<Area> {
    let p = place_coordinates(city, district, canonical);
    p.matched.then_some(Area {
        lat: p.lat,
        lng: p.lng,
        radius_m: if p.by_district { 1500 } else { 4000 },
    })
}

/// `unplacedWard`: `(name, province)` of a ward no hand point places.
#[must_use]
pub fn unplaced_ward(
    city: Option<&str>,
    district: Option<&str>,
    canonical: CanonicalDistrict<'_>,
) -> Option<(String, String)> {
    let name = js_compat::text::trim(district?);
    let province = js_compat::text::trim(city?);
    if name.is_empty()
        || province.is_empty()
        || normalize_place(Some(name)) == normalize_place(Some(province))
    {
        return None;
    }
    let p = place_coordinates(Some(province), Some(name), canonical);
    (p.matched && !p.by_district).then(|| (name.to_owned(), province.to_owned()))
}

#[must_use]
pub fn ward_area_key(city: Option<&str>, district: Option<&str>) -> String {
    format!("{}|{}", normalize_place(city), normalize_place(district))
}

/// Great-circle distance in km between two `(lat, lng)` points.
#[must_use]
pub fn haversine_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    const R: f64 = 6371.0;
    let pi = std::f64::consts::PI;
    let d_lat = ((b.0 - a.0) * pi) / 180.0;
    let d_lng = ((b.1 - a.1) * pi) / 180.0;
    let la1 = (a.0 * pi) / 180.0;
    let la2 = (b.0 * pi) / 180.0;
    let h = (d_lat / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (d_lng / 2.0).sin().powi(2);
    2.0 * R * h.sqrt().asin()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn close(ours: f64, theirs: &Value) -> bool {
        // `JSON.stringify` writes NaN as null.
        theirs
            .as_f64()
            .map_or(ours.is_nan(), |t| (ours - t).abs() < 1e-9)
    }

    #[test]
    fn the_tables_are_those_of_the_typescript_code() {
        let t = tables();
        assert_eq!(
            (
                t.place_coords.len(),
                t.districts.len(),
                t.hcmc_district_centres.len()
            ),
            (44, 16, 24)
        );
    }

    #[test]
    fn places_as_the_typescript_places_them() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/geo-places.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let (city, district) = (case["city"].as_str(), case["district"].as_str());
            // What `canonicalDistrictSlug` answered for this district: that function is another unit's.
            let canonical = |d: &str| {
                assert_eq!(Some(d), district);
                case["slug"].as_str().unwrap().to_owned()
            };
            let p = place_coordinates(city, district, &canonical);
            let theirs = &case["placed"];
            assert!(
                close(p.lat, &theirs["lat"]) && close(p.lng, &theirs["lng"]),
                "{line}"
            );
            assert_eq!(p.matched, theirs["matched"], "{line}");
            assert_eq!(p.by_district, theirs["byDistrict"], "{line}");
            let area = approximate_area(city, district, &canonical);
            assert_eq!(
                serde_json::to_value(area).unwrap().is_null(),
                case["area"].is_null(),
                "{line}"
            );
            if let Some(a) = area {
                assert_eq!(a.radius_m, case["area"]["radiusM"], "{line}");
                assert!(close(a.lat, &case["area"]["lat"]), "{line}");
            }
            // `unplacedWard` hands the trimmed district on.
            let trimmed = |_: &str| case["slug"].as_str().unwrap().to_owned();
            let ward = unplaced_ward(city, district, &trimmed)
                .map(|(name, province)| serde_json::json!({ "name": name, "province": province }));
            assert_eq!(ward.unwrap_or_default(), case["ward"], "{line}");
            assert_eq!(ward_area_key(city, district), case["key"], "{line}");
            n += 1;
        }
        assert!(n > 250, "{n}");
    }

    #[test]
    fn coordinates_and_distances() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/geo-points.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            // NaN and the infinities are written as words.
            let number = |v: &Value| match v.as_str() {
                Some(word) => Some(js_compat::number::from_text(word)),
                None => v.as_f64(),
            };
            if let Some(real) = case["real"].as_bool() {
                assert_eq!(
                    has_real_coords(number(&case["a"]), number(&case["b"])),
                    real,
                    "{line}"
                );
            } else {
                let at = |v: &Value| (number(&v[0]).unwrap(), number(&v[1]).unwrap());
                let km = haversine_km(at(&case["a"]), at(&case["b"]));
                assert!(close(km, &case["km"]), "{line}: {km}");
            }
            n += 1;
        }
        assert!(n > 250, "{n}");
    }
}
