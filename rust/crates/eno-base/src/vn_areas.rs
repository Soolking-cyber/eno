//! `src/lib/vn-areas.ts`; unit `shared:lib#67`, note `shared-lib-67.md`.
//!
//! The wards a browser remembers (`rememberWard`, `peekWard`, `resolveWard`) stay in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

/// A province: its official code and its name in both languages.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AreaGeo {
    pub code: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
}

#[derive(Deserialize)]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Tables {
    provinces: Vec<AreaGeo>,
}

/// The 34 provinces of 2025, by code.
///
/// The file is compiled in and a test reads it, so the empty table is never served.
pub static VN_PROVINCES: LazyLock<Vec<AreaGeo>> = LazyLock::new(|| {
    serde_json::from_str::<Tables>(include_str!("../../../contract/teacher-places.json"))
        .map(|tables| tables.provinces)
        .unwrap_or_else(|error| {
            tracing::error!(%error, "teacher-places.json");
            Vec::new()
        })
});

/// The province with exactly this code.
#[must_use]
pub fn province_by_code(code: Option<&str>) -> Option<&'static AreaGeo> {
    VN_PROVINCES
        .iter()
        .find(|province| Some(province.code) == code)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_table_and_the_answers_of_typescript() {
        let recorded: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-67-provinces.json"
        ))
        .unwrap();
        let all = recorded["all"].as_array().unwrap();
        assert_eq!((VN_PROVINCES.len(), all.len()), (34, 34));
        for (ours, theirs) in VN_PROVINCES.iter().zip(all) {
            assert_eq!(theirs["code"], ours.code);
            assert_eq!(theirs["name"], ours.name);
            assert_eq!(theirs["nameEn"], ours.name_en);
        }
        for case in recorded["asked"].as_array().unwrap() {
            let found = province_by_code(case[0].as_str()).map(|province| province.code);
            assert_eq!(found, case[1].as_str(), "{case}");
        }
    }
}
