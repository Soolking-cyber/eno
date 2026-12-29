//! `src/app/api/v1/listings/[id]/status/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! On sale, sold or hidden.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::Response,
};
use eno_base::{
    publish_guard::{IdentityBlockCode, JOB_TEXT_BLOCK_CODES},
    review_seat_accounts::REVIEW_SEAT_LISTING_EN,
};
use eno_core::{cx::Cx, job_listing::job_text_refusal};
use eno_db::RateLimit;
use eno_guard::{ClientIp, exports};
use eno_listings::listings::Refusal;
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_trust::{
    compliance_publish_block_response::publish_blocked_v1,
    licence_check_copy::LICENCE_CHECK_REQUIRED_COPY,
    released_charge_copy::RELEASED_CHARGE_CAP_MESSAGE,
};
use serde_json::json;

use super::{
    listing_down::{ByKey, too_many},
    v1_listings::{Live, Takedown, bad_json, body_of, no_listing, text_of, with_detail},
    v1_listings_id::own,
};

pub fn routes() -> Router<Cx> {
    group(Live)
}

/// `sold` and `hidden`, as the login of this service may do it.
pub fn takedowns() -> Router<Cx> {
    group(ByKey)
}

pub(super) fn group(cores: impl Takedown) -> Router<Cx> {
    let post = async move |cx: State<Cx>,
                           api: PartnerApi,
                           ip: Extension<ClientIp>,
                           id: Result<Path<String>, PathRejection>,
                           r: Request| post(cx, api, ip, id, r, cores).await;
    Router::new().route("/api/v1/listings/{id}/status", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Result<Path<String>, PathRejection>,
    request: Request,
    cores: impl Takedown,
) -> Response {
    let headers = request.headers();
    let asked = resolve_api_key(&grants, headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let Some(id) = own(&grants.db, id, &auth.seller_id).await else {
        return no_listing(&reply, &rate);
    };
    let Some(body) = body_of(request).await else {
        return bad_json(&reply, &rate);
    };
    let status = text_of(&body, "status");
    let db = cx.db.clone();
    let done =
        db.run_to_end(async move { cores.set_status(&cx, &auth.key_id, &id, &status).await });
    let answer = done.await.map(|done| match done {
        Ok(status) => {
            let answer = json!({ "ok": true, "status": status });
            reply.ok(&answer, Some(&rate), StatusCode::OK)
        }
        Err(refusal) if refusal.code == 429 => too_many(&reply),
        Err(refusal) => {
            let held = "This account is held or suspended, so its listings cannot be put back on sale right now.";
            // ⚠️ Also for a listing that was removed meanwhile, as in TypeScript.
            not_on_sale(&reply, &rate, &refusal, held).unwrap_or_else(|| {
                let status = StatusCode::UNPROCESSABLE_ENTITY;
                let message = "status must be one of: active, sold, hidden.";
                reply.error(status, refusal.error, message, Some(&rate))
            })
        }
    });
    or_500(answer, "v1.listing.status")
}

/// Why a listing may not go back on sale, said the same way by the route of its status and by the one that confirms it. `held`: the
/// sentence for a shop under review. None: another refusal.
pub(super) fn not_on_sale(
    reply: &PartnerReply,
    rate: &RateLimit,
    refusal: &Refusal,
    held: &str,
) -> Option<Response> {
    let code = refusal.error;
    if let Some(identity) = IdentityBlockCode::parse(code) {
        let body = publish_blocked_v1(identity);
        return Some(reply.ok(&body, Some(rate), StatusCode::FORBIDDEN));
    }
    let job = JOB_TEXT_BLOCK_CODES
        .into_iter()
        .find(|known| known.as_str() == code);
    if let Some(job) = job {
        let message = job_text_refusal(job).map_or(code, |refusal| &refusal.en);
        let body = with_detail(code, message, refusal.detail.as_deref());
        return Some(reply.ok(&body, Some(rate), StatusCode::UNPROCESSABLE_ENTITY));
    }
    let (status, message) = match code {
        "account_held" | "account_suspended" => (StatusCode::FORBIDDEN, held),
        "released_charge_listing_cap" => (StatusCode::FORBIDDEN, RELEASED_CHARGE_CAP_MESSAGE),
        "review_seat_listing" => (StatusCode::FORBIDDEN, REVIEW_SEAT_LISTING_EN),
        "licence_check_required" => (StatusCode::CONFLICT, LICENCE_CHECK_REQUIRED_COPY.en),
        _ => return None,
    };
    Some(reply.error(status, code, message, Some(rate)))
}
