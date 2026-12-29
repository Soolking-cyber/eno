//! `src/lib/attr-match.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! What a filter `attr_<key>=<value>` matches: the one definition for the feed, the saved-search alert and the counts on the chips.
//!
//! ⛔ The feed asks the database for each text of [`attr_needles`] (`LIKE '%needle%'`), the counter looks for the same texts in the rows
//! it holds, and the two must agree. ⚠️ They do not for `%`, `_` and `\` in a value: Prisma sends those as wildcards.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use eno_db::DbTime;
use js_compat::{number, text::is_space};

use crate::{
    electronics_specs::compat_display_prefixes,
    facet_tokens::facet_token_for,
    multi_facet::{is_multi_facet_key, multi_facet_values},
    posted_filter::{POSTED_FACET_KEY, posted_cutoff},
    taxonomy::{RANGE_COLUMNS, RangeColumn, TAXONOMY},
    teachers_cover::cover_area_filter_keys,
    teachers_places::work_in_filter_keys,
    video_filter::{VIDEO_FACET_KEY, video_filter_on},
};

/// The facet whose answer is also in the price: `VND/month` is a monthly rent, whether or not the seller said so.
pub const RENTAL_PERIOD_FACET_KEY: &str = "rentalPeriod";

/// The largest count that "6 or more" spells out. `attributes` is JSON text, so each count is a search of its own.
const OR_MORE_CEILING: u32 = 30;

/// Where the open-ended option of a facet starts. Of two categories the lower one, so that the filter is never narrower than a chip.
static OR_MORE: LazyLock<HashMap<&str, u32>> = LazyLock::new(|| {
    let mut floors: HashMap<&str, u32> = HashMap::new();
    for facet in TAXONOMY.iter().flat_map(|category| &category.facets) {
        let open = facet.options.iter().filter(|o| o.or_more == Some(true));
        for floor in open.filter_map(|option| option.value.parse().ok()) {
            let known = floors.entry(facet.key.as_str()).or_insert(floor);
            *known = floor.min(*known);
        }
    }
    floors
});

/// `/^[a-z0-9][a-z0-9-]*$/i`: a value that can stand in a token of `facetTokens`.
fn tokenable(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The least count that `6`, `3+` or `3plus` means on an open-ended facet. A `+` in an address arrives as a space.
fn or_more_floor(key: &str, value: &str) -> Option<u32> {
    let top = *OR_MORE.get(key)?;
    let rest = value.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &value[..value.len() - rest.len()];
    let mut chars = rest.chars();
    let space = chars.next().is_some_and(is_space) && chars.next().is_none();
    if digits.len() <= 2 && (rest == "+" || rest.eq_ignore_ascii_case("plus") || space) {
        return digits.parse().ok();
    }
    (value == top.to_string()).then_some(top)
}

/// The price units that say a rental period. By the week also what is rented by the day; "long-term" is never in a price.
fn rental_units(period: &str) -> Option<&'static [&'static str]> {
    Some(match period {
        "hourly" => &["VND/hour"],
        "daily" => &["VND/day"],
        "weekly" => &["VND/week", "VND/day"],
        "monthly" => &["VND/month"],
        _ => return None,
    })
}

/// Any one of these makes a row match. None at all: no row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrNeedles {
    /// Parts of `Listing.attributes`.
    pub attributes: Vec<String>,
    /// Parts of `Listing.facetTokens`.
    pub tokens: Vec<String>,
    /// Whole values of `Listing.priceUnit`, of a listing for rent only: a job's pay is per month too.
    pub units: Option<&'static [&'static str]>,
}

/// `key` must have been through [`attr_filters_from`].
#[must_use]
pub fn attr_needles(key: &str, value: &str) -> AttrNeedles {
    let stored = |value: &str| format!("\"{key}\":\"{value}\"");
    let token = |value: &str| facet_token_for(key, value);
    let tokens = |values: Vec<String>| {
        let values = values.iter().filter(|value| tokenable(value));
        values.map(|value| token(value)).collect()
    };
    if let Some(floor) = or_more_floor(key, value) {
        let counts = floor..=OR_MORE_CEILING;
        let mut attributes: Vec<String> = counts.map(|n| stored(&n.to_string())).collect();
        if value.bytes().any(|b| !b.is_ascii_digit()) {
            attributes.push(stored(value));
        }
        return AttrNeedles {
            attributes,
            tokens: Vec::new(),
            units: None,
        };
    }
    if key == RENTAL_PERIOD_FACET_KEY
        && let Some(units) = rental_units(value)
    {
        // ⛔ What is rented by the day can be rented for a week. Not for vehicles only: the counts group rows without a subcategory.
        let periods: &[&str] = match value {
            "weekly" => &["weekly", "daily"],
            _ => &[value],
        };
        return AttrNeedles {
            attributes: periods.iter().map(|period| stored(period)).collect(),
            tokens: periods.iter().map(|period| token(period)).collect(),
            units: Some(units),
        };
    }
    // Both as a school means them: a district finds its city and "anywhere", a city its districts. Only in tokens, which no seller types.
    let places = match key {
        "coverArea" => Some(cover_area_filter_keys(value)),
        "workIn" => Some(work_in_filter_keys(value)),
        _ => None,
    };
    if let Some(places) = places {
        return AttrNeedles {
            attributes: Vec::new(),
            tokens: tokens(places),
            units: None,
        };
    }
    let mut attributes = vec![stored(value)];
    if key == "compatibleWith" {
        // The beginning of a stored device name, so without the closing quote.
        let names = compat_display_prefixes(value).unwrap_or_default();
        attributes.extend(names.iter().map(|name| format!("\"{key}\":\"{name}")));
    }
    AttrNeedles {
        attributes,
        tokens: tokens(vec![value.to_owned()]),
        units: None,
    }
}

/// The feed's condition for one filter.
#[derive(Clone, Debug, PartialEq)]
pub enum AttrClause {
    /// Every row passes: a value that says nothing.
    NoFilter,
    /// `postedAt` at this time or later.
    PostedSince(DbTime),
    /// `video` is not NULL.
    HasVideo,
    /// Every one of them.
    All(Vec<AttrNeedles>),
}

/// `now_ms` is the request's one time, so that the grid and its counts cut at the same instant.
#[must_use]
pub fn attr_where(key: &str, value: &str, now_ms: i64) -> AttrClause {
    match key {
        POSTED_FACET_KEY => posted_cutoff(value, now_ms)
            .and_then(DbTime::from_millis)
            .map_or(AttrClause::NoFilter, AttrClause::PostedSince),
        VIDEO_FACET_KEY if video_filter_on(Some(value)) => AttrClause::HasVideo,
        VIDEO_FACET_KEY => AttrClause::NoFilter,
        _ => {
            let picks = picked_needles(key, value);
            if picks.is_empty() {
                AttrClause::NoFilter
            } else {
                AttrClause::All(picks)
            }
        }
    }
}

/// One for each pick of a facet that takes several values, otherwise one.
fn picked_needles(key: &str, value: &str) -> Vec<AttrNeedles> {
    if !is_multi_facet_key(key) {
        return vec![attr_needles(key, value)];
    }
    let picks = multi_facet_values(key, Some(value));
    picks.iter().map(|pick| attr_needles(key, pick)).collect()
}

/// The columns of a row, or of a group of rows, that the matcher reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct AttrRow<'a> {
    pub attributes: Option<&'a str>,
    pub facet_tokens: Option<&'a str>,
    /// This and the unit answer a rental period only.
    pub listing_type: Option<&'a str>,
    pub price_unit: Option<&'a str>,
}

/// The same test in memory: a row must have one text of each of these.
///
/// ⚠️ `posted` and `hasVideo` are columns that a group of rows does not show, so every row passes and the counter weighs them itself.
#[derive(Clone, Debug)]
pub struct AttrMatcher(Vec<AttrNeedles>);

impl AttrMatcher {
    #[must_use]
    pub fn new(key: &str, value: &str) -> Self {
        Self(match key {
            POSTED_FACET_KEY | VIDEO_FACET_KEY => Vec::new(),
            _ => picked_needles(key, value),
        })
    }

    #[must_use]
    pub fn matches(&self, row: &AttrRow<'_>) -> bool {
        let has = |text: Option<&str>, needles: &[String]| {
            let text = text.unwrap_or_default();
            needles.iter().any(|needle| text.contains(needle))
        };
        self.0.iter().all(|needles| {
            has(row.attributes, &needles.attributes)
                || has(row.facet_tokens, &needles.tokens)
                || (row.listing_type == Some("rent")
                    && needles
                        .units
                        .is_some_and(|units| units.contains(&row.price_unit.unwrap_or_default())))
        })
    }
}

/// `searchParams.get(name)`
fn first<'a>(params: &'a [(String, String)], name: &str) -> &'a str {
    let found = params.iter().find(|(key, _)| key == name);
    found.map_or("", |(_, value)| value)
}

/// More than the longest panel has, so nobody meets it who picks by hand. What an address asks beyond is not applied; TypeScript applies it.
pub const ATTR_FILTERS_MAX: usize = 32;

/// The `attr_*` filters of a request as (key, value), each once: the same condition twice says nothing more. The key keeps letters, digits
/// and `_`; `all` is no filter. Of a name that comes twice the first value counts.
#[must_use]
pub fn attr_filters_from(params: &[(String, String)]) -> Vec<(String, String)> {
    let mut names = HashSet::new();
    let mut found: Vec<(String, String)> = Vec::new();
    for (name, value) in params {
        let Some(key) = name.strip_prefix("attr_") else {
            continue;
        };
        if found.len() >= ATTR_FILTERS_MAX {
            break;
        }
        if !names.insert(key) || matches!(value.as_str(), "" | "all") {
            continue;
        }
        let mut key = key.to_owned();
        key.retain(|c| c.is_ascii_alphanumeric() || c == '_');
        if !key.is_empty() && !found.iter().any(|(k, v)| *k == key && v == value) {
            found.push((key, value.clone()));
        }
    }
    found
}

/// A number column between two values, both included. One of them is always there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeClause {
    pub column: RangeColumn,
    pub gte: Option<f64>,
    pub lte: Option<f64>,
}

/// The `range_<column>=min-max` filters of a request, either side open. Only listed columns, so nobody can ask for another one. The
/// numbers are as typed: a fraction for a whole-number column too. Each column once.
#[must_use]
pub fn range_where_from(params: &[(String, String)]) -> Vec<RangeClause> {
    let clause = |(name, _): &(String, String)| {
        let column = name.strip_prefix("range_")?;
        let column = *RANGE_COLUMNS.iter().find(|c| c.as_str() == column)?;
        let mut sides = first(params, name).split('-').map(|side| {
            let number = number::from_text(side);
            (!side.is_empty() && number.is_finite()).then_some(number)
        });
        let (gte, lte) = (sides.next().flatten(), sides.next().flatten());
        (gte.is_some() || lte.is_some()).then_some(RangeClause { column, gte, lte })
    };
    let mut names = HashSet::new();
    let mut found = Vec::new();
    for one in params {
        if names.insert(&one.0) {
            found.extend(clause(one));
        }
    }
    found
}

/// The view that the counts of the Filter panel are about. The panel builds the same text to see whether they are still its own.
#[must_use]
pub fn view_scope(category: &str, subcategory: Option<&str>) -> String {
    let subcategory = subcategory.filter(|s| !s.is_empty()).unwrap_or("all");
    format!("{category}/{subcategory}")
}

#[cfg(test)]
#[path = "attr_match_tests.rs"]
pub(crate) mod tests;
