//! `src/lib/district-rent-cells.ts`; unit `shared:lib#11`, note `shared-lib-11.md`.
//!
//! The figures of the rent index that a district page prints. The sitemap lists a district page only when it has one, so both ask
//! [`publishable_cells`].

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rent_index::{
    APARTMENT_BANDS, ApartmentBand, DistrictRow, MIN_CELL_N, RentIndex, RentType, Stats,
};

/// The longest table of the city page, without its first line.
pub const CITY_RENT_DISTRICTS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub en: String,
    pub vi: String,
}

/// A line of the city page; the whole city has no slug.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityRentRow {
    pub slug: String,
    pub place: Place,
    pub studio: Option<f64>,
    pub br1: Option<f64>,
    pub br2: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentCell {
    /// [`ApartmentBand::as_str`] or [`RentType::as_str`].
    pub kind: Value,
    pub median: f64,
    pub n: f64,
}

/// The median, when enough homes stand behind it.
fn published(cells: &IndexMap<String, Stats>, kind: &str) -> Option<f64> {
    let stats = cells.get(kind)?;
    stats.median.filter(|_| stats.n >= MIN_CELL_N as f64)
}

fn cell(cells: &IndexMap<String, Stats>, kind: &str) -> Option<RentCell> {
    Some(RentCell {
        kind: Value::from(kind),
        median: published(cells, kind)?,
        n: cells.get(kind)?.n,
    })
}

fn band_cells(bands: &IndexMap<String, Stats>) -> Vec<RentCell> {
    let of = |band: &ApartmentBand| cell(bands, band.as_str());
    APARTMENT_BANDS.iter().filter_map(of).collect()
}

/// The apartment bands, houses, rooms. The figure for apartments of all sizes only when no band has one: it mostly says which sizes there
/// are.
#[must_use]
pub fn publishable_cells(r: &DistrictRow) -> Vec<RentCell> {
    let mut out = band_cells(&r.bands);
    if out.is_empty() {
        out.extend(cell(&r.cells, RentType::Apartment.as_str()));
    }
    for kind in [RentType::House, RentType::Room] {
        out.extend(cell(&r.cells, kind.as_str()));
    }
    out
}

/// The apartment bands of the whole city, the smallest first.
#[must_use]
pub fn city_band_cells(i: &RentIndex) -> Vec<RentCell> {
    band_cells(&i.city_bands)
}

/// The city, then the districts with the most homes that have a figure. Never a district that others are part of: it counts them again.
#[must_use]
pub fn city_rent_rows(i: &RentIndex) -> Vec<CityRentRow> {
    let line = |slug: &str, en: &str, vi: &str, bands: &IndexMap<String, Stats>| {
        let median = |band: ApartmentBand| published(bands, band.as_str());
        CityRentRow {
            slug: slug.to_owned(),
            place: Place {
                en: en.to_owned(),
                vi: vi.to_owned(),
            },
            studio: median(ApartmentBand::Studio),
            br1: median(ApartmentBand::Br1),
            br2: median(ApartmentBand::Br2),
        }
    };
    let part_of = |d: &'_ DistrictRow| d.part_of.clone().filter(|whole| !whole.is_empty());
    let umbrellas: HashSet<String> = i.districts.iter().filter_map(part_of).collect();
    let mut districts: Vec<&DistrictRow> = i
        .districts
        .iter()
        .filter(|d| !umbrellas.contains(&d.slug))
        .collect();
    districts.sort_by(|a, b| b.total.total_cmp(&a.total));
    let districts = districts
        .iter()
        .map(|d| line(&d.slug, &d.name_en, &d.name, &d.bands))
        .filter(|r| r.studio.or(r.br1).or(r.br2).is_some())
        .take(CITY_RENT_DISTRICTS);
    let mut rows = vec![line("", "Ho Chi Minh City", "TP.HCM", &i.city_bands)];
    rows.extend(districts);
    rows
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    /// `[n, median]` by kind.
    type Short = IndexMap<String, (f64, Option<f64>)>;

    /// Slug, name, English name, part of, total, cells, bands.
    #[derive(Deserialize)]
    struct Row(String, String, String, Option<String>, f64, Short, Short);

    /// `w/shared-lib-11/oracle/cells.ts` recorded it.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        city: Short,
        rows: Vec<Row>,
        publishable: Value,
        city_cells: Value,
        city_rows: Value,
    }

    fn stats(short: Short) -> IndexMap<String, Stats> {
        let one = |(n, median)| Stats {
            n,
            median,
            ..Stats::default()
        };
        short.into_iter().map(|(k, s)| (k, one(s))).collect()
    }

    /// Numbers as a double, because a recording has `5` for `5.0`; the order of the fields counts.
    fn text(value: &Value) -> String {
        js_compat::json::stringify(value).unwrap()
    }

    fn check(lines: &str) -> usize {
        let mut checked = 0;
        for line in lines.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            let districts = case.rows.into_iter().map(|r| DistrictRow {
                slug: r.0,
                name: r.1,
                name_en: r.2,
                part_of: r.3,
                total: r.4,
                cells: stats(r.5),
                bands: stats(r.6),
            });
            let index = RentIndex {
                rules_version: 5.0,
                computed_at: String::new(),
                read: 0.0,
                used: 0.0,
                excluded: IndexMap::new(),
                city_wide: IndexMap::new(),
                city_bands: stats(case.city),
                districts: districts.collect(),
                unassigned: 0.0,
                sources: Vec::new(),
                source_shares: None,
            };
            let cells: Vec<_> = index.districts.iter().map(publishable_cells).collect();
            for (got, want) in [
                (serde_json::to_value(cells), &case.publishable),
                (
                    serde_json::to_value(city_band_cells(&index)),
                    &case.city_cells,
                ),
                (
                    serde_json::to_value(city_rent_rows(&index)),
                    &case.city_rows,
                ),
            ] {
                assert_eq!(text(&got.unwrap()), text(want), "{line}");
            }
            checked += 1;
        }
        checked
    }

    #[test]
    fn as_in_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-11-cells.jsonl");
        assert!(check(cases) > 10);
    }

    /// `SHARED_LIB_11_CELLS`: `oracle/full/cells.jsonl.gz`, unpacked.
    #[test]
    #[ignore = "needs the full recording in SHARED_LIB_11_CELLS"]
    fn the_full_recording_as_in_typescript() {
        let path = std::env::var("SHARED_LIB_11_CELLS").unwrap();
        assert_eq!(check(&std::fs::read_to_string(path).unwrap()), 3000);
    }
}
