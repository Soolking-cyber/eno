//! `src/app/api/feeds/facebook-rentals/route.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. Flats to rent, in a catalogue of
//! their own.
#![warn(clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderMap, Uri},
    response::Response,
};
use eno_base::edition::Edition;
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_listings::{
    product_feed::row_loop,
    serialize::{RENTAL_FEED_COLUMNS, RentalFeedRow, serialize_rental_feed_listing},
};
use sqlx::{Postgres, QueryBuilder};

use crate::{
    chatgpt_feed_body::{Excluded, FeedError, FeedSettings, FeedState, push_scope, tally},
    rentals_feed::{RENTAL_FEED_HEADERS, rental_feed_row},
    routes::feeds_google_shopping::{failed, place, refused, send},
};

pub fn routes() -> Router<Cx> {
    router(FeedSettings::from_env())
}

pub(crate) fn router(settings: FeedSettings) -> Router<Cx> {
    Router::new()
        .route("/api/feeds/facebook-rentals", only_get(get))
        .layer(Extension(settings))
}

/// The listing page's own rule for a 200, narrowed to flats; never the goods feeds' categories.
async fn rows(st: &FeedState) -> Result<Vec<RentalFeedRow>, FeedError> {
    let scope = st.scope().await?;
    let mut q = QueryBuilder::<Postgres>::new("SELECT ");
    q.push(RENTAL_FEED_COLUMNS);
    q.push(
        r#" FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE l.verified = true AND l.status = 'active'
 AND l."listingType" = 'rent' AND c.slug = 'rentals' AND l."subcategorySlug" = 'apartment-rental'"#,
    );
    push_scope(&mut q, &scope);
    q.push(r#" ORDER BY l."postedAt" DESC, l.id"#);
    Ok(q.build_query_as().fetch_all(&st.db).await?)
}

fn document(rows: Vec<RentalFeedRow>, host: &str, storage: &str) -> (String, Excluded) {
    let mut csv = RENTAL_FEED_HEADERS.join(",");
    csv.push('\n');
    let mut excluded = Excluded::new();
    for row in rows {
        let l = serialize_rental_feed_listing(row);
        match rental_feed_row(&l, host, storage, Edition::Marketplace.site_name()) {
            Ok(cells) => {
                csv.push_str(&cells.join(","));
                csv.push('\n');
            }
            Err(reason) => *excluded.entry(reason).or_insert(0) += 1,
        }
    }
    (csv, excluded)
}

async fn build(st: &FeedState, storage: &str) -> Result<Response, FeedError> {
    let _place = place().await;
    let rows = rows(st).await?;
    let eligible = rows.len();
    let (host, storage) = (Arc::clone(&st.host), storage.to_owned());
    let (csv, excluded) = row_loop(move || document(rows, &host, &storage)).await?;
    let excluded = tally("facebook-rentals", &excluded, eligible);
    Ok(send(
        "text/csv; charset=utf-8",
        Some("attachment; filename=facebook_rentals.csv"),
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
    let storage = cx
        .config
        .get("NEXT_PUBLIC_SUPABASE_URL")
        .unwrap_or_default();
    match build(&settings.state(&cx), storage).await {
        Ok(response) => response,
        Err(error) => failed("Facebook rentals feed", &error),
    }
}
