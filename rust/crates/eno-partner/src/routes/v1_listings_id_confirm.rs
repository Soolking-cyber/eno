//! `src/app/api/v1/listings/[id]/confirm/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! "Still available": the listing moves up in the feed, at most once in a while.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, or_500},
};
use serde_json::json;

use super::{
    v1_listings::{Cores, Live, no_listing},
    v1_listings_id::own,
    v1_listings_id_status::not_on_sale,
};

pub fn routes() -> Router<Cx> {
    group(Live)
}

pub(super) fn group(cores: impl Cores) -> Router<Cx> {
    let post =
        async move |cx: State<Cx>,
                    api: PartnerApi,
                    ip: Extension<ClientIp>,
                    id: Result<Path<String>, PathRejection>,
                    headers: HeaderMap| { post(cx, api, ip, id, headers, cores).await };
    Router::new().route("/api/v1/listings/{id}/confirm", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    cores: impl Cores,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let Some(id) = own(&grants.db, id, &auth.seller_id).await else {
        return no_listing(&reply, &rate);
    };
    let (db, person) = (cx.db.clone(), auth.profile_id);
    let done = db.run_to_end(async move { cores.confirm(&cx, &id, person).await });
    let answer = done.await.map(|done| match done {
        Ok(bumped) => {
            let answer = json!({ "ok": true, "bumped": bumped });
            reply.ok(&answer, Some(&rate), StatusCode::OK)
        }
        Err(refusal) => {
            let held = "This account is held or suspended, so its listings cannot be confirmed or put back on sale right now.";
            not_on_sale(&reply, &rate, &refusal, held).unwrap_or_else(|| no_listing(&reply, &rate))
        }
    });
    or_500(answer, "v1.listing.confirm")
}
