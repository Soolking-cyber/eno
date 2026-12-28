//! `src/lib/teachers/revalidate.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::district_canonical::{canonical_district_slug, is_curated};
use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_bridge::Purge;
use js_compat::text::trim;

use crate::cx::Cx;

/// `legacyDistrictKey`: an old free-text district as its curated key, else empty. The function of `profile.rs` is above this crate.
fn legacy_district_key(district: Option<&str>) -> String {
    let district = trim(district.unwrap_or_default());
    if district.is_empty() {
        return String::new();
    }
    let slug = canonical_district_slug(district);
    if is_curated(&slug) {
        slug
    } else {
        String::new()
    }
}

/// The district pages a teacher stands on. `row`: `currentDistrictKey` and `currentDistrict`.
#[must_use]
pub fn district_pages_of(row: Option<(Option<&str>, Option<&str>)>) -> Vec<Option<String>> {
    row.map_or_else(Vec::new, |(key, district)| {
        vec![key.map(str::to_owned), Some(legacy_district_key(district))]
    })
}

/// The profile, the category, its districts and the home page. The district pages before a change and after it both belong in `districts`.
pub async fn revalidate_teacher_pages(
    cx: &Cx,
    listing_id: Option<&str>,
    districts: &[Option<String>],
) {
    cx.bridge
        .refresh(&cx.db, pages(listing_id, districts))
        .await;
}

fn pages(listing_id: Option<&str>, districts: &[Option<String>]) -> Purge {
    let mut pages = Purge::default();
    if let Some(id) = listing_id.filter(|id| !id.is_empty()) {
        pages.path(&format!("/listings/{id}"));
    }
    pages.path(&format!("/c/{TEACHERS_CATEGORY_SLUG}"));
    // The same page twice counts once.
    for key in districts.iter().flatten().filter(|key| !key.is_empty()) {
        pages.path(&format!("/c/{TEACHERS_CATEGORY_SLUG}/{key}"));
    }
    pages.path("/");
    pages
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn texts(value: &Value) -> Vec<Option<String>> {
        serde_json::from_value(value.clone()).unwrap()
    }

    /// `oracle/pure.ts` recorded the calls of `revalidatePublicPath`.
    #[test]
    fn pages_as_the_typescript() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-revalidate.json"
        ))
        .unwrap();
        let rows = cases["districts"].as_array().unwrap();
        assert!(rows.len() > 60);
        for case in rows {
            let row = case[0].as_array();
            let row = row.map(|row| (row[0].as_str(), row[1].as_str()));
            assert_eq!(json!(district_pages_of(row)), case[1], "{case}");
        }
        for case in cases["pages"].as_array().unwrap() {
            let got = pages(case[0].as_str(), &texts(&case[1]));
            let want: Vec<String> = serde_json::from_value(case[2].clone()).unwrap();
            // The fields of `Purge` are its own; printed, the paths come first.
            let printed = format!("{got:?}");
            assert!(
                printed.starts_with(&format!("Purge {{ paths: {want:?}, patterns: [], tags: []")),
                "{case}: {printed}"
            );
        }
    }
}
