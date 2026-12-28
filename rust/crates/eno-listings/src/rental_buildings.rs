//! `src/lib/rental-buildings.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! Others also import `RENTAL_BUILDINGS`.

use crate::district_rent_cells::RentCell;
use crate::rent_index::{
    APARTMENT_BANDS, MIN_CELL_N, apartment_band, apartment_type, bedroom_count, quantile,
};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use std::sync::LazyLock;

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RentalBuilding {
    pub slug: String,
    /// `Listing.buildingKey`.
    pub key: String,
    /// A `DISTRICTS` slug.
    pub district: String,
    pub label: Value,
    /// The title and H1 place.
    pub search: Value,
}

fn building(
    [slug, key, district]: [&str; 3],
    [en, vi]: [&str; 2],
    [area_en, area_vi]: [&str; 2],
) -> RentalBuilding {
    RentalBuilding {
        slug: slug.to_owned(),
        key: key.to_owned(),
        district: district.to_owned(),
        label: json!({ "en": en, "vi": vi }),
        search: json!({ "en": format!("{en}, {area_en}"), "vi": format!("{vi}, {area_vi}") }),
    }
}

/// The buildings that have their own page, most homes first.
pub static RENTAL_BUILDINGS: LazyLock<[RentalBuilding; 12]> = LazyLock::new(|| {
    const D1: [&str; 2] = ["District 1", "Quận 1"];
    const D2: [&str; 2] = ["District 2", "Quận 2"];
    const D4: [&str; 2] = ["District 4", "Quận 4"];
    const NHA_BE: [&str; 2] = ["Nha Be", "Nhà Bè"];
    const BINH_THANH: [&str; 2] = ["Binh Thanh", "Bình Thạnh"];
    let one = |slug: &str, district: &str, label: &str, area: [&str; 2]| {
        building([slug, slug, district], [label, label], area)
    };
    [
        building(
            ["masteri-thao-dien", "masteri-thao-dien", "d2"],
            ["Masteri Thao Dien", "Masteri Thảo Điền"],
            D2,
        ),
        one("empire-city", "d2", "Empire City", D2),
        building(
            ["diamond-island", "dao-kim-cuong-diamond-island", "d2"],
            ["Diamond Island", "Đảo Kim Cương"],
            D2,
        ),
        one("the-marq", "d1", "The Marq", D1),
        one("masteri-millennium", "d4", "Masteri Millennium", D4),
        one("celesta-rise", "nha-be", "Celesta Rise", NHA_BE),
        one("feliz-en-vista", "d2", "Feliz en Vista", D2),
        building(
            ["lumiere-riverside", "masterise-lumiere-riverside", "d2"],
            ["Lumiere Riverside", "Lumiere Riverside"],
            D2,
        ),
        one("sunwah-pearl", "binh-thanh", "Sunwah Pearl", BINH_THANH),
        one("estella-heights", "d2", "Estella Heights", D2),
        building(
            ["the-river-thu-thiem", "the-river-thu-thiem", "d2"],
            ["The River Thu Thiem", "The River Thủ Thiêm"],
            D2,
        ),
        one(
            "vinhomes-central-park",
            "binh-thanh",
            "Vinhomes Central Park",
            BINH_THANH,
        ),
    ]
});

#[must_use]
pub fn rental_building_for_slug(s: &str) -> Option<&'static RentalBuilding> {
    RENTAL_BUILDINGS.iter().find(|b| b.slug == s)
}

#[must_use]
pub fn rental_building_for_key(k: Option<&str>) -> Option<&'static RentalBuilding> {
    let k = k.filter(|k| !k.is_empty())?;
    RENTAL_BUILDINGS.iter().find(|b| b.key == k)
}

/// The building's median asking rents by apartment size, from `(price, attributes)` rows: no figure from fewer than ten homes.
#[must_use]
pub fn building_rent_cells(rows: &[(Option<f64>, Option<&str>)]) -> Vec<RentCell> {
    APARTMENT_BANDS
        .iter()
        .filter_map(|&kind| {
            let mut prices: Vec<f64> = rows
                .iter()
                .filter(|(_, a)| {
                    apartment_band(bedroom_count(*a), apartment_type(*a).as_deref()) == Some(kind)
                })
                .filter_map(|(price, _)| *price)
                .filter(|p| *p > 0.0)
                .collect();
            prices.sort_by(f64::total_cmp);
            (prices.len() as i64 >= MIN_CELL_N).then(|| RentCell {
                kind: Value::from(kind.as_str()),
                median: quantile(&prices, 0.5),
                n: prices.len() as f64,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-46-buildings.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            let slug = |b: Option<&RentalBuilding>| {
                b.map_or(Value::Null, |b| Value::String(b.slug.clone()))
            };
            match v["fn"].as_str() {
                Some("table") => {
                    assert_eq!(serde_json::to_string(&*RENTAL_BUILDINGS).unwrap(), v["out"])
                }
                Some("slug") => assert_eq!(
                    slug(rental_building_for_slug(v["in"].as_str().unwrap())),
                    v["out"],
                    "{v}"
                ),
                Some("key") => assert_eq!(
                    slug(rental_building_for_key(v["in"].as_str())),
                    v["out"],
                    "{v}"
                ),
                _ => {
                    let rows: Vec<(Option<f64>, Option<&str>)> = v["in"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| (r[0].as_f64(), r[1].as_str()))
                        .collect();
                    let got = building_rent_cells(&rows);
                    assert_eq!(
                        js_compat::json::stringify(&got).unwrap(),
                        v["out"].as_str().unwrap(),
                        "{v}"
                    );
                }
            }
            n += 1;
        }
        assert!(n > 80, "{n}");
    }
}
