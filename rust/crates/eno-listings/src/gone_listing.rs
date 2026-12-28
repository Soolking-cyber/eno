//! `src/lib/gone-listing.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.

use std::sync::LazyLock;

use eno_base::edition::Edition;
use eno_db::DbTime;
use js_compat::text::{is_space, trim};
use regress::Regex;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::import_screen::{ScreenOutcome, ScreenRow};

/// `GONE_CLEANUP_ENDED`, 2026-10-03T00:00:00+07:00, in milliseconds.
const GONE_CLEANUP_ENDED_MS: i64 = 1_790_960_400_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneListingView {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub category_slug: String,
    pub subcategory_slug: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoneCategory {
    pub slug: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneSeller {
    pub id: String,
    pub owner_id: Option<String>,
    pub official_partner: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneCandidate {
    pub id: String,
    pub updated_at: DbTime,
    pub verified: bool,
    pub status: String,
    pub listing_type: String,
    pub compliance_status: String,
    pub affiliate_url: Option<String>,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: Option<String>,
    pub description_vi: Option<String>,
    pub subcategory_slug: Option<String>,
    pub category: GoneCategory,
    pub seller: GoneSeller,
}

/// What `goneListingView` reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneViewRow {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub subcategory_slug: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub category: GoneCategory,
}

/// What this module takes from other units, so that its tests run before they have bodies.
#[derive(Clone, Copy)]
struct Rules {
    fold: fn(&str) -> String,
    journaled: fn(&str) -> bool,
    screen: fn(&ScreenRow<'_>) -> ScreenOutcome,
    partner_shown: fn(Option<bool>, bool) -> bool,
    linked_shop: fn(&Value, bool) -> bool,
    site_name: fn() -> &'static str,
}

const REAL: Rules = Rules {
    fold: eno_base::fold::fold,
    journaled: eno_base::gone_listing_ids::is_journaled_gone,
    screen: crate::import_screen::screen_import_row,
    partner_shown: crate::linked_seller::partner_shown,
    linked_shop: crate::linked_seller::is_linked_shop,
    site_name: || Edition::Marketplace.site_name(),
};

#[must_use]
pub fn is_gone_listing(row: Option<&GoneCandidate>) -> bool {
    is_gone_with(&REAL, row)
}

fn is_gone_with(rules: &Rules, row: Option<&GoneCandidate>) -> bool {
    let Some(row) = row else { return false };
    if !row.verified
        || row.status != "hidden"
        || row.listing_type != "sell"
        || row.compliance_status != "clear"
    {
        return false;
    }
    // Only a row the owner's cleanup journaled, and not written since.
    if !(rules.journaled)(&row.id) || row.updated_at.millis() >= GONE_CLEANUP_ENDED_MS {
        return false;
    }
    let links_out = row.affiliate_url.as_deref().is_some_and(|u| !u.is_empty());
    let shown = serde_json::json!({
        "id": row.seller.id,
        "ownerId": row.seller.owner_id,
        "officialPartner": (rules.partner_shown)(Some(row.seller.official_partner), links_out),
    });
    // Ownerless only.
    if row.seller.owner_id.is_some() || !(rules.linked_shop)(&shown, links_out) {
        return false;
    }
    (rules.screen)(&ScreenRow {
        title: Some(&row.title),
        title_vi: row.title_vi.as_deref(),
        description: row.description.as_deref(),
        description_vi: row.description_vi.as_deref(),
        category: Some(&row.category.slug),
        subcategory: row.subcategory_slug.as_deref(),
        merchant: Some(&row.seller.name),
        extra_texts: &[],
    }) == ScreenOutcome::Import
}

/// Everything the gone page is told about the row.
#[must_use]
pub fn gone_listing_view(row: &GoneViewRow) -> GoneListingView {
    GoneListingView {
        id: row.id.clone(),
        title: row.title.clone(),
        title_vi: row.title_vi.clone(),
        category_slug: row.category.slug.clone(),
        subcategory_slug: row.subcategory_slug.clone(),
        brand_slug: row.brand_slug.clone(),
        model: row.model.clone(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GoneMeta {
    pub title: String,
    pub index: bool,
    pub follow: bool,
}

/// `titleVi || title`: an empty Vietnamese title is none.
fn in_lang<'a>(title: &'a str, title_vi: Option<&'a str>, lang: Option<&str>) -> &'a str {
    match title_vi {
        Some(vi) if lang == Some("vi") && !vi.is_empty() => vi,
        _ => title,
    }
}

#[must_use]
pub fn gone_metadata(title: &str, title_vi: Option<&str>, lang: Option<&str>) -> GoneMeta {
    meta_with(&REAL, title, title_vi, lang)
}

fn meta_with(rules: &Rules, title: &str, title_vi: Option<&str>, lang: Option<&str>) -> GoneMeta {
    let gone = if lang == Some("vi") {
        "Không còn trên eno"
    } else {
        "No longer on eno"
    };
    GoneMeta {
        title: format!(
            "{} — {gone} | {}",
            in_lang(title, title_vi, lang),
            (rules.site_name)()
        ),
        index: false,
        follow: true,
    }
}

/// The query the page's search link prefills.
#[must_use]
pub fn gone_search_query(
    title: &str,
    title_vi: Option<&str>,
    model: Option<&str>,
    brand: Option<&str>,
    lang: Option<&str>,
) -> String {
    query_with(&REAL, title, title_vi, model, brand, lang)
}

/// `.replace(/\s+/g, ' ').trim()`.
fn one_space(s: &str) -> String {
    let mut out = String::new();
    for w in trim(s).split(is_space).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

fn query_with(
    rules: &Rules,
    title: &str,
    title_vi: Option<&str>,
    model: Option<&str>,
    brand: Option<&str>,
    lang: Option<&str>,
) -> String {
    let model = model.map(one_space).filter(|s| !s.is_empty());
    let brand = brand.map(one_space).filter(|s| !s.is_empty());
    if let (Some(model), Some(brand)) = (&model, &brand) {
        let folded = (rules.fold)(brand);
        // A model that already names its brand is not prefixed twice.
        let named = format!("{} ", (rules.fold)(model)).starts_with(&format!("{folded} "))
            || words(model).iter().any(|w| (rules.fold)(w) == folded);
        return if named {
            model.clone()
        } else {
            format!("{brand} {model}")
        };
    }
    keywords_with(rules, in_lang(title, title_vi, lang), brand.as_deref())
}

const MAX_WORDS: usize = 4;

/// Shop wording that says nothing about which item.
static NOISE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(
        r"(?<![\p{L}\p{N}])(?:hàng chính hãng|chính hãng|genuine|authentic|brand new|new 100%|100% new|mới 100%|100% mới|nguyên seal|nguyên hộp|full ?box|vn/a|giá rẻ)(?![\p{L}\p{N}])|(?<![\p{L}\p{N}])100%",
        "iu",
    )
    .ok()
});
/// A memory spec.
static SPEC: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(
        r"(?<![\p{L}\p{N}])\d+(?:[.,]\d+)?\s?(?:gb|tb|mb)(?:\s?/\s?\d+(?:[.,]\d+)?\s?(?:gb|tb|mb))?(?![\p{L}\p{N}])|(?<![\p{L}\p{N}])(?:ram|rom)(?![\p{L}\p{N}])",
        "iu",
    )
    .ok()
});
/// Where a title stops naming the item.
static SEPARATOR: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"\s+[-–—|]\s+|[,;](?:\s+|$)", "u").ok());
static PUNCT_EDGES: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[\p{P}\p{S}]+|[\p{P}\p{S}]+$", "u").ok());
static BRACKETS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|【[^】]*】|\{[^}]*\}").ok());
static AMP: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags("&amp;", "i").ok());

/// The pieces of `s` between the matches.
fn split<'a>(re: &LazyLock<Option<Regex>>, s: &'a str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut last = 0;
    if let Some(re) = re.as_ref() {
        for m in re.find_iter(s) {
            out.push(s.get(last..m.start()).unwrap_or(""));
            last = m.end();
        }
    }
    out.push(s.get(last..).unwrap_or(""));
    out
}

fn replace(re: &LazyLock<Option<Regex>>, s: &str, with: &str) -> String {
    split(re, s).join(with)
}

fn words(s: &str) -> Vec<String> {
    s.split(is_space)
        .filter(|w| !w.is_empty())
        .map(|w| replace(&PUNCT_EDGES, w, ""))
        .filter(|w| !w.is_empty())
        .collect()
}

#[must_use]
pub fn title_keywords(title: &str, brand: Option<&str>) -> String {
    keywords_with(&REAL, title, brand)
}

fn keywords_with(rules: &Rules, title: &str, brand: Option<&str>) -> String {
    let unbracketed = replace(&BRACKETS, &replace(&AMP, title, "&"), " ");
    let segments: Vec<Vec<String>> = split(&SEPARATOR, &unbracketed)
        .into_iter()
        .map(|s| words(&replace(&SPEC, &replace(&NOISE, s, " "), " ")))
        .filter(|w| !w.is_empty())
        .collect();
    let mut picked: &[String] = segments
        .iter()
        .find(|w| w.len() > 1)
        .or_else(|| segments.first())
        .map_or(&[], Vec::as_slice);
    // A leading word that only says what kind of thing it is.
    if let [first, rest @ ..] = picked
        && !rest.is_empty()
        && matches!((rules.fold)(first).as_str(), "book" | "sach")
    {
        picked = rest;
    }
    let brand_word = brand
        .filter(|b| !b.is_empty())
        .and_then(|b| words(b).into_iter().next());
    if let Some(brand_word) = brand_word {
        let folded = (rules.fold)(&brand_word);
        if let Some(at @ 1..=2) = picked.iter().position(|w| (rules.fold)(w) == folded) {
            picked = picked.get(at..).unwrap_or(picked);
        }
    }
    if picked.is_empty() {
        let raw = words(title);
        return raw
            .into_iter()
            .take(MAX_WORDS)
            .collect::<Vec<_>>()
            .join(" ");
    }
    picked
        .iter()
        .take(MAX_WORDS)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests;
