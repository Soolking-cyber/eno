//! `src/app/api/ads/options/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! What the form "Create an ad" may offer this person: bank transfer when our account is set (⛔ never the account itself), an ad of their
//! own while [`creative_ads_allowed`] lets them, and the shop's listings that an ad may run on.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_guard::only_get;
use serde::Serialize;
use uuid::Uuid;

use crate::{
    bank::{CategoryFeed, EligibleListing, ad_eligible_listings},
    bank_config::bank_config,
    creative_gate::creative_ads_allowed,
    dashboard::{Door, Refusal, own_shop, private_json},
};

const PATH: &str = "/api/ads/options";

/// `feed`: the `Feeds` of the service.
pub fn routes<F: CategoryFeed + Send + 'static>(feed: Arc<F>) -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let work = |me, _| options(&cx, &*feed, me);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, only_get(get))
}

#[derive(Serialize)]
struct Options {
    bank: bool,
    shop: bool,
    creative: bool,
    listings: Vec<EligibleListing>,
}

async fn options(cx: &Cx, feed: &impl CategoryFeed, me: Uuid) -> Result<Response, Refusal> {
    let shop = own_shop(&cx.db, me).await?;
    let bank = bank_config(&|name| cx.config.get(name).map(str::to_owned)).is_some();
    let mut offer = Options {
        bank,
        shop: shop.is_some(),
        creative: false,
        listings: Vec::new(),
    };
    if let Some(shop) = shop {
        let me = me.to_string();
        let creative = async { Ok(creative_ads_allowed(cx, Some(&me)).await?) };
        let listings = async {
            if bank {
                ad_eligible_listings(cx, feed, &shop).await
            } else {
                Ok(Vec::new())
            }
        };
        (offer.creative, offer.listings) = tokio::try_join!(creative, listings)?;
    }
    Ok(private_json(StatusCode::OK, &offer))
}
