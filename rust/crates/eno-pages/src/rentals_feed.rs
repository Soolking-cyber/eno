//! `src/lib/rentals-feed.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. The apartment-rentals catalogue of Meta: one flat as a
//! row, or the reason it is withheld.
//!
//! A catalogue of its own, never a wider goods feed. Every dropped row is counted under its reason.
#![warn(clippy::all, clippy::todo)]

use eno_base::{
    city_short::is_hcmc,
    district_canonical::{label, unaccent},
    image_mark_url::overlay_mark_from_url,
    listing_image::is_listing_image_url,
    strip_md::{plain_snippet_within, strip_markdown},
    vnd::{MoneyLocale, format_money_full},
};
use eno_imports::vehicle_rental_listing::redact_contact;
use eno_listings::{
    product_feed::{FeedStock, feed_excluded, feed_stock},
    rent_index::{
        MAX_AREA_M2, MAX_MONTHLY_VND, MAX_VND_PER_M2, MIN_AREA_M2, MIN_MONTHLY_VND, MIN_VND_PER_M2,
        assign_district, bedroom_count, is_monthly_rent,
    },
};
use js_compat::{
    number,
    text::{is_space, to_lower_case, utf16_truncate},
};
use serde_json::Value;

/// `SerializedRentalFeedListing`: the columns of the query with the pictures read.
pub use eno_listings::serialize::SerializedRentalFeedListing as RentalRow;

use crate::feed_csv::escape_csv;

pub const RENTAL_FEED_HEADERS: [&str; 16] = [
    "id",
    "title",
    "description",
    "availability",
    "condition",
    "price",
    "link",
    "image_link",
    "brand",
    "product_type",
    "additional_image_link",
    "custom_label_0",
    "custom_label_1",
    "custom_label_2",
    "custom_label_3",
    "custom_label_4",
];

/// On the shorter edge, where the file name records the size.
const MIN_IMAGE_EDGE: u32 = 500;
const MAX_EXTRA_IMAGES: usize = 10;
const DESCRIPTION_MAX: usize = 1000;
const TITLE_MAX: usize = 150;
/// The place is clipped so that the rent always survives in the title.
const PLACE_MAX: usize = 60;

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// At most `max` UTF-16 units, never half an emoji.
fn cut(s: &str, max: usize) -> String {
    if units(s) <= max {
        return s.to_owned();
    }
    let split = s
        .encode_utf16()
        .nth(max.saturating_sub(1))
        .is_some_and(|unit| (0xD800..=0xDBFF).contains(&unit));
    utf16_truncate(s, if split { max.saturating_sub(1) } else { max })
}

/// Cut at the last word boundary before `max`, with an ellipsis.
fn clip(s: &str, max: usize) -> String {
    if units(s) <= max {
        return s.to_owned();
    }
    let head = cut(s, max - 1);
    let kept = head
        .rfind(' ')
        .and_then(|at| head.get(..at))
        // `at > max / 2`, in UTF-16 units.
        .filter(|before| units(before) * 2 > max)
        .unwrap_or(&head);
    let kept = kept.trim_end_matches(|c| is_space(c) || c == ',' || c == '·');
    format!("{kept}…")
}

/// The pictures a row may carry: our own storage only, none that is known to be too small, each once.
fn feed_images<'a>(images: &'a [String], storage: &str) -> Vec<&'a str> {
    let mut kept: Vec<&str> = Vec::new();
    for url in images {
        if !is_listing_image_url(&Value::String(url.clone()), storage) {
            continue;
        }
        let size = overlay_mark_from_url(Some(url), storage);
        if size.is_some_and(|size| size.width.min(size.height) < MIN_IMAGE_EDGE) {
            continue;
        }
        if !kept.contains(&url.as_str()) {
            kept.push(url);
        }
    }
    kept
}

/// The city without diacritics, dots or a leading "TP". (`NFC` before `unaccent`, which decomposes, changes nothing.)
fn fold_city(s: &str) -> String {
    let lower = to_lower_case(&unaccent(s)).replace(['.', ','], " ");
    let words: Vec<&str> = lower
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let folded = words.join(" ");
    let bare = folded
        .strip_prefix("thanh pho ")
        .or_else(|| folded.strip_prefix("tp "));
    bare.map(str::to_owned).unwrap_or(folded)
}

/// `custom_label_1`.
fn city_label(city: &str) -> &'static str {
    if is_hcmc(Some(city)) {
        return "hcmc";
    }
    match fold_city(city).as_str() {
        "ha noi" | "hanoi" => "hanoi",
        "da nang" | "danang" => "danang",
        _ => "other",
    }
}

/// `.replace(/\s*\([^)]*\)\s*$/, '')`: the neighbourhood in brackets at the end.
fn without_brackets(s: &str) -> &str {
    let Some(inside) = s.trim_end_matches(is_space).strip_suffix(')') else {
        return s;
    };
    // The first "(" with no ")" between it and the last one.
    let from = inside.rfind(')').map_or(0, |at| at + 1);
    let open = inside
        .get(from..)
        .and_then(|rest| rest.find('('))
        .map(|at| from + at);
    match open.and_then(|at| s.get(..at)) {
        Some(before) => before.trim_end_matches(is_space),
        None => s,
    }
}

/// The place a card names, in English.
fn place_label(city: &str, district: Option<&str>) -> Option<String> {
    let area = city_label(city);
    if area == "hcmc"
        && let Some(slug) = assign_district(district)
    {
        // An empty name is left out by the caller, as `filter(Boolean)` did.
        return Some(without_brackets(&label(slug, None).en).to_owned());
    }
    let plain = |s: &str| {
        let s = s.trim_matches(is_space);
        if s.is_empty() {
            String::new()
        } else {
            unaccent(s)
        }
    };
    let district = plain(district.unwrap_or_default());
    let city = match area {
        "hcmc" => "Ho Chi Minh City".to_owned(),
        "hanoi" => "Hanoi".to_owned(),
        "danang" => "Da Nang".to_owned(),
        _ => plain(city),
    };
    let parts: Vec<String> = [district, city]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    Some(parts.join(", ")).filter(|place| !place.is_empty())
}

/// `custom_label_3`, lower bounds inclusive.
fn price_band(price: f64) -> &'static str {
    if price < 10_000_000.0 {
        "lt10m"
    } else if price < 20_000_000.0 {
        "10-20m"
    } else if price < 40_000_000.0 {
        "20-40m"
    } else {
        "40m-plus"
    }
}

/// `custom_label_4`: the importer a row came from, else `eno`.
fn source_label(seller_id: &str) -> &'static str {
    match seller_id {
        "bds-vn-import-seller-0001" => "batdongsan",
        "cmub0wead0000zrq418bqq27m" => "rever",
        "nhatot-import-seller-0001" => "nhatot",
        "muaban-net-import-seller-0001" => "muaban",
        "honeycomb-import-seller-0001" => "honeycomb",
        _ => "eno",
    }
}

/// A stored area that reads as a floor area, by the rent index's own rule.
fn floor_area(area_m2: Option<f64>, price: f64) -> Option<f64> {
    let area = area_m2
        .filter(|a| a.is_finite() && (MIN_AREA_M2 as f64..=MAX_AREA_M2 as f64).contains(a))?;
    let per_m2 = price / area;
    (MIN_VND_PER_M2 as f64..=MAX_VND_PER_M2 as f64)
        .contains(&per_m2)
        .then_some(area)
}

fn unit_name(bedrooms: Option<f64>) -> String {
    match bedrooms {
        None => "Apartment".to_owned(),
        Some(0.0) => "Studio".to_owned(),
        Some(n) => format!("{}BR apartment", number::to_string(n)),
    }
}

fn product_type(bedrooms: Option<f64>) -> String {
    let base = "Rentals > Apartment";
    match bedrooms {
        None => base.to_owned(),
        Some(0.0) => format!("{base} > Studio"),
        Some(n) if n >= 6.0 => format!("{base} > 6+ bedrooms"),
        Some(1.0) => format!("{base} > 1 bedroom"),
        Some(n) => format!("{base} > {} bedrooms", number::to_string(n)),
    }
}

fn money(price: f64) -> String {
    format_money_full(price, "₫", MoneyLocale::En)
}

/// "2BR apartment for rent · District 7 · 70 m² · 15,000,000 đ/month". Composed, not the stored title.
fn rental_title(l: &RentalRow, price: f64) -> String {
    let area = floor_area(l.area_m2, price);
    let place = place_label(&l.city, l.district.as_deref());
    let parts = [
        Some(format!(
            "{} for rent",
            unit_name(bedroom_count(l.attributes.as_deref()))
        )),
        place.map(|place| clip(&place, PLACE_MAX)),
        area.map(|area| format!("{} m²", number::to_string(number::round(area)))),
        Some(format!("{}/month", money(price))),
    ];
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    cut(&parts.join(" · "), TITLE_MAX)
}

/// The rent, the stored title, the description. Contacts are taken out after the markdown, which could split a number.
fn rental_description(l: &RentalRow, price: f64) -> String {
    let named = redact_contact(&strip_markdown(&l.title));
    let named: Vec<&str> = named
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let named = named.join(" ");
    // As much as the cut below keeps, and the title, which it is compared with.
    let body = redact_contact(&strip_markdown(&l.description));
    let body = plain_snippet_within(&body, DESCRIPTION_MAX + units(&named));
    let lead = if named.is_empty() || body.starts_with(&named) {
        String::new()
    } else if named.ends_with(['.', '!', '?']) {
        named
    } else {
        format!("{named}.")
    };
    let parts = [format!("Monthly rent: {}.", money(price)), lead, body];
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    cut(&parts.join(" "), DESCRIPTION_MAX)
}

fn rental_link(host: &str, id: &str) -> String {
    let host = host.trim_end_matches('/');
    format!("{host}/listings/{id}?utm_source=facebook&utm_medium=catalog&utm_campaign=rentals")
}

/// Checked in this order, so each row is counted once, under the first rule it fails.
///
/// # Errors
/// `currency`, `not_monthly`, `price_band`, `no_image`, or a reason of the feeds' banned list.
pub fn rental_feed_row(
    l: &RentalRow,
    host: &str,
    storage: &str,
    site_name: &str,
) -> Result<[String; 16], &'static str> {
    if l.currency != "₫" {
        return Err("currency");
    }
    if !is_monthly_rent(Some(&l.price_unit), &l.seller_id) {
        return Err("not_monthly");
    }
    let price = l.price;
    if !price.is_finite() || price < MIN_MONTHLY_VND as f64 || price > MAX_MONTHLY_VND as f64 {
        return Err("price_band");
    }
    let title_vi = l.title_vi.as_deref().filter(|t| !t.is_empty());
    if let Some(reason) = feed_excluded(&l.title).or_else(|| title_vi.and_then(feed_excluded)) {
        return Err(reason);
    }
    let images = feed_images(&l.images, storage);
    let (first, more) = images.split_first().ok_or("no_image")?;
    let more: Vec<&str> = more.iter().take(MAX_EXTRA_IMAGES).copied().collect();

    let city = city_label(&l.city);
    let district = if city == "hcmc" {
        escape_csv(assign_district(l.district.as_deref()).unwrap_or_default())
    } else {
        String::new()
    };
    let stock = match feed_stock(&l.status) {
        FeedStock::InStock => "in stock",
        FeedStock::OutOfStock => "out of stock",
    };
    Ok([
        escape_csv(&l.id),
        escape_csv(&rental_title(l, price)),
        escape_csv(&rental_description(l, price)),
        stock.to_owned(),
        // Required for a product; "used" claims nothing about the building.
        "used".to_owned(),
        escape_csv(&format!("{} VND", number::to_string(number::round(price)))),
        escape_csv(&rental_link(host, &l.id)),
        escape_csv(first),
        site_name.to_owned(),
        escape_csv(&product_type(bedroom_count(l.attributes.as_deref()))),
        escape_csv(&more.join(",")),
        escape_csv(l.subcategory_slug.as_deref().unwrap_or_default()),
        city.to_owned(),
        district,
        price_band(price).to_owned(),
        source_label(&l.seller_id).to_owned(),
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "rentals_feed_tests.rs"]
mod tests;
