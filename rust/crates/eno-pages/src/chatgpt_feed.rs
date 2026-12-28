//! `src/lib/chatgpt-feed.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. One listing as a line of OpenAI's product feed, or the
//! reason it is withheld.
//!
//! Where TypeScript throws (a picture that is not text, which its caller counts as `row_error`), this answers `row_error` itself.
//! A title cut inside an emoji ends in U+FFFD where JavaScript writes the escape of half a pair (accepted, `reports/pilot.md` 8).
#![warn(clippy::all, clippy::todo)]

use eno_base::{
    partner_return_policies::partner_return_policy, strip_md::plain_snippet, taxonomy::TAXONOMY,
};
use eno_listings::{
    product_feed::{AttrSource, feed_identifiers, goods_feed_excluded, is_mock_images},
    serialize::SerializedFeedListing,
};
use js_compat::{
    number,
    text::{is_space, to_lower_case, utf16_truncate},
};
use serde::Serialize;
use serde_json::Value;

use crate::chatgpt_feed_body::ChatgptCtx;

const TITLE_MAX: usize = 150;
const DESCRIPTION_MAX: usize = 5000;

/// `ChatgptFeedRow`: the listing as the feeds read it, and its shop.
#[derive(Clone, Debug)]
pub struct ChatgptRow {
    pub listing: SerializedFeedListing,
    pub seller_id: String,
    pub seller_name: String,
}

/// The fields in the order `JSON.stringify` wrote them.
#[derive(Clone, Debug, Serialize)]
pub struct ChatgptItem {
    pub item_id: String,
    pub title: String,
    pub description: String,
    pub url: String,
    pub brand: String,
    pub seller_name: String,
    pub seller_url: String,
    pub image_url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_image_urls: Vec<String>,
    pub availability: &'static str,
    pub price: String,
    pub condition: &'static str,
    pub product_category: String,
    pub target_countries: [&'static str; 1],
    pub store_country: &'static str,
    pub is_eligible_search: bool,
    pub is_eligible_checkout: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gtin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mpn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_policy: Option<String>,
}

/// `(s ?? '').replace(/\s+/g, ' ').trim()`.
fn clean(s: &str) -> String {
    let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// `/^https?:\/\//i`, then a path of the site's own; anything else is no picture.
fn absolute(host: &str, url: &str) -> String {
    let starts = |scheme: &str| {
        url.get(..scheme.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
    };
    if starts("http://") || starts("https://") {
        url.to_owned()
    } else if url.starts_with('/') {
        format!("{host}{url}")
    } else {
        String::new()
    }
}

/// "Electronics > Phones": the category and, when the row has one the taxonomy knows, its subcategory's name.
fn category_path(row: &SerializedFeedListing) -> String {
    let sub = row
        .subcategory_slug
        .as_deref()
        .filter(|slug| !slug.is_empty())
        .and_then(|slug| {
            let category = TAXONOMY.iter().find(|c| c.slug == row.category_slug)?;
            category.subcategories.iter().find(|s| s.slug == slug)
        });
    match sub {
        Some(sub) => format!("{} > {}", row.category_name, sub.name),
        None => row.category_name.clone(),
    }
}

/// Only a plain "new" is new: "như mới" and "mới 99%" are the usual words for used goods.
fn condition_of(condition: Option<&str>) -> &'static str {
    let cond = to_lower_case(&clean(condition.unwrap_or_default()));
    let new = ["new", "brand new", "mới", "mới 100%", "hàng mới"];
    if new.contains(&cond.as_str()) {
        "new"
    } else if cond.contains("refurb") || cond.contains("tân trang") {
        "refurbished"
    } else {
        "used"
    }
}

/// The pictures if all of them are text, which is all the site stores.
pub(crate) fn texts(images: &[Value]) -> Option<Vec<String>> {
    images
        .iter()
        .map(|image| image.as_str().map(str::to_owned))
        .collect()
}

/// `description || title`, plain and on one line.
fn plain(text: &str) -> String {
    clean(&plain_snippet(text))
}

/// # Errors
/// The reason the row is withheld: a banned class, `no_price`, `not_vnd`, `mock_images`, `no_image` or `row_error`.
pub fn chatgpt_feed_item(
    row: &ChatgptRow,
    ctx: &ChatgptCtx<'_>,
) -> Result<ChatgptItem, &'static str> {
    let l = &row.listing;
    let title_vi = clean(l.title_vi.as_deref().unwrap_or_default());
    let title_en = clean(&l.title);
    let title0 = if title_en.is_empty() {
        title_vi.clone()
    } else {
        title_en.clone()
    };
    // Both titles: either may carry a banned term.
    if let Some(refused) = goods_feed_excluded(&[Some(&title_vi), Some(&title_en)]) {
        return Err(refused);
    }
    if l.price.is_nan() || l.price <= 0.0 {
        return Err("no_price");
    }
    let currency = l.currency.as_str();
    if !currency.is_empty() && currency != "₫" && currency.to_uppercase() != "VND" {
        return Err("not_vnd");
    }
    let stored = texts(&l.images);
    if ctx.exclude_mock && stored.as_deref().is_some_and(is_mock_images) {
        return Err("mock_images");
    }
    let mut images = stored
        .ok_or("row_error")?
        .iter()
        .map(|url| absolute(ctx.host, url))
        .filter(|url| !url.is_empty())
        .collect::<Vec<_>>()
        .into_iter();
    let image_url = images.next().ok_or("no_image")?;

    let lower = to_lower_case(&title0);
    let lead = |s: Option<&str>| {
        s.filter(|s| !s.is_empty() && !lower.contains(&to_lower_case(s)))
            .map(str::to_owned)
    };
    let title = [
        lead(ctx.brand_name),
        lead(l.model.as_deref()),
        Some(title0.clone()).filter(|t| !t.is_empty()),
    ];
    let title = title.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let title = utf16_truncate(&title, TITLE_MAX);
    let mut description = plain(&l.description);
    if description.is_empty() {
        description = plain(l.description_vi.as_deref().unwrap_or_default());
    }
    if description.is_empty() {
        description.clone_from(&title);
    }
    let ident = feed_identifiers(
        l.attributes.as_deref().map(AttrSource::Text),
        l.brand_slug.as_deref(),
    );
    let seller_name = clean(&row.seller_name);
    let brand = ctx.brand_name.filter(|name| !name.is_empty());
    let policy = partner_return_policy(Some(&row.seller_id));

    Ok(ChatgptItem {
        item_id: l.id.clone(),
        description: utf16_truncate(&description, DESCRIPTION_MAX),
        title,
        url: format!(
            "{}/listings/{}?utm_source=chatgpt&utm_medium=shopping",
            ctx.host, l.id
        ),
        brand: brand.unwrap_or("Unbranded").to_owned(),
        seller_name: if seller_name.is_empty() {
            "eno.vn seller".to_owned()
        } else {
            seller_name
        },
        seller_url: format!("{}/sellers/{}", ctx.host, row.seller_id),
        image_url,
        additional_image_urls: images.take(10).collect(),
        availability: "in_stock",
        price: format!("{} VND", number::to_string(number::round(l.price))),
        condition: condition_of(l.condition.as_deref()),
        product_category: category_path(l),
        target_countries: ["VN"],
        store_country: "VN",
        is_eligible_search: true,
        is_eligible_checkout: false,
        gtin: ident.gtin.filter(|v| !v.is_empty()),
        mpn: ident.mpn.filter(|v| !v.is_empty()),
        return_policy: policy.map(|p| p.url.clone()),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "chatgpt_feed_tests.rs"]
mod tests;
