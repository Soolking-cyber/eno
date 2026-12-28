//! `src/lib/taxonomy.ts`; unit `shared:lib#57`, note `shared-lib-57.md`.
//!
//! Others also import `CATEGORY_BY_SLUG`, `CONDITION_FACET`, `LICENCE_CHECK_SUBCATEGORIES`, `LISTING_TYPES`, `LISTING_TYPE_LABEL`,
//! `NON_POSTING_CATEGORIES`, `POST_HIDDEN_ON_MARKETPLACE`, `SUBCATEGORY_FALLBACK`, `TAXONOMY`, `TEACHER_PROFILE_REFUSAL`.
//!
//! The tables and their words come from `contract/taxonomy.json`, exported from the TypeScript. `parseSalaryInput` and
//! `DESK_SHORTCUTS` (always empty) are only read by React and stay there (decision 9).

use std::collections::HashMap;
use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::url::Query;
use js_compat::{json, number, text, value};
use regress::Regex;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RentalPeriod {
    #[serde(rename = "hourly")]
    Hourly,
    #[serde(rename = "daily")]
    Daily,
    #[serde(rename = "weekly")]
    Weekly,
    #[serde(rename = "monthly")]
    Monthly,
}

impl RentalPeriod {
    const ALL: [Self; 4] = [Self::Hourly, Self::Daily, Self::Weekly, Self::Monthly];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    /// `RENT_UNIT`: the suffix a stored unit carries.
    fn unit(self) -> &'static str {
        match self {
            Self::Hourly => "hour",
            Self::Daily => "day",
            Self::Weekly => "week",
            Self::Monthly => "month",
        }
    }
}

/// How a service is charged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ServicePriceBasis {
    #[serde(rename = "hourly")]
    Hourly,
    #[serde(rename = "one-time")]
    OneTime,
}

impl ServicePriceBasis {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hourly => "hourly",
            Self::OneTime => "one-time",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RangeMeta {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub column: RangeColumn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingType {
    #[serde(rename = "sell")]
    Sell,
    #[serde(rename = "rent")]
    Rent,
    #[serde(rename = "free")]
    Free,
    #[serde(rename = "wanted")]
    Wanted,
    #[serde(rename = "wholesale")]
    Wholesale,
    #[serde(rename = "service")]
    Service,
    #[serde(rename = "job")]
    Job,
    #[serde(rename = "event")]
    Event,
    #[serde(rename = "teacher")]
    Teacher,
}

impl ListingType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sell => "sell",
            Self::Rent => "rent",
            Self::Free => "free",
            Self::Wanted => "wanted",
            Self::Wholesale => "wholesale",
            Self::Service => "service",
            Self::Job => "job",
            Self::Event => "event",
            Self::Teacher => "teacher",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RangeColumn {
    #[serde(rename = "year")]
    Year,
    #[serde(rename = "mileageKm")]
    MileageKm,
    #[serde(rename = "engineL")]
    EngineL,
    #[serde(rename = "engineCc")]
    EngineCc,
    #[serde(rename = "areaM2")]
    AreaM2,
    #[serde(rename = "salaryM")]
    SalaryM,
}

impl RangeColumn {
    /// The `Listing` column, which is also the word in `range_<column>`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::MileageKm => "mileageKm",
            Self::EngineL => "engineL",
            Self::EngineCc => "engineCc",
            Self::AreaM2 => "areaM2",
            Self::SalaryM => "salaryM",
        }
    }
}

/// One chip of a facet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FacetOption {
    pub value: String,
    pub label: String,
    pub label_vi: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub or_more: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word: Option<bool>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FacetDef {
    pub key: String,
    pub label: String,
    pub label_vi: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<RangeMeta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subcats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_subcats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_names: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multi: Option<bool>,
    pub options: Vec<FacetOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubcatDef {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
    pub icon: String,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CategoryDef {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
    pub icon: String,
    pub color: String,
    pub description: String,
    pub types: Vec<ListingType>,
    pub subcategories: Vec<SubcatDef>,
    pub facets: Vec<FacetDef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListingTypeDef {
    pub value: ListingType,
    pub label: String,
    pub label_vi: String,
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntentShortcut {
    #[serde(rename = "type")]
    pub listing_type: ListingType,
    pub name: String,
    pub name_vi: String,
    pub icon: String,
}

/// A pair of words, English and Vietnamese.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    pub en: String,
    pub vi: String,
}

/// The pair of labels of a job's text fact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabelPair {
    pub label: String,
    pub label_vi: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Table {
    taxonomy: Vec<CategoryDef>,
    listing_types: Vec<ListingTypeDef>,
    intent_shortcuts: Vec<IntentShortcut>,
    condition_facet: FacetDef,
    job_text_attributes: IndexMap<String, LabelPair>,
    marketplace_category_descriptions: IndexMap<String, String>,
    teacher_profile_refusal: Words,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            taxonomy: Vec::new(),
            listing_types: Vec::new(),
            intent_shortcuts: Vec::new(),
            condition_facet: FacetDef {
                key: String::new(),
                label: String::new(),
                label_vi: String::new(),
                kind: None,
                range: None,
                subcats: None,
                optional: None,
                exclude_subcats: None,
                derived: None,
                filter_only: None,
                place_names: None,
                multi: None,
                options: Vec::new(),
            },
            job_text_attributes: IndexMap::new(),
            marketplace_category_descriptions: IndexMap::new(),
            teacher_profile_refusal: Words {
                en: String::new(),
                vi: String::new(),
            },
        }
    }
}

/// `MAX_YEAR` goes where the export wrote 0: next year's models are on sale. The year is UTC's (decision 20).
fn read_table(max_year: i32) -> serde_json::Result<Table> {
    let mut table: Table = serde_json::from_str(include_str!("../../../contract/taxonomy.json"))?;
    let facets = table.taxonomy.iter_mut().flat_map(|c| c.facets.iter_mut());
    for range in facets.filter_map(|f| f.range.as_mut()) {
        if range.column == RangeColumn::Year {
            range.max = f64::from(max_year);
        }
    }
    Ok(table)
}

/// The file is compiled in and a test reads it, so the empty table is never served.
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let max_year = time::OffsetDateTime::now_utc().year() + 1;
    read_table(max_year).unwrap_or_else(|error| {
        tracing::error!(%error, "taxonomy.json");
        Table::default()
    })
});

pub static TAXONOMY: LazyLock<&'static [CategoryDef]> = LazyLock::new(|| &TABLE.taxonomy);

pub static CATEGORY_BY_SLUG: LazyLock<IndexMap<&'static str, &'static CategoryDef>> =
    LazyLock::new(|| TAXONOMY.iter().map(|c| (c.slug.as_str(), c)).collect());

pub static LISTING_TYPES: LazyLock<&'static [ListingTypeDef]> =
    LazyLock::new(|| &TABLE.listing_types);

pub static LISTING_TYPE_LABEL: LazyLock<IndexMap<ListingType, Words>> = LazyLock::new(|| {
    let words = |t: &ListingTypeDef| Words {
        en: t.label.clone(),
        vi: t.label_vi.clone(),
    };
    LISTING_TYPES.iter().map(|t| (t.value, words(t))).collect()
});

pub static INTENT_SHORTCUTS: LazyLock<&'static [IntentShortcut]> =
    LazyLock::new(|| &TABLE.intent_shortcuts);

pub static CONDITION_FACET: LazyLock<&'static FacetDef> = LazyLock::new(|| &TABLE.condition_facet);

pub static JOB_TEXT_ATTRIBUTES: LazyLock<&'static IndexMap<String, LabelPair>> =
    LazyLock::new(|| &TABLE.job_text_attributes);

pub static MARKETPLACE_CATEGORY_DESCRIPTIONS: LazyLock<&'static IndexMap<String, String>> =
    LazyLock::new(|| &TABLE.marketplace_category_descriptions);

pub static TEACHER_PROFILE_REFUSAL: LazyLock<&'static Words> =
    LazyLock::new(|| &TABLE.teacher_profile_refusal);

pub const VISA_CATEGORY_SLUG: &str = "services";

pub const VISA_SUBCATEGORY_SLUG: &str = "visa-legal";

pub const LICENCE_CHECK_SUBCATEGORIES: [&str; 2] = ["visa-legal", "legal-permits"];

pub const ROOM_COUNT_TOP: u8 = 6;

pub const NON_POSTING_CATEGORIES: [&str; 1] = ["teachers"];

pub const BRAND_CATEGORY_SLUGS: [&str; 8] = [
    "electronics",
    "fashion-beauty",
    "sports",
    "vehicles",
    "rentals",
    "furniture-appliances",
    "baby-kids",
    "hobbies-sports",
];

pub const POST_HIDDEN_ON_MARKETPLACE: [&str; 1] = ["tickets-travel/visa-runs"];

/// Category to the subcategory a post with no pick and no keyword goes to.
pub const SUBCATEGORY_FALLBACK: [(&str, &str); 1] = [("services", "service-other")];

/// The category, subcategory and intent of the post a teacher profile replaces.
pub struct SeekingPost {
    pub category: &'static str,
    pub subcategory: &'static str,
    pub listing_type: ListingType,
}

pub const TEACHER_SEEKING_POST: SeekingPost = SeekingPost {
    category: "jobs",
    subcategory: "teaching",
    listing_type: ListingType::Wanted,
};

pub const RANGE_COLUMNS: [RangeColumn; 6] = [
    RangeColumn::Year,
    RangeColumn::MileageKm,
    RangeColumn::EngineL,
    RangeColumn::EngineCc,
    RangeColumn::AreaM2,
    RangeColumn::SalaryM,
];

pub const FREE_TEXT_ATTRIBUTES: [&str; 3] = ["author", "publisher", "sizes"];

pub const BOOK_SUBCATEGORIES: [&str; 7] = [
    "literature",
    "self-help-business",
    "childrens-books",
    "textbooks-exam",
    "languages-dictionaries",
    "comics-manga",
    "books-other",
];

fn category(slug: &str) -> Option<&'static CategoryDef> {
    CATEGORY_BY_SLUG.get(slug).copied()
}

/// A string that `if (s)` would take.
fn some_text(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

#[must_use]
pub fn is_required_facet(f: &FacetDef) -> bool {
    f.kind.as_deref() != Some("range") && f.optional != Some(true) && f.derived != Some(true)
}

/// The facets the post form shows: all but the derived ones.
#[must_use]
pub fn askable_facets_for(category_slug: &str, subcategory_slug: Option<&str>) -> Vec<FacetDef> {
    let mut facets = facets_for(category_slug, subcategory_slug);
    facets.retain(|f| f.derived != Some(true));
    facets
}

/// A listing's attributes as an object, from the stored JSON text or the object a client sent. `None` for anything else.
///
/// JSON nested deeper than 128 or holding a number beyond a double's range reads as `None` here, where JavaScript reads it.
#[must_use]
pub fn attribute_bag(attributes: &Value) -> Option<IndexMap<String, Value>> {
    let bag = match attributes {
        Value::String(s) => json::parse(s).ok()?,
        Value::Object(_) => json::as_javascript(attributes.clone()),
        _ => return None,
    };
    match bag {
        Value::Object(map) => Some(map.into_iter().collect()),
        _ => None,
    }
}

/// The description this edition shows for a category: the marketplace's own where it has one, else the canonical one.
#[must_use]
pub fn category_description_for(
    slug: &str,
    canonical: Option<&str>,
    marketplace: bool,
) -> Option<String> {
    let own = marketplace
        .then(|| MARKETPLACE_CATEGORY_DESCRIPTIONS.get(slug))
        .flatten();
    own.map(String::as_str).or(canonical).map(str::to_owned)
}

#[must_use]
pub fn category_has_brand(slug: Option<&str>) -> bool {
    some_text(slug).is_some_and(|s| BRAND_CATEGORY_SLUGS.contains(&s))
}

/// Where a listing stands, for the label of one of its attributes.
#[derive(Clone, Copy, Debug)]
pub struct DetailRowPlace<'a> {
    pub category_slug: &'a str,
    pub subcategory_slug: Option<&'a str>,
    pub listing_type: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailRowLabel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_text: Option<LabelPair>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facet: Option<FacetDef>,
    pub raw_key: String,
    /// The English label as the page prints it.
    pub en: String,
}

/// The label the listing page prints for an attribute key.
#[must_use]
pub fn detail_row_label(key: &str, place: DetailRowPlace<'_>) -> DetailRowLabel {
    let job_text = (place.listing_type == Some("job"))
        .then(|| JOB_TEXT_ATTRIBUTES.get(key))
        .flatten()
        .cloned();
    let facet = if job_text.is_some() {
        None
    } else {
        facets_for(place.category_slug, place.subcategory_slug)
            .into_iter()
            .find(|f| f.filter_only != Some(true) && f.key == key)
    };
    let mut spaced = String::with_capacity(key.len());
    for c in key.chars() {
        if c.is_ascii_uppercase() {
            spaced.push(' ');
        }
        spaced.push(c);
    }
    let raw_key = text::to_lower_case(&spaced);
    let label = job_text
        .as_ref()
        .map(|j| j.label.as_str())
        .or_else(|| facet.as_ref().map(|f| f.label.as_str()))
        .unwrap_or(&raw_key);
    let mut chars = label.chars();
    let en = match chars.next() {
        // `charAt(0)` of a character outside the BMP is half of it, which has no upper case.
        Some(first) if first.len_utf16() == 1 => {
            let mut en = text::to_upper_case(first.encode_utf8(&mut [0; 4]));
            en.push_str(chars.as_str());
            en
        }
        _ => label.to_owned(),
    };
    DetailRowLabel {
        job_text,
        facet,
        raw_key,
        en,
    }
}

/// The URL parameter a filter on facet `key` travels under: `range_<column>` for a range facet of the view, else `attr_<key>`.
#[must_use]
pub fn facet_param_name(
    key: &str,
    category_slug: Option<&str>,
    subcategory_slug: Option<&str>,
) -> String {
    let sub = some_text(subcategory_slug).filter(|s| *s != "all");
    let range = some_text(category_slug).and_then(|c| {
        range_facets_for(c, sub)
            .into_iter()
            .find(|f| f.key == key)
            .and_then(|f| f.range)
    });
    match range {
        Some(range) => format!("range_{}", range.column.as_str()),
        None => format!("attr_{key}"),
    }
}

fn facet_refs(category_slug: &str, subcategory_slug: Option<&str>) -> Vec<&'static FacetDef> {
    let sub = some_text(subcategory_slug);
    let names = |list: &[String], sub: &str| list.iter().any(|s| s == sub);
    let all = category(category_slug).map_or(&[][..], |c| &c.facets);
    all.iter()
        .filter(|f| {
            let excluded = f.exclude_subcats.as_deref().zip(sub);
            if excluded.is_some_and(|(list, sub)| names(list, sub)) {
                return false;
            }
            f.subcats
                .as_deref()
                .is_none_or(|list| sub.is_some_and(|sub| names(list, sub)))
        })
        .collect()
}

/// The facets of a category, narrowed to a subcategory when one is given.
#[must_use]
pub fn facets_for(category_slug: &str, subcategory_slug: Option<&str>) -> Vec<FacetDef> {
    facet_refs(category_slug, subcategory_slug)
        .into_iter()
        .cloned()
        .collect()
}

/// The numeric facets of a view; each has its `range`.
#[must_use]
pub fn range_facets_for(category_slug: &str, subcategory_slug: Option<&str>) -> Vec<FacetDef> {
    facet_refs(category_slug, subcategory_slug)
        .into_iter()
        .filter(|f| f.kind.as_deref() == Some("range") && f.range.is_some())
        .cloned()
        .collect()
}

/// The subcategory a new post is filed under: the pick, else what the title reads as, else title and description, else
/// the category's catch-all, else its first.
#[must_use]
pub fn filed_subcategory(
    category_slug: &str,
    picked: Option<&str>,
    title: &str,
    description: &str,
    marketplace: bool,
) -> Option<String> {
    let subs = postable_subcategories_for(category_slug, None, marketplace);
    let has = |slug: &str| subs.iter().any(|s| s.slug == slug);
    if let Some(picked) = some_text(picked)
        && has(picked)
    {
        return Some(picked.to_owned());
    }
    let suggested = suggest_subcategory(category_slug, title)
        .or_else(|| suggest_subcategory(category_slug, &format!("{title} {description}")));
    if let Some(suggested) = suggested
        && has(suggested)
    {
        return Some(suggested.to_owned());
    }
    let fallback = SUBCATEGORY_FALLBACK
        .iter()
        .find(|(c, _)| *c == category_slug)
        .and_then(|(_, sub)| subs.iter().find(|s| s.slug == *sub));
    fallback.or_else(|| subs.first()).map(|s| s.slug.clone())
}

/// e-Visa or Legal & permits. Says nothing about who posted.
#[must_use]
pub fn is_licence_check_slot(category_slug: &str, subcategory_slug: Option<&str>) -> bool {
    category_slug == VISA_CATEGORY_SLUG
        && LICENCE_CHECK_SUBCATEGORIES.contains(&subcategory_slug.unwrap_or(""))
}

/// Whether anybody posts into this category.
#[must_use]
pub fn is_postable_category(slug: Option<&str>) -> bool {
    some_text(slug).is_some_and(|s| !NON_POSTING_CATEGORIES.contains(&s))
}

#[must_use]
pub fn is_postable_subcategory(
    category_slug: &str,
    subcategory_slug: Option<&str>,
    marketplace: bool,
) -> bool {
    let Some(sub) = some_text(subcategory_slug) else {
        return true;
    };
    !(marketplace
        && POST_HIDDEN_ON_MARKETPLACE.contains(&format!("{category_slug}/{sub}").as_str()))
}

#[must_use]
pub fn is_range_column(s: &str) -> bool {
    RANGE_COLUMNS.iter().any(|c| c.as_str() == s)
}

#[must_use]
pub fn is_teacher_seeking_post(
    category_slug: &str,
    listing_type: Option<&str>,
    subcategory_slug: Option<&str>,
) -> bool {
    category_slug == TEACHER_SEEKING_POST.category
        && listing_type == Some(TEACHER_SEEKING_POST.listing_type.as_str())
        && subcategory_slug == Some(TEACHER_SEEKING_POST.subcategory)
}

/// The slot an e-visa product is sold from.
#[must_use]
pub fn is_visa_product_slot(category_slug: &str, subcategory_slug: Option<&str>) -> bool {
    category_slug == VISA_CATEGORY_SLUG && subcategory_slug == Some(VISA_SUBCATEGORY_SLUG)
}

/// Whether the listing waits for the licence check. `desk` = posted by eno's own desk.
#[must_use]
pub fn licence_check_hold(category_slug: &str, subcategory_slug: Option<&str>, desk: bool) -> bool {
    is_licence_check_slot(category_slug, subcategory_slug) && !desk
}

#[derive(Clone, Copy, Debug)]
pub struct MoneyInput<'a> {
    pub category_slug: &'a str,
    pub subcategory_slug: Option<&'a str>,
    pub listing_type: Option<&'a str>,
    pub rental_period: Option<RentalPeriod>,
    pub price_basis: Option<ServicePriceBasis>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingMoney {
    pub currency: &'static str,
    pub price_unit: String,
    pub iso_code: &'static str,
}

/// The money shape a listing is stored with: always dong, the unit by intent.
#[must_use]
pub fn listing_money_for(input: MoneyInput<'_>) -> ListingMoney {
    let t = input.listing_type;
    let hourly = input.price_basis == Some(ServicePriceBasis::Hourly)
        && matches!(t, Some("service" | "wanted"))
        && service_price_basis_applies(input.category_slug, input.subcategory_slug);
    let price_unit = match t {
        Some("rent") => format!(
            "VND/{}",
            input.rental_period.unwrap_or(RentalPeriod::Monthly).unit()
        ),
        Some("job" | "teacher") => "VND/month".to_owned(),
        _ if hourly => "VND/hour".to_owned(),
        Some("service") => "VND/service".to_owned(),
        _ => "VND".to_owned(),
    };
    ListingMoney {
        currency: "₫",
        price_unit,
        iso_code: "VND",
    }
}

/// A copy of the parameters with a subcategory that became a category rewritten.
#[must_use]
pub fn migrate_legacy_category_params(params: &[(String, String)]) -> Query {
    let mut next = Query::from(params.to_vec());
    if next.get("category") == Some("hobbies-sports") && next.get("subcategory") == Some("books") {
        next.set("category", "books-stationery");
        next.delete("subcategory");
        next.delete("attr_bookLanguage");
    }
    next
}

/// An intent no offer is ever made on: a job and a Wanted ad.
#[must_use]
pub fn offerless_type(listing_type: Option<&str>) -> bool {
    pays_salary(listing_type) || listing_type == Some("wanted")
}

/// Whether this intent is paid a salary instead of carrying a price.
#[must_use]
pub fn pays_salary(listing_type: Option<&str>) -> bool {
    listing_type == Some("job")
}

/// The subcategories offered for a new post; `keep`, the one already on the form, stays.
#[must_use]
pub fn postable_subcategories_for(
    category_slug: &str,
    keep: Option<&str>,
    marketplace: bool,
) -> Vec<&'static SubcatDef> {
    subcategories_for(category_slug)
        .iter()
        .filter(|s| {
            keep == Some(s.slug.as_str())
                || is_postable_subcategory(category_slug, Some(&s.slug), marketplace)
        })
        .collect()
}

/// The period a rent price is quoted per, from the `rentalPeriod` attribute. `long-term` is a month.
#[must_use]
pub fn rental_period_of(attributes: &Value) -> Option<RentalPeriod> {
    let bag = attribute_bag(attributes)?;
    let v = bag.get("rentalPeriod")?.as_str()?;
    if v == "long-term" {
        return Some(RentalPeriod::Monthly);
    }
    RentalPeriod::ALL.into_iter().find(|p| p.as_str() == v)
}

/// The period a stored rent unit says (`VND/day` is daily).
#[must_use]
pub fn rental_period_of_unit(price_unit: Option<&str>) -> Option<RentalPeriod> {
    let unit = price_unit?;
    let unit = unit.strip_prefix("VND/").unwrap_or(unit);
    RentalPeriod::ALL.into_iter().find(|p| p.unit() == unit)
}

/// The intent a new listing is stored with: the requested one if the category offers it, else its first.
#[must_use]
pub fn resolve_listing_type(category_slug: &str, requested: &Value) -> ListingType {
    let allowed = types_for(category_slug);
    let requested = if requested.is_null() {
        String::new()
    } else {
        value::to_text(Some(requested))
    };
    let requested = text::trim(&requested);
    let found = allowed.iter().find(|t| t.as_str() == requested);
    // Every list of types has one.
    found
        .or_else(|| allowed.first())
        .copied()
        .unwrap_or(ListingType::Sell)
}

/// The bedroom and bathroom facets of an imported home as `attributes` JSON. A missing field is `Value::Null`.
#[must_use]
pub fn room_attributes(bedrooms: &Value, bathrooms: &Value) -> Option<String> {
    let fields: Vec<String> = [("bedrooms", bedrooms), ("bathrooms", bathrooms)]
        .into_iter()
        // The key and the value are both plain ASCII, so nothing needs escaping.
        .filter_map(|(key, v)| room_count_value(v).map(|n| format!("\"{key}\":\"{n}\"")))
        .collect();
    (!fields.is_empty()).then(|| format!("{{{}}}", fields.join(",")))
}

/// The stored value of a room count, `1` to `6`; `None` when there is no positive count.
#[must_use]
pub fn room_count_value(n: &Value) -> Option<String> {
    let v = match n {
        Value::String(s) => number::from_text(text::trim(s)),
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    (v.is_finite() && v >= 1.0).then(|| number::to_string(v.floor().min(f64::from(ROOM_COUNT_TOP))))
}

/// The salary facet's range of a category.
fn salary_range_for(category_slug: &str) -> Option<&'static RangeMeta> {
    facet_refs(category_slug, None)
        .into_iter()
        .filter(|f| f.kind.as_deref() == Some("range"))
        .filter_map(|f| f.range.as_ref())
        .find(|r| r.column == RangeColumn::SalaryM)
}

/// A job's salary (whole millions a month) read from a dong amount; rounded down, held inside the category's range.
#[must_use]
pub fn salary_m_from_price(price: &Value, category_slug: &str) -> Option<f64> {
    let n = match price {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !text::trim(s).is_empty() => number::from_text(s),
        _ => return None,
    };
    if !n.is_finite() || n < 1_000_000.0 {
        return None;
    }
    let m = (n / 1_000_000.0).floor();
    Some(salary_range_for(category_slug).map_or(m, |r| m.max(r.min).min(r.max)))
}

/// The stored price of a salary-paid listing, 0 when no salary is stated.
#[must_use]
pub fn salary_price_for(salary_m: Option<f64>) -> f64 {
    match salary_m {
        Some(m) if m.is_finite() && m > 0.0 => number::round(m) * 1_000_000.0,
        _ => 0.0,
    }
}

/// Whether this view is charged by the `priceBasis` facet.
#[must_use]
pub fn service_price_basis_applies(category_slug: &str, subcategory_slug: Option<&str>) -> bool {
    facet_refs(category_slug, subcategory_slug)
        .iter()
        .any(|f| f.key == "priceBasis")
}

/// The basis the attributes state.
#[must_use]
pub fn service_price_basis_of(attributes: &Value) -> Option<ServicePriceBasis> {
    match attribute_bag(attributes)?.get("priceBasis")?.as_str()? {
        "hourly" => Some(ServicePriceBasis::Hourly),
        "one-time" => Some(ServicePriceBasis::OneTime),
        _ => None,
    }
}

/// The basis a stored unit says.
#[must_use]
pub fn service_price_basis_of_unit(price_unit: Option<&str>) -> ServicePriceBasis {
    if price_unit == Some("VND/hour") {
        ServicePriceBasis::Hourly
    } else {
        ServicePriceBasis::OneTime
    }
}

/// A job has no condition.
#[must_use]
pub fn stores_condition(category_slug: Option<&str>) -> bool {
    category_slug != Some("jobs")
}

/// The `FREE_TEXT_ATTRIBUTES` a placement carries: all on a book shelf, none elsewhere.
#[must_use]
pub fn free_text_attributes_for(
    category_slug: &str,
    subcategory_slug: Option<&str>,
) -> &'static [&'static str] {
    let shelf = subcategory_slug.is_some_and(|s| BOOK_SUBCATEGORIES.contains(&s));
    if category_slug == "books-stationery" && shelf {
        &FREE_TEXT_ATTRIBUTES
    } else {
        &[]
    }
}

#[must_use]
pub fn subcategories_for(category_slug: &str) -> &'static [SubcatDef] {
    category(category_slug).map_or(&[], |c| &c.subcategories)
}

/// A keyword's pattern and its length in UTF-16 units.
struct Keyword {
    pattern: Option<Regex>,
    length: usize,
}

/// NFC, lower case, marks kept.
fn keyword_text(s: &str) -> String {
    text::to_lower_case(&text::nfc(s))
}

/// The source of a keyword's expression (flag `u`), and the keyword's length.
fn keyword_source(keyword: &str) -> (String, usize) {
    let k = keyword_text(keyword);
    let k = text::trim(&k);
    let mut body = String::new();
    for (i, word) in k
        .split(text::is_space)
        .filter(|w| !w.is_empty())
        .enumerate()
    {
        if i > 0 {
            body.push_str(r"\s+");
        }
        for c in word.chars() {
            if ".*+?^${}()|[]\\".contains(c) {
                body.push('\\');
            }
            body.push(c);
        }
    }
    let length = text::utf16_len(k);
    let latin_end = k.ends_with(|c: char| c.is_ascii_lowercase());
    let plural = if length >= 3 && latin_end {
        "(?:e?s)?"
    } else {
        ""
    };
    let source = format!(r"(?:^|[^\p{{L}}\p{{M}}]){body}{plural}(?![\p{{L}}\p{{M}}])");
    (source, length)
}

/// One pattern for each keyword of the taxonomy. A test compiles them all.
static KEYWORDS: LazyLock<HashMap<&'static str, Keyword>> = LazyLock::new(|| {
    TAXONOMY
        .iter()
        .flat_map(|c| &c.subcategories)
        .flat_map(|s| &s.keywords)
        .map(|k| {
            let (source, length) = keyword_source(k);
            let pattern = Regex::with_flags(&source, "u")
                .inspect_err(|error| tracing::error!(%error, "a keyword of taxonomy.json"))
                .ok();
            (k.as_str(), Keyword { pattern, length })
        })
        .collect()
});

/// The length of the longest of `keywords` that `hay` (already `keyword_text`) holds as whole words; 0 for none.
fn longest_keyword_in(keywords: &[String], hay: &str) -> usize {
    let mut best = 0;
    for k in keywords {
        let Some(keyword) = KEYWORDS.get(k.as_str()) else {
            continue;
        };
        let found = |pattern: &Regex| pattern.find(hay).is_some();
        if keyword.length > best && keyword.pattern.as_ref().is_some_and(found) {
            best = keyword.length;
        }
    }
    best
}

/// The best subcategory for a free text by its longest matching keyword; a tie keeps the earlier one.
#[must_use]
pub fn suggest_subcategory(category_slug: &str, text_in: &str) -> Option<&'static str> {
    let hay = keyword_text(text_in);
    if text::trim(&hay).is_empty() {
        return None;
    }
    let mut best: Option<(&'static str, usize)> = None;
    for s in subcategories_for(category_slug) {
        let length = longest_keyword_in(&s.keywords, &hay);
        if length > best.map_or(0, |b| b.1) {
            best = Some((&s.slug, length));
        }
    }
    best.map(|b| b.0)
}

/// Whether one subcategory's own keywords match the text.
#[must_use]
pub fn subcategory_matches_text(category_slug: &str, subcategory_slug: &str, text: &str) -> bool {
    let sub = subcategories_for(category_slug)
        .iter()
        .find(|s| s.slug == subcategory_slug);
    sub.is_some_and(|s| longest_keyword_in(&s.keywords, &keyword_text(text)) > 0)
}

/// Whether a buyer may send an offer.
#[must_use]
pub fn takes_offers(negotiable: bool, listing_type: Option<&str>) -> bool {
    negotiable && !offerless_type(listing_type)
}

#[must_use]
pub fn types_for(category_slug: &str) -> Vec<ListingType> {
    category(category_slug).map_or_else(|| vec![ListingType::Sell], |c| c.types.clone())
}

fn stringify_bag(bag: &IndexMap<String, Value>) -> Option<String> {
    if bag.is_empty() {
        return None;
    }
    // A map of JSON values always writes.
    json::stringify(bag).ok()
}

/// The attributes JSON with `priceBasis` set, or removed for `None`; the same text when it already says so, `None` when
/// nothing is left. `json` is the stored text, `Null`, or a client's object.
#[must_use]
pub fn with_price_basis(json: &Value, basis: Option<ServicePriceBasis>) -> Option<String> {
    let mut bag = attribute_bag(json).unwrap_or_default();
    let same = match (bag.get("priceBasis"), basis) {
        (None | Some(Value::Null), None) => true,
        (Some(Value::String(had)), Some(basis)) => had == basis.as_str(),
        _ => false,
    };
    if same {
        return match json {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            other => json::stringify(&json::as_javascript(other.clone())).ok(),
        };
    }
    match basis {
        // A key that is there keeps its place, a new one goes to the end.
        Some(basis) => {
            bag.insert("priceBasis".to_owned(), Value::from(basis.as_str()));
        }
        None => {
            bag.shift_remove("priceBasis");
        }
    }
    stringify_bag(&bag)
}

/// The attributes JSON without a `priceBasis` this view does not ask: the same text when nothing is dropped.
#[must_use]
pub fn without_inapplicable_price_basis(
    json: Option<&str>,
    category_slug: &str,
    subcategory_slug: Option<&str>,
) -> Option<String> {
    let unchanged = || json.map(str::to_owned);
    let Some(mut bag) = json.and_then(|s| attribute_bag(&Value::from(s))) else {
        return unchanged();
    };
    if !bag.contains_key("priceBasis")
        || service_price_basis_applies(category_slug, subcategory_slug)
    {
        return unchanged();
    }
    bag.shift_remove("priceBasis");
    stringify_bag(&bag)
}

#[cfg(test)]
#[path = "taxonomy_tests.rs"]
mod tests;
