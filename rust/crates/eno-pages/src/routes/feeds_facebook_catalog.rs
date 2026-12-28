//! `src/app/api/feeds/facebook-catalog/route.ts`; unit `area:feeds#1`, note `area-feeds-1.md`.
//!
//! It keeps the affiliate rows that the Google feed leaves out: Meta's catalogue takes a page that sends the buyer on.
#![warn(clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::Arc};

use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderMap, Uri},
    response::Response,
};
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_listings::{
    product_feed::{FeedStock, feed_stock, goods_feed_excluded, gpc_for, row_loop},
    serialize::{FeedRow, SerializedFeedListing},
};
use js_compat::{
    text::{to_lower_case, utf16_truncate},
    value::join,
};

use crate::{
    chatgpt_feed_body::{Excluded, FeedError, FeedSettings, FeedState, Goods, tally},
    feed_csv::escape_csv,
    routes::feeds_google_shopping::{
        base_description, base_title, brand_of, condition_of, exclude_mock, failed, first_image,
        listing, mock, place, price_of, read, refused, send,
    },
};

const HEADERS: &str = "id,title,description,availability,condition,price,link,image_link,brand,google_product_category,product_type,additional_image_link\n";

pub fn routes() -> Router<Cx> {
    router(FeedSettings::from_env())
}

pub(crate) fn router(settings: FeedSettings) -> Router<Cx> {
    Router::new()
        .route("/api/feeds/facebook-catalog", only_get(get))
        .layer(Extension(settings))
}

fn row(
    l: &SerializedFeedListing,
    brands: &HashMap<String, String>,
    host: &str,
) -> Result<String, FeedError> {
    let base = base_title(l);
    let brand = brand_of(brands, l).filter(|b| !b.is_empty());
    let title = match brand {
        Some(brand) if !to_lower_case(base).contains(&to_lower_case(brand)) => {
            format!("{brand} {base}")
        }
        _ => base.to_owned(),
    };
    let link = format!(
        "{host}/listings/{}?utm_source=facebook&utm_medium=catalog",
        l.id
    );
    let image = first_image(&l.images, host)?;
    // One cell, a comma-separated list.
    let more = join(l.images.iter().skip(1).take(10), ",");
    let gpc = gpc_for(&l.category_slug, l.subcategory_slug.as_deref());
    let stock = match feed_stock(&l.status) {
        FeedStock::InStock => "in stock",
        FeedStock::OutOfStock => "out of stock",
    };
    let cells = [
        escape_csv(&l.id),
        escape_csv(&utf16_truncate(&title, 150)),
        escape_csv(&base_description(l, 400)),
        stock.to_owned(),
        condition_of(l.condition.as_deref()).to_owned(),
        escape_csv(&price_of(l)),
        escape_csv(&link),
        escape_csv(&image),
        escape_csv(brand.unwrap_or("eno.vn")),
        escape_csv(gpc.unwrap_or_default()),
        escape_csv(&l.category_name),
        escape_csv(&more),
    ];
    Ok(cells.join(","))
}

fn document(
    rows: Vec<FeedRow>,
    brands: &HashMap<String, String>,
    host: &str,
    exclude_mock: bool,
) -> Result<(String, Excluded), FeedError> {
    let mut csv = HEADERS.to_owned();
    let mut excluded = Excluded::new();
    for stored in rows {
        let l = listing(stored)?;
        if exclude_mock && mock(&l.images) {
            continue;
        }
        if let Some(reason) = goods_feed_excluded(&[Some(base_title(&l))]) {
            *excluded.entry(reason).or_insert(0) += 1;
            continue;
        }
        csv.push_str(&row(&l, brands, host)?);
        csv.push('\n');
    }
    Ok((csv, excluded))
}

async fn build(st: &FeedState, exclude_mock: bool) -> Result<Response, FeedError> {
    let _place = place().await;
    let (rows, brands) = read(st, Goods::Meta).await?;
    let eligible = rows.len();
    let host = Arc::clone(&st.host);
    let made = row_loop(move || document(rows, &brands, &host, exclude_mock));
    let (csv, excluded) = made.await??;
    let excluded = tally("facebook-catalog", &excluded, eligible);
    Ok(send(
        "text/csv; charset=utf-8",
        Some("attachment; filename=facebook_catalog.csv"),
        &excluded,
        csv,
    ))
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
        Err(error) => failed("Facebook Catalog feed", &error),
    }
}
