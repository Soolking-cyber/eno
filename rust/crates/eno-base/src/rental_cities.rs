//! `src/lib/rental-cities.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! Others also import `RENTAL_CITIES`.

use crate::slug::slugify;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentalCity {
    pub slug: String,
    pub province: String,
    /// vn-units code: the explorer's `?province=` value.
    pub code: String,
    pub label: Value,
    pub search: Value,
    pub short: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<Value>,
}

fn pair(en: &str, vi: &str) -> Value {
    json!({ "en": en, "vi": vi })
}

fn city(
    [slug, province, code]: [&str; 3],
    label: Value,
    search: Value,
    short: Value,
    heading: Option<Value>,
) -> RentalCity {
    RentalCity {
        slug: slug.to_owned(),
        province: province.to_owned(),
        code: code.to_owned(),
        label,
        search,
        short,
        heading,
    }
}

pub static RENTAL_CITIES: LazyLock<[RentalCity; 3]> = LazyLock::new(|| {
    let same = |slug: [&str; 3], en: &str, vi: &str| {
        city(slug, pair(en, vi), pair(en, vi), pair(en, vi), None)
    };
    [
        city(
            ["ho-chi-minh-city", "Ho Chi Minh", "79"],
            pair("Ho Chi Minh City", "TP. Hồ Chí Minh"),
            pair(
                "Ho Chi Minh City (HCMC, Saigon)",
                "TP. Hồ Chí Minh (Sài Gòn)",
            ),
            pair("HCMC", "TP.HCM"),
            Some(pair("Ho Chi Minh City (HCMC)", "TP. Hồ Chí Minh (Sài Gòn)")),
        ),
        same(["hanoi", "Ha Noi", "01"], "Hanoi", "Hà Nội"),
        same(["da-nang", "Da Nang", "48"], "Da Nang", "Đà Nẵng"),
    ]
});

/// `HCMC_RENTAL_CITY`.
pub static HCMC_RENTAL_CITY: LazyLock<&'static RentalCity> = LazyLock::new(|| {
    let [first, ..] = &*RENTAL_CITIES;
    first
});

/// Other spellings of a city's address that redirect to it.
const CITY_ALIASES: [(&str, &str); 13] = [
    ("saigon", "ho-chi-minh-city"),
    ("sai-gon", "ho-chi-minh-city"),
    ("ho-chi-minh", "ho-chi-minh-city"),
    ("hcmc", "ho-chi-minh-city"),
    ("tp-ho-chi-minh", "ho-chi-minh-city"),
    ("thanh-pho-ho-chi-minh", "ho-chi-minh-city"),
    ("tp-hcm", "ho-chi-minh-city"),
    ("ha-noi", "hanoi"),
    ("thanh-pho-ha-noi", "hanoi"),
    ("tp-ha-noi", "hanoi"),
    ("danang", "da-nang"),
    ("thanh-pho-da-nang", "da-nang"),
    ("tp-da-nang", "da-nang"),
];

/// The city page a rentals slug names, by its own slug or an alias.
#[must_use]
pub fn rental_city_for_slug(raw: &str) -> Option<&'static RentalCity> {
    let s = slugify(raw);
    let slug = CITY_ALIASES
        .iter()
        .find(|(alias, _)| *alias == s)
        .map_or(s.as_str(), |(_, city)| *city);
    RENTAL_CITIES.iter().find(|c| c.slug == slug)
}

/// Is this slug a rentals city page or one of its aliases?
#[must_use]
pub fn is_rental_city_slug(raw: &str) -> bool {
    rental_city_for_slug(raw).is_some()
}

/// The city page a stored `Listing.city` names, without the vn-units table.
#[must_use]
pub fn rental_city_of_name(c: Option<&str>) -> Option<&'static RentalCity> {
    let s = slugify(c.unwrap_or("")).replace('-', "");
    RENTAL_CITIES
        .iter()
        .find(|city| s.contains(&slugify(&city.province).replace('-', "")))
}

/// The city a stored value names by the area filter's matcher: `m(trimmed value, province)`.
#[must_use]
pub fn rental_city_of_stored(
    c: Option<&str>,
    m: &dyn Fn(&str, &str) -> bool,
) -> Option<&'static RentalCity> {
    let c = js_compat::text::trim(c?);
    if c.is_empty() {
        return None;
    }
    RENTAL_CITIES.iter().find(|city| m(c, &city.province))
}

/// The city more than half of a scope's rows are in, from `(city, count)` groups.
#[must_use]
pub fn dominant_rental_city(
    g: &[(Option<String>, i64)],
    m: &dyn Fn(&str, &str) -> bool,
) -> Option<&'static RentalCity> {
    let total: i64 = g.iter().map(|(_, count)| count).sum();
    RENTAL_CITIES.iter().find(|city| {
        let n: i64 = g
            .iter()
            .filter(|(stored, _)| {
                rental_city_of_stored(stored.as_deref(), m).is_some_and(|c| c.slug == city.slug)
            })
            .map(|(_, count)| count)
            .sum();
        n * 2 > total
    })
}

#[cfg(test)]
#[path = "rental_cities_tests.rs"]
mod tests;
