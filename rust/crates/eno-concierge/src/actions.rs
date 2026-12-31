//! `src/lib/concierge/actions.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! The model's action as the one address the page may follow. ⛔ The explorer fails quietly: a filter it does not know empties or widens the
//! feed without a word. So every part is checked against the shelf it lands on, what does not hold is dropped, and address and caption say
//! only what the explorer's own reader gives back.
//!
//! ⛔ On the teachers' shelf a place is where they can teach (`workIn`), and there is no price: it is always 0.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::LazyLock;

use eno_base::{
    district_canonical::{canonical_district_slug, is_curated},
    explorer_url::{ExplorerUrlState, apply_filter_params, read_explorer_url},
    i18n_langs::Language,
    lang_pinned::{VI_PILOT, localized_href},
    lang_variant::variant_of_language,
    multi_facet::{MULTI_SEP, canonical_facet_value, multi_facet_values},
    slug::slugify,
    taxonomy::{
        CATEGORY_BY_SLUG, CONDITION_FACET, FacetDef, FacetOption, LISTING_TYPES, RangeColumn,
        RangeMeta, facets_for, subcategories_for, types_for,
    },
    vn_areas::VN_PROVINCES,
    vnd::{MoneyLocale, format_integer, format_money_full},
};
use indexmap::IndexMap;
use js_compat::{
    number,
    text::{is_space, nfc, to_lower_case, trim, utf16_len},
    url::Query,
};
use regress::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    categories::{is_concierge_category, is_hidden_subcategory},
    guards::edition_banned,
    types::{ConciergeAction, PageState},
};

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConciergePage {
    pub path: &'static str,
    pub label: &'static str,
    /// The window cannot live there: the page is opened and the session ends.
    pub closes: bool,
}

const fn page(path: &'static str, label: &'static str, closes: bool) -> ConciergePage {
    ConciergePage {
        path,
        label,
        closes,
    }
}

/// `CONCIERGE_PAGES`: what a `page` action may open.
pub const CONCIERGE_PAGES: [(&str, ConciergePage); 15] = [
    ("post", page("/post", "Post a listing", true)),
    (
        "teacher-join",
        page("/teachers/join", "Create your teacher profile", true),
    ),
    ("messages", page("/messages", "Messages", true)),
    ("help", page("/help", "Help center", false)),
    ("safety", page("/safety", "Safe trading", false)),
    ("trust", page("/trust", "How trust works", false)),
    (
        "rent-index",
        page("/hcmc-rent-index", "HCMC Rent Index", false),
    ),
    (
        "teach-guides",
        page("/teach-in-vietnam", "Teach in Vietnam guides", false),
    ),
    (
        "schools",
        page("/schools", "Saigon schools ranked by teachers", false),
    ),
    ("saved", page("/saved", "Saved", false)),
    ("home", page("/", "Home", false)),
    ("account", page("/dashboard/account", "Account", false)),
    (
        "my-listings",
        page("/dashboard/listings", "My listings", false),
    ),
    ("my-ads", page("/dashboard/ads", "My ads", false)),
    ("settings", page("/dashboard/settings", "Settings", false)),
];

/// A checked action: where the page goes, and what the caption says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedAction {
    Browse {
        href: String,
        label: String,
        category: String,
        /// Something asked for could not be applied; the page shows the rest.
        partial: bool,
        /// A find's hourly budget in đồng. No filter takes it, so it is never in `href`.
        rate_max: Option<u32>,
    },
    Listing {
        href: String,
        label: String,
    },
    Page {
        href: String,
        label: String,
        closes: bool,
    },
}

const TEACHERS: &str = "teachers";
/// Where a teacher can teach.
const WORK_IN: &str = "workIn";
/// A teacher's hourly budget, which only a find can apply.
const RATE_KEY: &str = "rateMax";
const MAX_FILTERS: usize = 8;
/// ⛔ Parameters of their own in the explorer's address, in its order. `condition` is one of them although the taxonomy has it as a facet.
const TOP_KEYS: [&str; 7] = [
    "district",
    "province",
    "type",
    "condition",
    "sort",
    "priceMin",
    "priceMax",
];
/// The explorer's orders and their names; a job's price is its salary.
const SORTS: [(&str, &str); 4] = [
    ("recent", "Newest"),
    ("price-low", "Price: low to high"),
    ("price-high", "Price: high to low"),
    ("popular", "Most contacted"),
];
/// The province that the curated districts are in.
const DISTRICTS_PROVINCE_CODE: &str = "79";
const PAGE_SEARCH_MAX: usize = 200;
const MODEL_SEARCH_MAX: usize = 60;

type Filters = IndexMap<String, String>;

/// A category, one of its subcategories (`""`: all of it), and the facets the explorer offers there.
struct View<'a> {
    category: &'a str,
    subcategory: String,
    facets: Vec<FacetDef>,
}

/// An address of the explorer in the catalog's words.
struct Target {
    category: String,
    subcategory: String,
    q: String,
    filters: Filters,
}

fn some(s: &str) -> Option<&str> {
    Some(s).filter(|s| !s.is_empty())
}

fn is_any(v: &str) -> bool {
    let v = trim(v);
    v.eq_ignore_ascii_case("any") || v.eq_ignore_ascii_case("all")
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Digits, or digits in threes: the first separator's kind goes to `same`.
fn grouped(s: &str, separator: impl Fn(char) -> bool) -> Option<Vec<&str>> {
    let mut parts = s.split(&separator);
    let first = parts.next().filter(|p| digits(p) && p.len() <= 3)?;
    let rest: Vec<&str> = parts.collect();
    let threes = !rest.is_empty() && rest.iter().all(|p| digits(p) && p.len() == 3);
    threes.then(|| [vec![first], rest].concat())
}

/// Whole đồng an hour, 10 thousand to 5 million: `400000`, `400.000`, `400 000`, `400k`.
fn rate_max_of(raw: &str) -> Option<u32> {
    let raw = trim(raw);
    let (amount, times) = match raw.strip_suffix(['k', 'K']) {
        Some(amount) => (trim(amount), 1000),
        None => (raw, 1),
    };
    let whole = if digits(amount) {
        amount.to_owned()
    } else {
        grouped(amount, |c| matches!(c, '.' | ',') || is_space(c))?.concat()
    };
    let amount: u32 = whole.trim_start_matches('0').parse().ok()?;
    let amount = amount.checked_mul(times)?;
    (10_000..=5_000_000).contains(&amount).then_some(amount)
}

/// `15,000,000` or `15.000.000`, up to twelve digits, without the zeros in front. `15.5` is no money.
fn vnd_amount(raw: &str) -> Option<String> {
    let whole = if digits(raw) {
        Some(raw.to_owned()).filter(|s| s.len() <= 12)
    } else {
        let separator = raw.chars().find(|c| matches!(c, '.' | ','))?;
        let parts = grouped(raw, |c| c == separator)?;
        (parts.len() <= 4).then(|| parts.concat())
    };
    whole?.parse::<u64>().ok().map(|n| n.to_string())
}

/// A subcategory the concierge may open. None: another shelf's, or a hidden one.
fn subcategory_of(raw: &str, category: &str) -> Option<String> {
    if is_any(raw) {
        return Some(String::new());
    }
    let (slug, given) = (slugify(raw), to_lower_case(trim(raw)));
    let mut all = subcategories_for(category).iter();
    all.find(|s| s.slug == given || slugify(&s.name) == slug)
        .filter(|s| !is_hidden_subcategory(&s.slug))
        .map(|s| s.slug.clone())
}

/// The option that `raw` names: by its value, by a label in either language, or by any spelling of a place.
fn option_of<'a>(f: &'a FacetDef, raw: &str) -> Option<&'a str> {
    let exact = to_lower_case(trim(raw));
    let (mut loose, mut in_gap) = (String::new(), false);
    for c in exact.chars() {
        let gap = c == '_' || is_space(c);
        if !gap {
            loose.push(c);
        } else if !in_gap {
            loose.push('-');
        }
        in_gap = gap;
    }
    let slug = slugify(raw);
    let find = |is: &dyn Fn(&FacetOption) -> bool| f.options.iter().find(|o| is(o));
    find(&|o| {
        let value = to_lower_case(&o.value);
        value == exact || value == loose
    })
    .or_else(|| {
        some(&slug)
            .and_then(|slug| find(&|o| slugify(&o.label) == slug || slugify(&o.label_vi) == slug))
    })
    .or_else(|| {
        (f.place_names == Some(true))
            .then(|| canonical_district_slug(raw))
            .and_then(|place| find(&|o| o.value == place))
    })
    .map(|o| o.value.as_str())
}

/// `min-max` within the facet's bounds, either side open.
fn range_value(r: &RangeMeta, raw: &str) -> Option<String> {
    let flat: String = raw.chars().filter(|c| !is_space(*c)).collect();
    let (lo, hi) = flat.split_once('-')?;
    // None: nothing there. Some(None): not a number.
    let side = |s: &str| {
        let (whole, part) = s.split_once('.').unwrap_or((s, "0"));
        some(s).map(|s| (digits(whole) && digits(part)).then(|| number::from_text(s)))
    };
    let (lo, hi) = (side(lo), side(hi));
    let inside = |n: Option<f64>| n.is_none_or(|n| (r.min..=r.max).contains(&n));
    let (lo, hi) = match (lo, hi) {
        (None, None) | (Some(None), _) | (_, Some(None)) => return None,
        (lo, hi) => (lo.flatten(), hi.flatten()),
    };
    let crossed = lo.zip(hi).is_some_and(|(lo, hi)| lo > hi);
    let shown = |n: Option<f64>| n.map(number::to_string).unwrap_or_default();
    (inside(lo) && inside(hi) && !crossed).then(|| format!("{}-{}", shown(lo), shown(hi)))
}

/// A value as the explorer keeps it. Of a list only the options it names.
fn facet_value(f: &FacetDef, raw: &str) -> Option<String> {
    if f.kind.as_deref() == Some("range") {
        return f.range.as_ref().and_then(|r| range_value(r, raw));
    }
    let value = if f.multi == Some(true) {
        let picks: Vec<&str> = raw
            .split(MULTI_SEP)
            .filter_map(|part| option_of(f, part))
            .collect();
        some(&picks.join(MULTI_SEP))?.to_owned()
    } else {
        option_of(f, raw)?.to_owned()
    };
    canonical_facet_value(&f.key, &value)
}

fn province_code(raw: &str) -> Option<String> {
    let slug = slugify(raw);
    let mut by_code = VN_PROVINCES.iter().filter(|p| p.code == raw);
    let mut by_name = VN_PROVINCES
        .iter()
        .filter(|p| !slug.is_empty() && (slugify(p.name_en) == slug || slugify(p.name) == slug));
    let found = by_code.next().or_else(|| by_name.next());
    found.map(|p| p.code.to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    Action,
    Page,
}

/// A curated district in any spelling. The page may also hold another place, as the explorer read it.
fn district_value(raw: &str, from: From) -> Option<String> {
    let d = canonical_district_slug(raw);
    let as_read = from == From::Page && !d.is_empty() && d == raw;
    (is_curated(&d) || as_read).then_some(d)
}

impl<'a> View<'a> {
    fn new(category: &'a str, subcategory: String) -> Self {
        Self {
            category,
            facets: facets_for(category, some(&subcategory)),
            subcategory,
        }
    }

    fn facet(&self, key: &str) -> Option<&FacetDef> {
        self.facets.iter().find(|f| f.key == key)
    }

    /// The catalog's key that `raw` names here. ⚠️ The explorer's keys are case-sensitive: `jobType` is the teachers', `jobtype` the jobs'.
    fn catalog_key(&self, raw: &str) -> Option<&str> {
        let facets = self.facets.iter().map(|f| f.key.as_str());
        let facets = facets.filter(|key| *key != CONDITION_FACET.key);
        let mut keys = TOP_KEYS.into_iter().chain(facets);
        let (exact, lower) = (trim(raw), to_lower_case(trim(raw)));
        keys.clone()
            .find(|key| *key == exact)
            .or_else(|| keys.find(|key| to_lower_case(key) == lower))
    }

    /// An action's key. Nobody asks where a teacher lives.
    fn action_key(&self, raw: &str) -> Option<&str> {
        match self.catalog_key(raw)? {
            "district" if self.category == TEACHERS => Some(WORK_IN),
            "province" if self.category == TEACHERS => None,
            key => Some(key),
        }
    }

    /// None: this shelf does not take `raw` there.
    fn catalog_value(&self, key: &str, raw: &str, from: From) -> Option<String> {
        let teachers = self.category == TEACHERS;
        let v = trim(raw);
        let lower = to_lower_case(v);
        match key {
            "district" => district_value(v, from),
            "province" => province_code(v),
            "type" => {
                let mut types = types_for(self.category).into_iter();
                types.any(|t| t.as_str() == lower).then_some(lower)
            }
            "condition" => {
                let known = CONDITION_FACET.options.iter().any(|o| o.value == lower);
                (known && self.facet(&CONDITION_FACET.key).is_some()).then_some(lower)
            }
            "sort" => {
                let known = SORTS.iter().any(|(sort, _)| *sort == lower);
                (known && !(teachers && lower.starts_with("price"))).then_some(lower)
            }
            "priceMin" | "priceMax" if teachers => None,
            "priceMin" | "priceMax" => vnd_amount(v),
            _ => self.facet(key).and_then(|f| facet_value(f, v)),
        }
    }

    /// A list that kept fewer picks than `raw` named.
    fn dropped_picks(&self, key: &str, raw: &str, value: &str) -> bool {
        if self.facet(key).is_none_or(|f| f.multi != Some(true)) {
            return false;
        }
        let named = raw.split(MULTI_SEP).map(|part| to_lower_case(trim(part)));
        let named: HashSet<String> = named.filter(|part| !part.is_empty()).collect();
        multi_facet_values(key, Some(value)).len() < named.len()
    }
}

/// Sets a filter, or removes it. ⚠️ A newer price bound beats an older one that contradicts it: both together are an empty feed.
fn put(filters: &mut Filters, key: &str, value: Option<String>) {
    let Some(value) = value else {
        filters.shift_remove(key);
        return;
    };
    let bound = |key: &str| filters.get(key).map(|v| number::from_text(v));
    let n = number::from_text(&value);
    if key == "priceMax" && bound("priceMin").is_some_and(|min| min > n) {
        filters.shift_remove("priceMin");
    } else if key == "priceMin" && bound("priceMax").is_some_and(|max| max < n) {
        filters.shift_remove("priceMax");
    }
    filters.insert(key.to_owned(), value);
}

/// ⚠️ The place just asked for replaces the one there was: a curated district under another province is an empty feed. On the teachers'
/// shelf where they can teach also replaces where they live, and "anywhere" clears both.
fn replace_place(filters: &mut Filters, key: &str, value: Option<&str>, view: &View<'_>) {
    if view.category == TEACHERS {
        if key == WORK_IN {
            filters.shift_remove("district");
            filters.shift_remove("province");
        }
        return;
    }
    let is_hcmc = |code: &str| code == DISTRICTS_PROVINCE_CODE;
    match (key, value) {
        ("district", Some(_)) if filters.get("province").is_some_and(|p| !is_hcmc(p)) => {
            filters.shift_remove("province");
        }
        ("province", Some(code))
            if !is_hcmc(code) && filters.get("district").is_some_and(|d| is_curated(d)) =>
        {
            filters.shift_remove("district");
        }
        _ => {}
    }
}

/// One space between words, NFC.
fn words(s: &str) -> String {
    let s = nfc(s);
    let words: Vec<&str> = s.split(is_space).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

static LETTER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags(r"\p{L}", "u").ok());
/// What the model's search is not made of.
static NOT_A_SEARCH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[^\p{L}\p{N} -]", "u").ok());

/// ⛔ The model's search is short and plain, and never a word eno.vn may not say.
fn may_be_searched(said: &str) -> bool {
    said.chars().count() <= MODEL_SEARCH_MAX
        && NOT_A_SEARCH
            .as_ref()
            .is_some_and(|other| other.find(said).is_none())
        && !edition_banned(said)
}

/// The explorer's address: its own parameters in its order, then the facets by its own writer.
fn explorer_query(t: &Target) -> Query {
    let mut query = Query::default();
    query.set("category", &t.category);
    let top = TOP_KEYS
        .iter()
        .map(|key| (*key, t.filters.get(*key).map_or("", String::as_str)));
    for (name, value) in [("subcategory", t.subcategory.as_str()), ("q", &t.q)]
        .into_iter()
        .chain(top)
    {
        if !value.is_empty() {
            query.set(name, value);
        }
    }
    let mut facets = t.filters.clone();
    facets.retain(|key, _| !TOP_KEYS.contains(&key.as_str()));
    let subcategory = some(&t.subcategory).unwrap_or("all");
    apply_filter_params(&mut query, &facets, &t.category, subcategory);
    query
}

/// What the explorer read, back in the catalog's words.
fn target_of(s: ExplorerUrlState) -> Target {
    let unless = |none: &str, value: &str| some(value).filter(|v| *v != none).map(str::to_owned);
    let mut prices = some(&s.price_range)
        .filter(|range| *range != "all")
        .into_iter()
        .flat_map(|range| range.split('-'))
        .map(str::to_owned);
    let top = [
        unless("all", &s.district),
        unless("", &s.province),
        unless("all", &s.listing_type),
        unless("all", &s.condition),
        unless("newest", s.sort.as_str()),
        prices.next(),
        prices.next(),
    ];
    let top = TOP_KEYS.into_iter().zip(top);
    let mut filters: Filters = top
        .filter_map(|(key, value)| Some((key.to_owned(), value.filter(|v| !v.is_empty())?)))
        .collect();
    filters.extend(s.custom_filters);
    Target {
        subcategory: unless("all", &s.subcategory).unwrap_or_default(),
        category: s.category,
        q: s.query,
        filters,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct District {
    slug: String,
    name_en: String,
}

/// `DISTRICTS` of the listings explorer; a test holds that the file reads.
static DISTRICTS: LazyLock<Vec<District>> = LazyLock::new(|| {
    let file = include_str!("../../../contract/listings-districts.json");
    serde_json::from_str(file).unwrap_or_else(|error| {
        tracing::error!(%error, "listings-districts.json");
        Vec::new()
    })
});

/// `districtSlugLabel(slug, 'en')`
fn district_slug_label(slug: &str) -> String {
    if let Some(d) = DISTRICTS.iter().find(|d| d.slug == slug) {
        return d.name_en.clone();
    }
    let mut inside = false;
    let letter = |c: char| {
        let starts = !std::mem::replace(&mut inside, c.is_ascii_alphanumeric() || c == '_');
        if starts { c.to_ascii_uppercase() } else { c }
    };
    slug.replace('-', " ").chars().map(letter).collect()
}

/// ⚠️ The taxonomy's units are the slider's, in Vietnamese; the caption is English.
const fn english_unit(column: RangeColumn) -> &'static str {
    match column {
        RangeColumn::Year => "",
        RangeColumn::MileageKm => " km",
        RangeColumn::EngineL => " L",
        RangeColumn::EngineCc => " cc",
        RangeColumn::AreaM2 => " m²",
        RangeColumn::SalaryM => " million đ/month",
    }
}

fn integer(n: f64) -> String {
    format_integer(n, &MoneyLocale::En)
}

/// `customFilterChipLabel(…, 'en')`: a facet as the explorer's chip names it.
fn chip_label(f: &FacetDef, value: &str) -> String {
    let (key, name) = (&f.key, &f.label);
    if let Some(range) = f
        .range
        .as_ref()
        .filter(|_| f.kind.as_deref() == Some("range"))
    {
        let mut sides = value
            .split('-')
            .chain([""])
            .map(|side| some(side).map(number::from_text));
        let (lo, hi) = (sides.next().flatten(), sides.next().flatten());
        let shown = |n: f64| {
            if range.step < 1.0 {
                let tenths = number::to_fixed(number::round(n * 10.0) / 10.0, 1);
                tenths.strip_suffix(".0").unwrap_or(&tenths).to_owned()
            } else if range.max >= 10_000.0 {
                integer(n)
            } else {
                number::to_string(number::round(n))
            }
        };
        let unit = english_unit(range.column);
        let finite = [lo, hi].into_iter().flatten().all(f64::is_finite);
        return match (lo, hi) {
            (Some(lo), Some(hi)) if finite => {
                format!("{name} {}–{}{unit}", shown(lo), shown(hi))
            }
            (Some(lo), None) if finite => format!("{name} ≥ {}{unit}", shown(lo)),
            (None, Some(hi)) if finite => format!("{name} ≤ {}{unit}", shown(hi)),
            _ => format!("{key}: {value}"),
        };
    }
    let Some(option) = f.options.iter().find(|o| o.value == value) else {
        return format!("{name}: {value}");
    };
    let label = &option.label;
    // "2 BR" says what it counts.
    let has_letter = || LETTER.as_ref().is_some_and(|l| l.find(label).is_some());
    if label == name || (label.starts_with(|c: char| c.is_ascii_digit()) && has_letter()) {
        label.clone()
    } else {
        format!("{name}: {label}")
    }
}

/// The caption, in English: "Teachers · Can teach in: District 1 · Native speaker: Native".
fn browse_label(t: &Target) -> String {
    let filter = |key: &str| t.filters.get(key).map(String::as_str);
    let pay = if t.category == "jobs" {
        "Salary"
    } else {
        "Price"
    };
    let lives = |place: &str| {
        if t.category == TEACHERS {
            format!("Lives in {place}")
        } else {
            place.to_owned()
        }
    };
    let category = CATEGORY_BY_SLUG.get(t.category.as_str());
    let mut parts: Vec<String> = category.into_iter().map(|c| c.name.clone()).collect();
    let mut shelves = subcategories_for(&t.category).iter();
    parts.extend(
        shelves
            .find(|s| s.slug == t.subcategory)
            .map(|s| s.name.clone()),
    );
    // A shelf of one kind says nothing by naming it.
    if let Some(kind) = filter("type").filter(|_| types_for(&t.category).len() > 1) {
        let known = LISTING_TYPES.iter().find(|x| x.value.as_str() == kind);
        parts.push(known.map_or(kind, |x| &x.label).to_owned());
    }
    // ⛔ The guide says the caption: a word eno.vn may not say stays in the address, which is the person's own page.
    if !t.q.is_empty() && !edition_banned(&t.q) {
        parts.push(format!("\"{}\"", t.q));
    }
    parts.extend(filter("district").map(|d| lives(&district_slug_label(d))));
    let mut provinces = VN_PROVINCES.iter();
    parts.extend(
        filter("province")
            .and_then(|code| provinces.find(|p| p.code == code))
            .map(|p| lives(p.name_en)),
    );
    let mut conditions = CONDITION_FACET.options.iter();
    parts.extend(
        filter("condition")
            .and_then(|value| conditions.find(|o| o.value == value))
            .map(|o| o.label.clone()),
    );
    let facets = facets_for(&t.category, some(&t.subcategory));
    for (key, value) in &t.filters {
        let facet = facets.iter().find(|f| f.key == *key);
        let Some(f) = facet.filter(|_| !TOP_KEYS.contains(&key.as_str())) else {
            continue;
        };
        if f.multi == Some(true) {
            let picks = multi_facet_values(key, Some(value));
            parts.extend(picks.iter().map(|pick| chip_label(f, pick)));
        } else {
            parts.push(chip_label(f, value));
        }
    }
    let price = |key: &str| filter(key).map(number::from_text);
    let money = |n: f64| format_money_full(n, "₫", MoneyLocale::En);
    parts.extend(match (price("priceMin"), price("priceMax")) {
        (Some(min), Some(max)) => Some(format!("{pay} {}–{}", integer(min), money(max))),
        (Some(min), None) => Some(format!("{pay} ≥ {}", money(min))),
        (None, Some(max)) => Some(format!("{pay} ≤ {}", money(max))),
        (None, None) => None,
    });
    let sort = SORTS.iter().find(|(sort, _)| Some(*sort) == filter("sort"));
    parts.extend(sort.map(|(_, label)| label.replacen("Price", pay, 1)));
    parts.join(" · ")
}

/// How much of an action held.
#[derive(Default)]
struct Tally {
    accepted: usize,
    refused: usize,
}

impl Tally {
    fn note(&mut self, holds: bool) -> bool {
        *(if holds {
            &mut self.accepted
        } else {
            &mut self.refused
        }) += 1;
        holds
    }
}

fn text_of<'a>(filter: &'a Value, name: &str) -> &'a str {
    filter.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// What the page holds that the catalog cannot name goes with a refinement: brand, model and line on their own shelf, a ward in its place.
fn keep_on(query: &mut Query, page: &PageState, keep: &Filters, same_aisle: bool) {
    let kept = |key: &str| keep.get(key).filter(|value| !value.is_empty());
    let aisle = ["brand", "model", "line"].into_iter();
    for key in aisle.filter(|_| same_aisle).chain(["deal", "match"]) {
        if let Some(value) = kept(key) {
            query.set(key, value);
        }
    }
    let before = page.href.split_once('?').map_or("", |(_, query)| query);
    let before = Query::parse(before.split('#').next().unwrap_or_default());
    let in_province = query.get("province").is_some_and(|p| !p.is_empty());
    let same = |key: &str| query.get(key) == before.get(key);
    let same_place = in_province && same("province") && same("district");
    if let Some(ward) = kept("ward").filter(|_| same_place) {
        query.set("ward", ward);
    }
}

/// `browse` and `find`. A refinement of the shelf already open starts from what the page shows, anything else from nothing.
fn resolve_browse(a: &ConciergeAction, page: &PageState, variant: &str) -> Option<ResolvedAction> {
    let refine = a.mode == "refine";
    // Only a page of the explorer has a category.
    let open_shelf = page.category.as_deref().unwrap_or_default();
    let named = to_lower_case(trim(&a.category));
    let category = match some(&named) {
        Some(named) => named,
        None if refine => open_shelf,
        None => "",
    };
    if !is_concierge_category(category) {
        return None;
    }
    let same_shelf = open_shelf == category;
    let base = refine && same_shelf;
    let page_aisle = page.subcategory.as_deref().unwrap_or_default();
    let mut tally = Tally::default();

    let mut subcategory = String::new();
    if base && !page_aisle.is_empty() {
        match subcategory_of(page_aisle, category) {
            Some(kept) => subcategory = kept,
            // ⛔ The page's own aisle is one the guide may not open: it is left, and that is said.
            None => tally.refused += 1,
        }
    }
    if !trim(&a.subcategory).is_empty() {
        let given = subcategory_of(&a.subcategory, category);
        if tally.note(given.is_some()) {
            subcategory = given.unwrap_or_default();
        }
    }
    let view = View::new(category, subcategory);

    let mut filters = Filters::new();
    if base {
        for (raw, value) in page.filters.iter().filter(|(_, value)| !is_any(value)) {
            if let Some(key) = view.catalog_key(raw)
                && let Some(value) = view.catalog_value(key, value, From::Page)
            {
                put(&mut filters, key, Some(value));
            }
        }
    }
    let mut rate_max = None;
    for filter in a.filters.iter().take(MAX_FILTERS) {
        let (raw_key, raw) = (text_of(filter, "key"), text_of(filter, "value"));
        let remove = is_any(raw);
        if trim(raw_key) == RATE_KEY && category == TEACHERS {
            // ⛔ Only a find reads the teachers' rates. A list on the screen cannot apply it, so that is said.
            let cap = rate_max_of(raw).filter(|_| a.kind == "find");
            if tally.note(cap.is_some() || remove) {
                rate_max = cap.or(rate_max);
            }
            continue;
        }
        let key = view.action_key(raw_key);
        let value = key
            .filter(|_| !remove)
            .and_then(|key| view.catalog_value(key, raw, From::Action));
        let Some(key) = key.filter(|_| remove || value.is_some()) else {
            tally.refused += 1;
            continue;
        };
        tally.accepted += 1;
        if value
            .as_deref()
            .is_some_and(|value| view.dropped_picks(key, raw, value))
        {
            tally.refused += 1;
        }
        replace_place(&mut filters, key, value.as_deref(), &view);
        put(&mut filters, key, value);
    }

    let mut q = if base {
        words(&page.search)
    } else {
        String::new()
    };
    if utf16_len(&q) > PAGE_SEARCH_MAX {
        q.clear();
    }
    let said = words(&a.search);
    if !said.is_empty() && tally.note(is_any(&said) || may_be_searched(&said)) {
        q = if is_any(&said) { String::new() } else { said };
    }

    // ⛔ Nothing that holds was asked of the open shelf: nothing moves, and the guide says so.
    if same_shelf && tally.accepted == 0 && tally.refused > 0 {
        return None;
    }
    let same_aisle = view.subcategory == page_aisle;
    let survived = target_of(read_explorer_url(&explorer_query(&Target {
        category: category.to_owned(),
        subcategory: view.subcategory,
        q,
        filters,
    })));
    let mut query = explorer_query(&survived);
    if let Some(keep) = page.keep.as_ref().filter(|_| base) {
        keep_on(&mut query, page, keep, same_aisle);
    }
    Some(ResolvedAction::Browse {
        href: localized_href(&format!("/?{query}"), variant, &VI_PILOT),
        label: browse_label(&survived),
        category: category.to_owned(),
        partial: tally.refused > 0,
        rate_max,
    })
}

/// A Prisma `cuid()`: nothing else reaches a path.
fn is_listing_id(id: &str) -> bool {
    id.strip_prefix('c').is_some_and(|rest| {
        let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        (20..=30).contains(&rest.len()) && rest.bytes().all(known)
    })
}

/// `resolveAction`. None: there is nothing to follow. `lang` is the reader's language, `listing_ids` those of this turn's own cards.
#[must_use]
pub fn resolve_action(
    a: &ConciergeAction,
    page: &PageState,
    lang: &str,
    listing_ids: &HashSet<String>,
) -> Option<ResolvedAction> {
    let language = Language::from_code(lang).unwrap_or(Language::En);
    let variant = variant_of_language(language).as_str();
    let target = trim(&a.target);
    match a.kind.as_str() {
        "browse" | "find" => resolve_browse(a, page, variant),
        // ⛔ Only an id the server put before the model in this turn.
        "listing" => {
            let offered = listing_ids.contains(target) && is_listing_id(target);
            offered.then(|| ResolvedAction::Listing {
                href: localized_href(&format!("/listings/{target}"), variant, &VI_PILOT),
                label: "Listing details".to_owned(),
            })
        }
        "page" => {
            let (_, page) = CONCIERGE_PAGES.iter().find(|(key, _)| *key == target)?;
            Some(ResolvedAction::Page {
                href: localized_href(page.path, variant, &VI_PILOT),
                label: page.label.to_owned(),
                closes: page.closes,
            })
        }
        _ => None,
    }
}
