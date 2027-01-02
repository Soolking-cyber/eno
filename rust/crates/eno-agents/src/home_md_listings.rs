//! `src/lib/home-md-listings.ts`: the markdown view of a filtered home address. Pure: the route does the rate limit, the feed
//! call and the clock.

#![warn(clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::district_query::district;
use eno_base::explorer_url::{apply_filter_params, is_seeded_feed, read_explorer_url};
use eno_base::rental_homes::{HOMES_ONLY_PARAM_KEY, HOMES_ONLY_PARAM_VALUE};
use eno_base::strip_md::strip_markdown;
use eno_base::taxonomy::is_postable_subcategory;
use eno_base::vn_areas::province_by_code;
use eno_imports::vehicle_rental_listing::redact_contact;
use js_compat::text::{to_lower_case, trim};
use js_compat::url::{Query, encode_component};
use js_compat::value::to_number;
use serde::Deserialize;
use serde_json::Value;

use crate::agent_search::{AgentListing, FREE_WAYS, listing_passage};

pub const HOME_MD_PAGE_SIZE: i64 = 20;
/// A page past this is answered as this one.
pub const HOME_MD_PAGE_MAX: i64 = 50;

/// Params of the request that are not the view's.
const NOT_THE_VIEW: [&str; 2] = ["lang", "page"];
/// `DISTRICTS_PROVINCE_CODE`: the province whose districts the picker lists.
const DISTRICTS_PROVINCE_CODE: &str = "79";

#[derive(Deserialize)]
struct Units {
    provinces: Vec<Province>,
}

#[derive(Deserialize)]
struct Province {
    code: String,
    /// `[code, name, nameEn]`.
    wards: Vec<(String, String, String)>,
}

static UNITS: LazyLock<Units> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/geo.json")).unwrap_or_else(|error| {
        tracing::error!(%error, "geo.json");
        Units {
            provinces: Vec::new(),
        }
    })
});

fn ward_name(province: &str, ward: &str) -> Option<&'static str> {
    let province = UNITS.provinces.iter().find(|p| p.code == province)?;
    let ward = province.wards.iter().find(|w| w.0 == ward)?;
    Some(ward.2.as_str()).filter(|name| !name.is_empty())
}

/// The 1-based page asked for.
#[must_use]
pub fn home_md_page(search: &Query) -> i64 {
    let asked = Value::String(search.get("page").unwrap_or("1").to_owned());
    let n = to_number(Some(&asked)).trunc();
    if n.is_finite() {
        // Within 1..=50, so the cast is exact.
        n.clamp(1.0, HOME_MD_PAGE_MAX as f64) as i64
    } else {
        1
    }
}

/// The `/api/listings` params the explorer sends for this home address, without paging; `None` for the unfiltered home.
#[must_use]
pub fn home_feed_params(search: &Query) -> Option<Query> {
    let s = read_explorer_url(search);
    if is_seeded_feed(&s) {
        return None;
    }
    let mut p = Query::default();
    let chosen = |value: &str| value != "all";
    if chosen(&s.subcategory) {
        p.set("subcategory", &s.subcategory);
    }
    if chosen(&s.brand) {
        p.set("brand", &s.brand);
        if !s.line.is_empty() {
            p.set("line", &s.line);
        }
        if chosen(&s.model) {
            p.set("model", &s.model);
            if chosen(&s.category) {
                p.set("category", &s.category);
            }
        } else if chosen(&s.category) {
            // A bare brand is soft on its category, unless a subcategory makes the category a filter.
            let name = if chosen(&s.subcategory) {
                "category"
            } else {
                "priorityCategory"
            };
            p.set(name, &s.category);
        }
    } else if chosen(&s.category) {
        p.set("category", &s.category);
    }
    let province = province_by_code(Some(s.province.as_str()));
    // An HCMC district does not survive another province.
    let elsewhere = province.is_some_and(|p| p.code != DISTRICTS_PROVINCE_CODE);
    let picked = if elsewhere && chosen(&s.district) && district(&s.district).is_some() {
        "all"
    } else {
        s.district.as_str()
    };
    if chosen(picked) {
        p.set("district", picked);
    }
    if let Some(province) = province {
        p.set("province", province.name_en);
        if !s.ward.is_empty()
            && let Some(ward) = ward_name(province.code, &s.ward)
        {
            p.set("ward", ward);
        }
    }
    if chosen(&s.condition) {
        p.set("condition", &s.condition);
    }
    if s.good_price {
        p.set("deal", "good");
    }
    if s.homes_only {
        p.set(HOMES_ONLY_PARAM_KEY, HOMES_ONLY_PARAM_VALUE);
    }
    if chosen(&s.listing_type) {
        p.set("type", &s.listing_type);
    }
    let words = trim(&s.query);
    if !words.is_empty() {
        p.set("q", words);
    }
    if s.loose_match && !words.is_empty() {
        p.set("match", "any");
    }
    p.set("sort", s.sort.as_str());
    if chosen(&s.price_range) {
        let mut ends = s.price_range.split('-');
        if let Some(min) = ends.next().filter(|v| !v.is_empty()) {
            p.set("priceMin", min);
        }
        if let Some(max) = ends.next().filter(|v| !v.is_empty()) {
            p.set("priceMax", max);
        }
    }
    apply_filter_params(&mut p, &s.custom_filters, &s.category, &s.subcategory);
    Some(p)
}

/// Teacher profiles are not listed to agents.
#[must_use]
pub fn is_teachers_view(params: &Query) -> bool {
    ["category", "priorityCategory"].iter().any(|name| {
        params
            .get(name)
            .is_some_and(|c| to_lower_case(trim(c)) == "teachers")
    })
}

/// The view's own address: the request's params without `lang` and `page`, then `page` when it is not the first.
#[must_use]
pub fn home_view_url(origin: &str, search: &Query, page: i64) -> String {
    let mut p = search.clone();
    for name in NOT_THE_VIEW {
        p.delete(name);
    }
    if page > 1 {
        p.set("page", &page.to_string());
    }
    let qs = p.to_string().replace('+', "%20");
    let mark = if qs.is_empty() { "" } else { "?" };
    format!("{origin}/{mark}{qs}")
}

#[must_use]
pub fn render_teachers_pointer(origin: &str, search: &Query) -> String {
    [
        "# eno.vn teacher profiles",
        "",
        &format!(
            "> Teacher profiles are people, not listings, so they are not listed here. See them in a browser: {}",
            home_view_url(origin, search, 1)
        ),
        "",
        "---",
        FREE_WAYS,
        "",
    ]
    .join("\n")
}

/// `typeof v === 'string' ? v : ''`.
fn text<'a>(card: &'a Value, name: &str) -> &'a str {
    card.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn category(card: &Value) -> &str {
    card.get("category")
        .and_then(|c| c.get("slug"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Seller text as the agent doors send it: no markdown, no contact details.
fn off_site(value: &str) -> String {
    let clean = redact_contact(&strip_markdown(value));
    let mut out = String::with_capacity(clean.len());
    let mut run = false;
    for c in clean.chars() {
        if c == ' ' || c == '\t' {
            if !run {
                out.push(' ');
            }
            run = true;
        } else {
            out.push(c);
            run = false;
        }
    }
    trim(&out).to_owned()
}

/// A withheld aisle's row is not served to agents.
#[must_use]
pub fn withheld_card(card: &Value) -> bool {
    let (category, sub) = (category(card), text(card, "subcategorySlug"));
    !category.is_empty() && !sub.is_empty() && !is_postable_subcategory(category, Some(sub), true)
}

fn filled<'a>(first: &'a str, second: &'a str) -> &'a str {
    if first.is_empty() { second } else { first }
}

/// One card of the feed, as the agent search's passage reads it.
#[must_use]
pub fn card_listing(card: &Value, origin: &str, vietnamese: bool) -> AgentListing {
    let title = if vietnamese {
        filled(text(card, "titleVi"), text(card, "title"))
    } else {
        text(card, "title")
    };
    let string = |s: &str| Some(Value::String(s.to_owned()));
    AgentListing {
        title: Some(Value::String(off_site(title))),
        url: Some(Value::String(format!(
            "{origin}/listings/{}",
            encode_component(text(card, "id"))
        ))),
        price: card.get("price").cloned(),
        price_unit: string(filled(text(card, "priceUnit"), "VND")),
        location: Some(Value::String({
            let location = off_site(text(card, "location"));
            if location.is_empty() {
                off_site(text(card, "district"))
            } else {
                location
            }
        })),
        city: Some(Value::String(off_site(text(card, "city")))),
        category: string(category(card)),
        subcategory: string(text(card, "subcategorySlug")),
        listing_type: string(text(card, "listingType")),
        sponsored: Some(Value::Bool(
            card.get("isSponsored") == Some(&Value::Bool(true)),
        )),
        posted_at: string(text(card, "postedAt")),
    }
}

/// What one page of a filtered home view holds.
pub struct HomeView<'a> {
    pub origin: &'a str,
    pub search: &'a Query,
    pub page: i64,
    pub total: i64,
    pub listings: &'a [AgentListing],
    /// Whether the feed has rows past this page.
    pub more: bool,
}

#[must_use]
pub fn render_home_listings(view: &HomeView<'_>) -> String {
    let HomeView {
        origin,
        search,
        page,
        total,
        listings,
        more,
    } = *view;
    let filters = search
        .iter()
        .filter(|(name, _)| !NOT_THE_VIEW.contains(name))
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join(", ");
    // `/[\r\n]+/g` to one space.
    let mut line = String::with_capacity(filters.len());
    let mut broken = false;
    for c in filters.chars() {
        if c == '\r' || c == '\n' {
            if !broken {
                line.push(' ');
            }
            broken = true;
        } else {
            line.push(c);
            broken = false;
        }
    }
    let from = (page - 1) * HOME_MD_PAGE_SIZE + 1;
    let mut out = vec![
        "# eno.vn listings for this view".to_owned(),
        String::new(),
        format!(
            "> The live listings on eno.vn that match these filters, as the page shows them in a browser: {line}."
        ),
        String::new(),
    ];
    if !listings.is_empty() {
        let plural = if total == 1 { "" } else { "s" };
        let count = i64::try_from(listings.len()).unwrap_or(HOME_MD_PAGE_SIZE);
        let shown = if from == 1 {
            format!("the first {count}")
        } else {
            format!("{from}–{}", from + count - 1)
        };
        out.push(format!("{total} live listing{plural} match; {shown}:"));
        out.push(String::new());
        out.extend(listings.iter().map(|l| listing_passage(l) + "\n"));
    } else if page > 1 && total > 0 {
        out.push(format!(
            "No more listings: all {total} matching listings are on the earlier pages."
        ));
        out.push(String::new());
    } else {
        out.push("No live listings on eno.vn match these filters right now.".to_owned());
        out.push(String::new());
    }
    if more && page < HOME_MD_PAGE_MAX {
        out.push(format!(
            "Next page: {}",
            home_view_url(origin, search, page + 1)
        ));
        out.push(String::new());
    }
    out.push(format!(
        "The same view in a browser: {}",
        home_view_url(origin, search, 1)
    ));
    out.extend([
        String::new(),
        "---".to_owned(),
        FREE_WAYS.to_owned(),
        String::new(),
    ]);
    out.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `[query, page, feedParams, teachers, pointerOrNull]` and `{cards, view}` rows, recorded from the TypeScript by
    /// `w/md-pages/oracle/home.ts`.
    const CASES: [&str; 2] = [
        include_str!("../tests/fixtures/md-pages-home.jsonl"),
        include_str!("../tests/fixtures/md-pages-home-views.jsonl"),
    ];

    #[test]
    fn as_typescript() {
        let (mut queries, mut views) = (0, 0);
        for line in CASES.iter().flat_map(|cases| cases.lines()) {
            let row: Value = serde_json::from_str(line).unwrap();
            let search = Query::parse(row["query"].as_str().unwrap());
            if let Some(cards) = row["cards"].as_array() {
                let listings: Vec<AgentListing> = cards
                    .iter()
                    .filter(|c| !withheld_card(c))
                    .map(|c| card_listing(c, "https://eno.vn", search.get("lang") == Some("vi")))
                    .collect();
                let got = render_home_listings(&HomeView {
                    origin: "https://eno.vn",
                    search: &search,
                    page: home_md_page(&search),
                    total: row["total"].as_i64().unwrap(),
                    listings: &listings,
                    more: row["more"].as_bool().unwrap(),
                });
                assert_eq!(got, row["view"].as_str().unwrap(), "{line}");
                views += 1;
                continue;
            }
            assert_eq!(
                home_md_page(&search),
                row["page"].as_i64().unwrap(),
                "{line}"
            );
            let params = home_feed_params(&search);
            let got = params.as_ref().map(ToString::to_string);
            assert_eq!(got.as_deref(), row["params"].as_str(), "{line}");
            if let Some(params) = &params {
                assert_eq!(
                    is_teachers_view(params),
                    row["teachers"].as_bool().unwrap(),
                    "{line}"
                );
                assert_eq!(
                    render_teachers_pointer("https://eno.vn", &search),
                    row["pointer"].as_str().unwrap(),
                    "{line}"
                );
            }
            queries += 1;
        }
        assert!(queries > 100 && views > 30, "{queries} {views}");
    }
}
