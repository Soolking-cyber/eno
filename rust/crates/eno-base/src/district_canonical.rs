//! `src/lib/district-canonical.ts`; unit `shared:lib#10`, note `shared-lib-10.md`.
//!
//! One address for each place: `/c/<category>/<district>` has one slug, whatever spelling led to it. A key of the picker's list wins,
//! because its page shows every spelling of the place. The other spellings are derived from that list.
//!
//! `?district=` of the feed does not go through here: saved searches keep their meaning.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use indexmap::IndexMap;
use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim, trim_start};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::district_query::{District, districts};
use crate::slug::slugify;

pub use crate::district_match::{longer_spellings, text_matches};

/// A link to a place, on a category's page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistrictChip {
    pub slug: String,
    /// `{ en, vi }`
    pub label: Value,
    /// Orders the chips and is held against the indexing floor. Never shown: the page counts more than this.
    pub count: f64,
}

/// A district's name in both page languages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Label {
    pub en: String,
    pub vi: String,
}

/// The city's rural districts. Only they are a "Huyện": Đồng Nai has a Huyện Tân Phú, which is not the city's Tân Phú. "Quận" goes before
/// every name, because the importers write "Quận Củ Chi" too.
const RURAL: [&str; 5] = ["binh-chanh", "can-gio", "cu-chi", "hoc-mon", "nha-be"];
const CITY_LEVEL: &str = "thu-duc";

fn places() -> impl Iterator<Item = &'static District> {
    districts().iter().filter(|d| !d.spellings.is_empty())
}

fn place(slug: &str) -> Option<&'static District> {
    places().find(|d| d.slug == slug)
}

fn aliases_of(d: &District) -> Vec<String> {
    let mut out: Vec<String> = [&d.name, &d.name_en].map(|name| slugify(name)).to_vec();
    for slug in d.spellings.iter().map(|m| slugify(m)) {
        // "quan-1" has its prefix already.
        if !slug.ends_with(|c: char| c.is_ascii_digit()) {
            out.push(format!("quan-{slug}"));
            if RURAL.contains(&d.slug.as_str()) {
                out.push(format!("huyen-{slug}"));
            }
            if d.slug == CITY_LEVEL {
                out.extend([format!("tp-{slug}"), format!("thanh-pho-{slug}")]);
            }
        }
        out.push(slug);
    }
    out
}

/// Every slug that means a place of the list. Of two places that share one, the narrower wins: "Quận 2" is `d2`, not all of Thủ Đức.
static ALIASES: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
    let mut owners: HashMap<String, &'static District> = HashMap::new();
    for d in places() {
        for alias in aliases_of(d) {
            let owner = owners.entry(alias).or_insert(d);
            if d.spellings.len() < owner.spellings.len() {
                *owner = d;
            }
        }
    }
    owners.extend(places().map(|d| (d.slug.clone(), d)));
    let slugs = owners.into_iter().map(|(alias, d)| (alias, &*d.slug));
    slugs.collect()
});

/// `canonicalDistrictSlug`: the slug under which a place's page lives. It does not say that the page has listings.
#[must_use]
pub fn canonical_district_slug(slug: &str) -> String {
    let slug = slugify(slug);
    match ALIASES.get(&slug) {
        Some(curated) => (*curated).to_owned(),
        None => slug,
    }
}

/// `prefixedTwinSlug`: "Quận Tây Hồ" is `tay-ho`, the slug of its name without the prefix.
///
/// ⛔ From the stored name, never from a slug: `quan-` is also "Quán Thánh". And never a place of the list, which would be another one, nor
/// a bare number.
#[must_use]
pub fn prefixed_twin(stored: &str) -> Option<String> {
    let name = nfc(stored);
    let name = trim(&name);
    let (prefix, rest) = name.split_at(name.find(is_space)?);
    if !matches!(to_lower_case(prefix).as_str(), "quận" | "huyện") {
        return None;
    }
    let rest = trim_start(rest);
    // `.` in the TypeScript's pattern stops at these.
    if rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let slug = slugify(rest);
    let number = slug.bytes().all(|b| b.is_ascii_digit());
    (!number && !ALIASES.contains_key(&slug)).then_some(slug)
}

/// `districtLinkSlug`: where the chip of a stored district leads.
#[must_use]
pub fn link_slug(stored: &str) -> String {
    let slug = canonical_district_slug(stored);
    if is_curated(&slug) {
        return slug;
    }
    prefixed_twin(stored).unwrap_or(slug)
}

/// `isCuratedDistrict`: a key of the picker's list, except `all`.
#[must_use]
pub fn is_curated(slug: &str) -> bool {
    place(slug).is_some()
}

/// "Bình Trưng" is "Binh Trung" on English pages. The rest of the text stays decomposed.
#[must_use]
pub fn unaccent(s: &str) -> String {
    let apart = nfd(s);
    let plain = apart.chars().filter_map(|c| match c {
        '\u{300}'..='\u{36f}' => None,
        'đ' => Some('d'),
        'Đ' => Some('D'),
        c => Some(c),
    });
    plain.collect()
}

/// `districtLabel`: the names of the list; for another place the stored name, in English without its accents.
#[must_use]
pub fn label(slug: &str, stored: Option<&str>) -> Label {
    if let Some(d) = place(slug) {
        return Label {
            en: d.name_en.clone(),
            vi: d.name.clone(),
        };
    }
    let vi = match trim(stored.unwrap_or_default()) {
        "" => slug.replace('-', " "),
        name => name.to_owned(),
    };
    Label {
        en: unaccent(&vi),
        vi,
    }
}

struct Merged<'a> {
    count: i64,
    /// The name most listings use, for the label.
    top: &'a str,
    top_count: i64,
}

/// `mergeDistrictGroups`: how many listings name each district, as one chip for each place, the busiest first.
#[must_use]
pub fn merge_groups(groups: &[(Option<String>, i64)]) -> Vec<DistrictChip> {
    let mut places: IndexMap<String, Merged> = IndexMap::new();
    for (name, count) in groups {
        let (name, count) = (trim(name.as_deref().unwrap_or_default()), *count);
        let slug = link_slug(name);
        // No name, or one of punctuation.
        if slug.is_empty() {
            continue;
        }
        let merged = places.entry(slug).or_insert(Merged {
            count: 0,
            top: name,
            top_count: count,
        });
        merged.count += count;
        if count > merged.top_count {
            (merged.top, merged.top_count) = (name, count);
        }
    }
    places.sort_by(|a, x, b, y| y.count.cmp(&x.count).then_with(|| a.cmp(b)));
    let chip = |(slug, merged): (String, Merged)| {
        let Label { en, vi } = label(&slug, Some(merged.top));
        DistrictChip {
            slug,
            label: json!({ "en": en, "vi": vi }),
            count: merged.count as f64,
        }
    };
    places.into_iter().map(chip).collect()
}

#[cfg(test)]
#[path = "district_canonical_tests.rs"]
mod tests;
