//! `src/lib/multi-facet.ts`: the one reading of a facet that takes several values (`attr_amenities=no-landlord,car-alley`), and the one
//! writer of a seller's picks into `Listing.facetTokens`.
//!
//! Picks narrow (AND); they are kept in the order of the taxonomy, once each; a part the taxonomy does not know is dropped, never an
//! error; nothing left is no filter. What comes out is always drawn from the taxonomy, so no typed letter reaches a token.
//!
//! `toggleMultiFacetValue`, `removeMultiFacetValue` and `editFormAttributes` are only read by pages and stay in TypeScript (decision 9).

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use indexmap::IndexMap;
use js_compat::text::trim;
use serde_json::Value;

use crate::{
    facet_tokens::{facet_values, replace_facet_tokens, same_facet_tokens},
    taxonomy::{FacetDef, FacetOption, TAXONOMY, askable_facets_for},
    video_filter::{VIDEO_FACET_KEY, VIDEO_FACET_ON, video_filter_on},
};

/// Between the values of one facet.
pub const MULTI_SEP: &str = ",";

/// Each facet of several values with its options. Where two categories have one key, the options of both.
static MULTI_OPTIONS: LazyLock<HashMap<&str, Vec<&str>>> = LazyLock::new(|| {
    let mut options: HashMap<&str, Vec<&str>> = HashMap::new();
    let facets = TAXONOMY.iter().flat_map(|category| &category.facets);
    for facet in facets.filter(|facet| facet.multi == Some(true)) {
        let known = options.entry(facet.key.as_str()).or_default();
        for option in &facet.options {
            if !known.contains(&option.value.as_str()) {
                known.push(&option.value);
            }
        }
    }
    options
});

/// Whether a facet takes several values anywhere in the taxonomy.
#[must_use]
pub fn is_multi_facet_key(key: &str) -> bool {
    MULTI_OPTIONS.contains_key(key)
}

/// The picks in a comma list, in the taxonomy's order. Empty for `all` and for a facet of one value.
#[must_use]
pub fn multi_facet_values(key: &str, raw: Option<&str>) -> Vec<String> {
    let (Some(options), Some(raw)) = (MULTI_OPTIONS.get(key), raw) else {
        return Vec::new();
    };
    let picked: HashSet<&str> = raw.split(MULTI_SEP).map(trim).collect();
    let kept = options.iter().filter(|option| picked.contains(**option));
    kept.map(|option| (*option).to_owned()).collect()
}

/// A filter's value as the explorer keeps it: a list in its one spelling, "has video" only when it is on, any other as given.
#[must_use]
pub fn canonical_facet_value(key: &str, raw: &str) -> Option<String> {
    if key == VIDEO_FACET_KEY {
        return video_filter_on(Some(raw)).then(|| VIDEO_FACET_ON.to_owned());
    }
    if !is_multi_facet_key(key) {
        return Some(raw.to_owned());
    }
    let values = multi_facet_values(key, Some(raw));
    (!values.is_empty()).then(|| values.join(MULTI_SEP))
}

/// The facets of several values that the post form can ask on a shelf, whatever the ad wants.
fn shelf_multi_facets(category_slug: &str, subcategory_slug: Option<&str>) -> Vec<FacetDef> {
    let mut facets = askable_facets_for(category_slug, subcategory_slug);
    facets.retain(|facet| facet.multi == Some(true));
    facets
}

/// `sellerMultiFacets`: those a seller answers. Only an ad that offers the place for rent: in a "looking to rent" they would be wishes.
#[must_use]
pub fn seller_multi_facets(
    category_slug: &str,
    subcategory_slug: Option<&str>,
    listing_type: Option<&str>,
) -> Vec<FacetDef> {
    if listing_type == Some("rent") {
        shelf_multi_facets(category_slug, subcategory_slug)
    } else {
        Vec::new()
    }
}

/// `multiFacetPicks`: the options among what a body names, a list or a text with commas. Anything else names none.
fn picks<'a>(options: &'a [FacetOption], raw: &Value) -> Vec<&'a str> {
    let named: Vec<&str> = match raw {
        Value::Array(parts) => parts.iter().filter_map(Value::as_str).collect(),
        Value::String(list) => list.split(MULTI_SEP).collect(),
        _ => Vec::new(),
    };
    among(options, &named)
}

fn among<'a>(options: &'a [FacetOption], named: &[&str]) -> Vec<&'a str> {
    let named: HashSet<&str> = named.iter().map(|part| trim(part)).collect();
    let values = options.iter().map(|option| option.value.as_str());
    values.filter(|value| named.contains(value)).collect()
}

/// Where a listing is, or will be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SellerFacetPlace<'a> {
    pub category_slug: &'a str,
    pub subcategory_slug: Option<&'a str>,
    pub listing_type: Option<&'a str>,
}

/// What a save does to `Listing.facetTokens`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenWrite {
    /// Nothing was named and nothing moved, or the same picks came again: the column stays out of the UPDATE.
    Keep,
    Null,
    Set(String),
}

/// What a create or an edit stores for a seller's picks. `stored` is the column now, `attributes` the body's bag as sent, `place` where the
/// row will be. `was` is where it is, `None` on a create; its category is not read, because an edit cannot change it.
///
/// Only a facet that the bag names is replaced, and only its own tokens; other tokens (an importer's sizes) stay. A facet that the row no
/// longer answers, or did not answer before, is emptied: what it held were no answers of this seller.
#[must_use]
pub fn seller_facet_tokens(
    stored: Option<&str>,
    attributes: Option<&Value>,
    place: SellerFacetPlace<'_>,
    was: Option<SellerFacetPlace<'_>>,
) -> TokenWrite {
    let category = place.category_slug;
    let was = was.unwrap_or(place);
    let bag = attributes.and_then(Value::as_object);
    let now = seller_multi_facets(category, place.subcategory_slug, place.listing_type);
    let answered = seller_multi_facets(category, was.subcategory_slug, was.listing_type);
    let shelves = [
        shelf_multi_facets(category, was.subcategory_slug),
        shelf_multi_facets(category, place.subcategory_slug),
    ];
    let sub = |place: SellerFacetPlace<'_>| {
        let sub = place.subcategory_slug.filter(|sub| !sub.is_empty());
        sub.map(str::to_owned)
    };
    let moved = sub(place) != sub(was);

    let mut next: IndexMap<&str, Vec<&str>> = IndexMap::new();
    for facet in &now {
        let key = facet.key.as_str();
        let picked = if let Some(named) = bag.and_then(|bag| bag.get(key)) {
            picks(&facet.options, named)
        } else if !answered.iter().any(|other| other.key == facet.key) {
            Vec::new()
        } else if moved {
            among(&facet.options, &facet_values(stored, key))
        } else {
            continue;
        };
        next.insert(key, picked);
    }
    for facet in shelves.iter().flatten() {
        if !now.iter().any(|other| other.key == facet.key) {
            next.insert(&facet.key, Vec::new());
        }
    }
    if next.is_empty() {
        return TokenWrite::Keep;
    }
    let keys: Vec<&str> = next.keys().copied().collect();
    let written = replace_facet_tokens(stored, &keys, &next.into_iter().collect());
    if same_facet_tokens(written.as_deref(), stored) {
        return TokenWrite::Keep;
    }
    written.map_or(TokenWrite::Null, TokenWrite::Set)
}

#[cfg(test)]
#[path = "multi_facet_tests.rs"]
mod tests;
