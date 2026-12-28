//! `src/lib/fb-import/area.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim};
use serde::{Deserialize, Serialize};

/// The area and province a listing stores.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub district: Option<String>,
    pub city: Option<String>,
}

const HCMC: &str = "Hồ Chí Minh";

/// `\p{M}`. `None` cannot happen: a test folds with it.
static MARKS: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regress::Regex::with_flags(r"\p{M}+", "u").ok());

/// `s.replace(/\s+/g, ' ')` and `trim()`.
fn squeeze(s: &str) -> String {
    s.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn plain(s: &str) -> String {
    let decomposed = nfd(s);
    let mut bare = String::with_capacity(decomposed.len());
    let mut from = 0;
    for found in MARKS.iter().flat_map(|marks| marks.find_iter(&decomposed)) {
        bare.push_str(decomposed.get(from..found.start()).unwrap_or_default());
        from = found.end();
    }
    bare.push_str(decomposed.get(from..).unwrap_or_default());
    squeeze(&to_lower_case(&bare.replace(['đ', 'Đ'], "d")))
}

/// The provinces of `vn-units.json`, under their spellings: `teacher-places.json` holds the same two columns.
static PROVINCES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Unit {
        name: String,
        name_en: String,
    }
    #[derive(Deserialize)]
    struct File {
        provinces: Vec<Unit>,
    }
    let mut map = HashMap::new();
    // Compiled in and read by a test, so the empty list is never served.
    let units = serde_json::from_str::<File>(include_str!("../../../contract/teacher-places.json"))
        .map(|file| file.provinces)
        .unwrap_or_else(|error| {
            tracing::error!(%error, "teacher-places.json");
            Vec::new()
        });
    for unit in units {
        for key in [plain(&unit.name), plain(&unit.name_en)] {
            map.insert(key.replace(' ', ""), unit.name.clone());
            map.insert(key, unit.name.clone());
        }
    }
    for key in ["saigon", "sai gon", "hcm", "hcmc", "tphcm", "tp hcm"] {
        map.insert(key.to_owned(), HCMC.to_owned());
    }
    map
});

/// `s.replace(/^(thanh pho|tinh|tp\.?)\s+/, '')` on a [`plain`] text, whose white space is single spaces.
fn without_kind(k: &str) -> &str {
    ["thanh pho ", "tinh ", "tp. ", "tp "]
        .iter()
        .find_map(|p| k.strip_prefix(p))
        .unwrap_or(k)
}

fn province(part: &str) -> Option<&'static str> {
    let k = plain(part);
    let k = without_kind(&k);
    let k = trim(
        k.strip_suffix(" city")
            .or_else(|| k.strip_suffix(" province"))
            .unwrap_or(k),
    );
    PROVINCES
        .get(k)
        .or_else(|| PROVINCES.get(&k.replace(' ', "")))
        .map(String::as_str)
}

/// The number of `/^(?:district|dist\.?|quan|q\.?)\s*(\d{1,2})$/`.
fn district_number(plain: &str) -> Option<u8> {
    ["district", "dist.", "dist", "quan", "q.", "q"]
        .iter()
        .filter_map(|p| plain.strip_prefix(p))
        .map(|rest| rest.trim_start_matches(is_space))
        .find(|n| (1..=2).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse().ok())
}

/// The rest after `prefix`, letters compared as a `/iu` expression does.
fn after<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let mut rest = s.chars();
    for want in prefix.chars() {
        let got = rest.next()?;
        if !got.to_lowercase().eq(want.to_lowercase()) {
            return None;
        }
    }
    Some(rest.as_str())
}

/// `/^(?:thành phố|tp\.?)\s*(.+)$/iu`; `.` takes no line break, and `part` has none.
fn city_name(part: &str) -> Option<&str> {
    ["thành phố", "tp.", "tp"].iter().find_map(|p| {
        let rest = after(part, p)?;
        let name = rest.trim_start_matches(is_space);
        // `\s*` gives one space back when nothing else is left for `.+`.
        match (name.is_empty(), rest.chars().next_back()) {
            (false, _) => Some(name),
            (true, Some(last)) => rest.get(rest.len() - last.len_utf8()..),
            (true, None) => None,
        }
    })
}

/// The form the catalogue stores: "District 12" and "Q.12" are "Quận 12".
fn district_name(part: &str) -> String {
    if let Some(n) = district_number(&plain(part)) {
        return format!("Quận {n}");
    }
    let full = city_name(part).map_or_else(|| part.to_owned(), |name| format!("TP. {name}"));
    // `.replace(/\s+district$/i, '')`
    let cut = full.len().checked_sub("district".len()).and_then(|at| {
        let (head, tail) = (full.get(..at)?, full.get(at..)?);
        (tail.eq_ignore_ascii_case("district") && head.ends_with(is_space)).then_some(head)
    });
    trim(cut.unwrap_or(&full)).to_owned()
}

fn parts(text: Option<&str>) -> Vec<String> {
    nfc(text.unwrap_or_default())
        .split(',')
        .map(squeeze)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `/^(vn|vietnam|viet nam|việt nam)$/i`
fn is_country(part: &str) -> bool {
    let lower = to_lower_case(part);
    // Without `u`, `i` pairs no other letter with these than its own two cases (the dotted capital I lowers to two).
    matches!(lower.as_str(), "vn" | "vietnam" | "viet nam" | "việt nam")
}

/// Facebook's location line as the area and province a listing stores.
#[must_use]
pub fn area_from_facebook(value: Option<&str>) -> Area {
    let mut parts = parts(value);
    while parts.last().is_some_and(|p| is_country(p)) {
        parts.pop();
    }
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return Area::default();
    };
    let owned = |p: &str| Some(p.to_owned());
    if parts.len() == 1 {
        return match province(last) {
            Some(city) => Area {
                district: None,
                city: owned(city),
            },
            None => Area {
                district: Some(district_name(last)),
                city: owned(last),
            },
        };
    }
    if let Some(named) = province(first) {
        let city = province(last).unwrap_or(named);
        return Area {
            district: None,
            city: owned(city),
        };
    }
    Area {
        district: Some(district_name(first)),
        city: owned(province(last).unwrap_or(last)),
    }
}

/// What a seller or the model typed as the area.
#[must_use]
pub fn area_from_typed(value: Option<&str>, known_city: Option<&str>) -> Area {
    let parts = parts(value);
    let known = || known_city.map(str::to_owned);
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return Area {
            district: None,
            city: known(),
        };
    };
    if parts.len() == 1
        && let Some(city) = province(first)
    {
        return Area {
            district: None,
            city: Some(city.to_owned()),
        };
    }
    let district = district_name(first);
    if parts.len() > 1
        && let Some(city) = province(last)
    {
        return Area {
            district: Some(district),
            city: Some(city.to_owned()),
        };
    }
    // `/^Quận \d+$/`
    let numbered = district
        .strip_prefix("Quận ")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let city = if numbered {
        Some(HCMC.to_owned())
    } else {
        known()
    };
    Area {
        district: Some(district),
        city,
    }
}
