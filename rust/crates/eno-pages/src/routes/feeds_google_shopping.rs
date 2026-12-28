//! `src/app/api/feeds/google-shopping/route.ts`; unit `area:feeds#1`, note `area-feeds-1.md`.
//!
//! No affiliate rows and none of the shops with a Buy button: Merchant Center wants the sale to end on the site itself.
#![warn(clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::Arc};

use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::{edition::Edition, strip_md::plain_snippet_within};
use eno_core::cx::Cx;
use eno_guard::{JSON_CONTENT_TYPE, only_get};
use eno_listings::{
    product_feed::{
        AttrSource, FeedCreds, FeedStock, feed_apparel, feed_auth_error, feed_cache_headers,
        feed_identifiers, feed_stock, goods_feed_excluded, gpc_for, is_apparel, is_mock_images,
        row_loop,
    },
    serialize::{FeedRow, SerializedFeedListing, serialize_feed_listing},
};
use js_compat::{
    number,
    text::{to_lower_case, utf16_truncate},
    value::truthy,
};
use serde_json::Value;
use sqlx::{FromRow, postgres::PgRow};
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::{
    chatgpt_feed::texts,
    chatgpt_feed_body::{
        Excluded, FeedError, FeedSettings, FeedState, Goods, brand_names, goods_rows, tally,
    },
    routes::feeds_chatgpt::query,
};

pub fn routes() -> Router<Cx> {
    router(FeedSettings::from_env())
}

pub(crate) fn router(settings: FeedSettings) -> Router<Cx> {
    Router::new()
        .route("/api/feeds/google-shopping", only_get(get))
        .layer(Extension(settings))
}

/// `feedAuthError(req)`, with the two secrets as the settings have them.
pub(crate) fn refused(cx: &Cx, uri: &Uri, headers: &HeaderMap) -> Option<Response> {
    let creds = match (cx.config.get("FEED_USER"), cx.config.get("FEED_PASSWORD")) {
        (Some(user), Some(password)) => Some(FeedCreds {
            user: user.to_owned(),
            password: password.to_owned(),
        }),
        _ => None,
    };
    feed_auth_error(uri, headers, creds.as_ref())
}

/// A feed that could be made, with what was left out.
pub(crate) fn send(
    content_type: &'static str,
    file: Option<&'static str>,
    excluded: &str,
    body: String,
) -> Response {
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Some(file) = file {
        headers.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static(file));
    }
    // The reasons are our own words, so this never fails.
    if let Ok(excluded) = HeaderValue::from_str(excluded) {
        headers.insert("x-feed-excluded", excluded);
    }
    for (name, value) in feed_cache_headers() {
        headers.insert(name, value);
    }
    response
}

pub(crate) fn failed(feed: &'static str, error: &FeedError) -> Response {
    tracing::error!(%error, "Failed to generate {feed}:");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, JSON_CONTENT_TYPE)],
        r#"{"error":"Internal Server Error"}"#,
    )
        .into_response()
}

/// `?exclude_mock=1` or `CATALOG_EXCLUDE_MOCK=true`.
pub(crate) fn exclude_mock(cx: &Cx, uri: &Uri) -> bool {
    query(uri, "exclude_mock").as_deref() == Some("1")
        || cx.config.get("CATALOG_EXCLUDE_MOCK") == Some("true")
}

/// How many feeds are made at once. A feed holds its whole catalogue, so it takes its place before it reads.
static BUILDS: Semaphore = Semaphore::const_new(2);

/// A place to make a feed, given back when it is dropped. None only when the places are closed, which nothing here does.
pub(crate) async fn place() -> Option<SemaphorePermit<'static>> {
    BUILDS.acquire().await.ok()
}

/// The rows and brand names of a goods feed, each row serialized as it is reached.
pub(crate) async fn read(
    st: &FeedState,
    feed: Goods,
) -> Result<(Vec<FeedRow>, HashMap<String, String>), FeedError> {
    let rows: Vec<PgRow> = goods_rows(st, feed).await?;
    let rows = rows
        .iter()
        .map(FeedRow::from_row)
        .collect::<Result<Vec<FeedRow>, _>>()?;
    let brands = brand_names(st, rows.iter().map(|r| r.brand_slug.as_deref())).await?;
    Ok((rows, brands))
}

pub(crate) fn listing(row: FeedRow) -> Result<SerializedFeedListing, FeedError> {
    serialize_feed_listing(row).map_err(|_| FeedError::BadImages)
}

pub(crate) fn mock(images: &[Value]) -> bool {
    texts(images).is_some_and(|images| is_mock_images(&images))
}

/// `images[0] || placeholder`; what is there and is no text fails the feed, as the writers of TypeScript do.
pub(crate) fn first_image(images: &[Value], host: &str) -> Result<String, FeedError> {
    match images.first() {
        Some(Value::String(url)) if !url.is_empty() => Ok(url.clone()),
        other if truthy(other) => Err(FeedError::BadImages),
        _ => Ok(format!("{host}/placeholder.png")),
    }
}

/// The brand's name, when the row names a brand that has one.
pub(crate) fn brand_of<'a>(
    brands: &'a HashMap<String, String>,
    l: &SerializedFeedListing,
) -> Option<&'a str> {
    let slug = l.brand_slug.as_deref().filter(|slug| !slug.is_empty())?;
    brands.get(slug).map(String::as_str)
}

/// The Vietnamese title, which is what the buyers of this catalogue read.
pub(crate) fn base_title(l: &SerializedFeedListing) -> &str {
    l.title_vi
        .as_deref()
        .filter(|t| !t.is_empty())
        .unwrap_or(&l.title)
}

/// `max` UTF-16 units of `descriptionVi || description`, the same language as the title.
pub(crate) fn base_description(l: &SerializedFeedListing, max: usize) -> String {
    let text = l
        .description_vi
        .as_deref()
        .filter(|t| !t.is_empty())
        .unwrap_or(&l.description);
    utf16_truncate(&plain_snippet_within(text, max), max)
}

/// "new" exactly, or anything with "mới" in it; "refurb"; else used.
pub(crate) fn condition_of(condition: Option<&str>) -> &'static str {
    let lower = to_lower_case(condition.unwrap_or_default());
    if condition == Some("new") || lower.contains("mới") {
        "new"
    } else if lower.contains("refurb") {
        "refurbished"
    } else {
        "used"
    }
}

/// `5000000 VND`; every other stored currency, "VND" too, is printed as USD.
pub(crate) fn price_of(l: &SerializedFeedListing) -> String {
    let code = if l.currency == "₫" { "VND" } else { "USD" };
    format!("{} {code}", number::to_string(l.price))
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// An optional element; nothing for an empty value.
fn tag(xml: &mut String, name: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|v| !v.is_empty()) {
        element(xml, name, &escape_xml(value));
    }
}

/// `value` as it is to stand in the document.
fn element(xml: &mut String, name: &str, value: &str) {
    for part in ["      <g:", name, ">", value, "</g:", name, ">\n"] {
        xml.push_str(part);
    }
}

fn item(
    xml: &mut String,
    l: &SerializedFeedListing,
    brands: &HashMap<String, String>,
    host: &str,
) -> Result<(), FeedError> {
    let base = base_title(l);
    let lower = to_lower_case(base);
    let has = |s: &str| !s.is_empty() && lower.contains(&to_lower_case(s));
    let brand = brand_of(brands, l);
    let title = [
        brand.filter(|b| !b.is_empty() && !has(b)),
        l.model.as_deref().filter(|m| !m.is_empty() && !has(m)),
        Some(base).filter(|b| !b.is_empty()),
    ];
    let title = title.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let sub = l.subcategory_slug.as_deref();
    let attributes = || l.attributes.as_deref().map(AttrSource::Text);
    let ident = feed_identifiers(attributes(), l.brand_slug.as_deref());

    xml.push_str("    <item>\n");
    element(xml, "id", &escape_xml(&l.id));
    element(xml, "title", &escape_xml(&utf16_truncate(&title, 150)));
    element(xml, "description", &escape_xml(&base_description(l, 500)));
    let link = format!(
        "{host}/listings/{}?utm_source=google&utm_medium=shopping",
        l.id
    );
    element(xml, "link", &escape_xml(&link));
    element(
        xml,
        "image_link",
        &escape_xml(&first_image(&l.images, host)?),
    );
    for image in l.images.iter().skip(1).take(10) {
        let url = image.as_str().ok_or(FeedError::BadImages)?;
        element(xml, "additional_image_link", &escape_xml(url));
    }
    element(xml, "condition", condition_of(l.condition.as_deref()));
    element(xml, "price", &price_of(l));
    let stock = match feed_stock(&l.status) {
        FeedStock::InStock => "in_stock",
        FeedStock::OutOfStock => "out_of_stock",
    };
    element(xml, "availability", stock);
    element(xml, "product_type", &escape_xml(&l.category_name));
    tag(
        xml,
        "google_product_category",
        gpc_for(&l.category_slug, sub),
    );
    tag(xml, "brand", brand);
    tag(xml, "gtin", ident.gtin.as_deref());
    tag(xml, "mpn", ident.mpn.as_deref());
    if ident.identifier_exists {
        element(xml, "identifier_exists", "no");
    }
    if is_apparel(sub) {
        let apparel = feed_apparel(sub, attributes(), l.facet_tokens.as_deref());
        tag(xml, "color", apparel.color.as_deref());
        tag(xml, "size", apparel.size);
        tag(xml, "gender", apparel.gender);
        tag(xml, "age_group", Some(apparel.age_group));
    }
    xml.push_str("    </item>\n");
    Ok(())
}

/// The whole document and the tally.
fn document(
    rows: Vec<FeedRow>,
    brands: &HashMap<String, String>,
    host: &str,
    exclude_mock: bool,
) -> Result<(String, Excluded), FeedError> {
    // The host is not escaped here; TypeScript put it in as it was.
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:g="http://base.google.com/ns/1.0">
  <channel>
    <title>{}</title>
    <link>{host}</link>
    <description>Classifieds listings for expats. Moving sales, rentals, jobs and more.</description>
    <language>vi-vn</language>
"#,
        escape_xml(Edition::Marketplace.site_name())
    );
    let mut excluded = Excluded::new();
    for row in rows {
        let l = listing(row)?;
        if exclude_mock && mock(&l.images) {
            continue;
        }
        if let Some(reason) = goods_feed_excluded(&[Some(base_title(&l))]) {
            *excluded.entry(reason).or_insert(0) += 1;
            continue;
        }
        item(&mut xml, &l, brands, host)?;
    }
    xml.push_str("  </channel>\n</rss>");
    Ok((xml, excluded))
}

async fn build(st: &FeedState, exclude_mock: bool) -> Result<Response, FeedError> {
    let _place = place().await;
    let (rows, brands) = read(st, Goods::Google).await?;
    let eligible = rows.len();
    let host = Arc::clone(&st.host);
    let made = row_loop(move || document(rows, &brands, &host, exclude_mock));
    let (xml, excluded) = made.await??;
    let excluded = tally("google-shopping", &excluded, eligible);
    Ok(send("application/xml; charset=utf-8", None, &excluded, xml))
}

async fn get(
    State(cx): State<Cx>,
    Extension(settings): Extension<FeedSettings>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if let Some(refusal) = refused(&cx, &uri, &headers) {
        return refusal;
    }
    match build(&settings.state(&cx), exclude_mock(&cx, &uri)).await {
        Ok(response) => response,
        Err(error) => failed("Google Shopping feed", &error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "feeds_db_tests.rs"]
mod tests;

#[cfg(test)]
mod place_tests {
    use std::time::Duration;

    use super::place;

    #[tokio::test(start_paused = true)]
    async fn a_third_feed_waits_for_a_place() {
        let first = place().await;
        let _second = place().await;
        let third = tokio::time::timeout(Duration::from_secs(60), place()).await;
        assert!(third.is_err());
        drop(first);
        assert!(place().await.is_some());
    }
}
