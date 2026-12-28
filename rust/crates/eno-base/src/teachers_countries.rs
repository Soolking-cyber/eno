//! `src/lib/teachers/countries.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! TypeScript asks `Intl.DisplayNames`. The names here were recorded with the live image's Bun on Linux, in
//! `rust/contract/teacher-names.json`: another ICU has other names (a Mac says "China mainland").

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Region {
    code: &'static str,
    en: &'static str,
    vi: &'static str,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Tables {
    country_codes: Vec<&'static str>,
    regions: Vec<Region>,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str(include_str!("../../../contract/teacher-names.json"))
}

/// The file is compiled in and a test reads it, so the empty tables are never served.
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "teacher-names.json");
        Tables::default()
    })
});

static REGIONS: LazyLock<HashMap<&'static str, &'static Region>> =
    LazyLock::new(|| TABLES.regions.iter().map(|r| (r.code, r)).collect());

/// The nationalities the form offers.
pub static ALL_COUNTRY_CODES: LazyLock<&'static [&'static str]> =
    LazyLock::new(|| &TABLES.country_codes);

/// `new Intl.DisplayNames([lang], { type: 'region' }).of(code)`. What has not the shape of a region comes back as it is, and
/// a region nobody knows as its code in capitals.
pub fn country_name(code: &str, vi: bool) -> Cow<'_, str> {
    let letters = code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic());
    let digits = code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit());
    if !letters && !digits {
        return Cow::Borrowed(code);
    }
    let code = code.to_ascii_uppercase();
    match REGIONS.get(code.as_str()) {
        Some(region) if vi => Cow::Borrowed(region.vi),
        Some(region) => Cow::Borrowed(region.en),
        None => Cow::Owned(code),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_read() {
        let tables = read_tables().unwrap();
        assert_eq!(
            (tables.country_codes.len(), tables.regions.len()),
            (243, 311)
        );
        assert!(ALL_COUNTRY_CODES.iter().all(|c| REGIONS.contains_key(c)));
    }

    /// Recorded in Bun 1.5.0 on Linux (`oracle/in/intl.js`), the odd ones too.
    #[test]
    fn as_intl_names_them() {
        let same = |code: &'static str| (code, code, code);
        for (code, en, vi) in [
            ("GB", "United Kingdom", "Vương quốc Anh"),
            ("CN", "China", "Trung Quốc"),
            (
                "HK",
                "Hong Kong SAR China",
                "Đặc khu Hành chính Hồng Kông, Trung Quốc",
            ),
            (
                "IO",
                "British Indian Ocean Territory",
                "Lãnh thổ Ấn Độ Dương thuộc Anh",
            ),
            ("vN", "Vietnam", "Việt Nam"),
            ("uk", "United Kingdom", "Vương quốc Anh"),
            ("su", "Russia", "Nga"),
            ("zz", "Unknown Region", "Vùng không xác định"),
            ("419", "Latin America", "Châu Mỹ La-tinh"),
            ("Xq", "XQ", "XQ"),
            ("en", "EN", "EN"),
            same("999"),
            same(""),
            same("V"),
            same("V1"),
            same("usa"),
            same("0001"),
            same(" VN"),
            same("VN\n"),
            same("ÅX"),
            same("ſu"),
            same("en-GB"),
        ] {
            assert_eq!(country_name(code, false), en, "{code:?}");
            assert_eq!(country_name(code, true), vi, "{code:?}");
        }
    }
}
