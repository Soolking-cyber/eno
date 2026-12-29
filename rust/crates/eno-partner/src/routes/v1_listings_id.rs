//! `src/app/api/v1/listings/[id]/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! One listing of the shop: reading, changing and removing it.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use axum::{
    Extension, Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_base::{listing_removed::LISTING_REMOVED, publish_guard::PublishBlockCode};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, RateLimit};
use eno_guard::{ClientIp, exports};
use eno_listings::{
    listings::{DeleteResult, Refusal, Saved, delete_hold_message},
    serialize::ListingRow,
};
use eno_oauth::{
    auth::{listing_owned_by, resolve_api_key},
    publish_blocked_message::publish_blocked_api_message,
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_trust::licence_check_copy::LISTING_CHANGED_COPY;
use serde_json::{Map, Value, json};

use super::listing_down::{ByKey, too_many};
use super::v1_listings::{
    Cores, Live, Takedown, bad_json, body_of, db_error, listing_id, no_listing, select, shown,
    with_detail,
};

type Id = Result<Path<String>, PathRejection>;

/// The address for its reads alone, while Next has the rest.
pub fn reads() -> Router<Cx> {
    Router::new().route("/api/v1/listings/{id}", exports().get(read).done())
}

/// The address without its PATCH, which is Next's; the removal as the login of this service may do it.
pub fn without_edits() -> Router<Cx> {
    let delete =
        async |cx: State<Cx>,
               api: PartnerApi,
               ip: Extension<ClientIp>,
               id: Id,
               headers: HeaderMap| { remove(cx, api, ip, id, headers, ByKey).await };
    let route = exports().get(read).delete(delete).done();
    Router::new().route("/api/v1/listings/{id}", route)
}

pub fn routes() -> Router<Cx> {
    group(Live)
}

pub(super) fn group(cores: impl Cores) -> Router<Cx> {
    let own = cores.clone();
    let patch =
        async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, id: Id, r: Request| {
            patch(cx, api, ip, id, r, own).await
        };
    let delete =
        async move |cx: State<Cx>,
                    api: PartnerApi,
                    ip: Extension<ClientIp>,
                    id: Id,
                    headers: HeaderMap| { remove(cx, api, ip, id, headers, cores).await };
    let route = exports().get(read).patch(patch).delete(delete).done();
    Router::new().route("/api/v1/listings/{id}", route)
}

async fn read(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Id,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let Some(id) = listing_id(id) else {
        return no_listing(&reply, &rate);
    };
    let answer = listing(&grants.db, &id, &auth.seller_id).await;
    let answer = answer.map(|listing| match listing {
        Some(listing) => {
            let answer = json!({ "listing": listing });
            reply.ok(&answer, Some(&rate), StatusCode::OK)
        }
        None => no_listing(&reply, &rate),
    });
    or_500(answer, "v1.listing.get")
}

/// None also for a listing of another shop and for a removed one.
async fn listing(db: &Db, id: &str, shop: &str) -> Result<Option<Value>, Error> {
    let mut q = select("l.id = ");
    q.push_bind(id);
    let row: Option<ListingRow> = q
        .build_query_as()
        .fetch_optional(db)
        .await
        .map_err(db_error)?;
    let row = row.filter(|row| row.seller_id == shop && row.status != LISTING_REMOVED);
    row.as_ref().map(shown).transpose()
}

/// Changes the fields that were sent and no others.
async fn patch(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Id,
    request: Request,
    cores: impl Cores,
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
    let body = match body {
        Value::Object(body) => body,
        // It has no fields.
        _ => Map::new(),
    };
    let db = cx.db.clone();
    let saved = db.run_to_end(async move { cores.update(&cx, &id, &body).await });
    let answer = saved.await.map(|saved| match saved {
        Ok(saved) => {
            let answer = match saved {
                // ⛔ It is not public, and a partner must not think it is.
                Saved { held: true, .. } => json!({ "ok": true, "held": true }),
                Saved {
                    unpublished: true, ..
                } => json!({ "ok": true, "unpublished": true }),
                _ => json!({ "ok": true }),
            };
            reply.ok(&answer, Some(&rate), StatusCode::OK)
        }
        Err(refusal) => not_saved(&reply, &rate, &refusal),
    });
    or_500(answer, "v1.listing.patch")
}

/// The id if it names a listing of this shop.
pub(super) async fn own(db: &Db, id: Id, shop: &str) -> Option<String> {
    let id = listing_id(id)?;
    listing_owned_by(db, &id, shop).await.then_some(id)
}

/// The refusals of an edit that a partner reads as a sentence. ⚠️ Of all others the message is the code, as in TypeScript.
const IN_WORDS: [PublishBlockCode; 10] = [
    PublishBlockCode::TeacherProfileInstead,
    PublishBlockCode::ProviderLicenceRequired,
    PublishBlockCode::ProviderLicenceInvalid,
    PublishBlockCode::JobResidenceWording,
    PublishBlockCode::JobDiscrimination,
    PublishBlockCode::JobCandidateFee,
    PublishBlockCode::JobAdultVenue,
    PublishBlockCode::PhotoNotAllowed,
    PublishBlockCode::ApplyByInvalid,
    PublishBlockCode::ApplyByRequired,
];

fn not_saved(reply: &PartnerReply, rate: &RateLimit, refusal: &Refusal) -> Response {
    let status = match refusal.code {
        404 => StatusCode::NOT_FOUND,
        409 => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    let (code, detail) = (refusal.error, refusal.detail.as_deref());
    let in_words = IN_WORDS.into_iter().find(|known| known.as_str() == code);
    let message = match in_words {
        Some(known) => publish_blocked_api_message(known, detail),
        None if code == "listing_changed" => Cow::Borrowed(LISTING_CHANGED_COPY.en),
        None => Cow::Borrowed(code),
    };
    reply.ok(&with_detail(code, &message, detail), Some(rate), status)
}

async fn remove(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Id,
    headers: HeaderMap,
    cores: impl Takedown,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let Some(id) = own(&grants.db, id, &auth.seller_id).await else {
        return no_listing(&reply, &rate);
    };
    let db = cx.db.clone();
    let done = db.run_to_end(async move { cores.delete(&cx, &auth.key_id, &id).await });
    let answer = done.await.map(|done| match done {
        // Under investigation: still a 200, and the fields say what became of it.
        DeleteResult::Hidden(reason) => {
            let answer = json!({
                "ok": true,
                "deleted": false,
                "hidden": true,
                "reason": reason,
                "message": delete_hold_message(reason),
            });
            reply.ok(&answer, Some(&rate), StatusCode::OK)
        }
        DeleteResult::Refused(Refusal { code: 429, .. }) => too_many(&reply),
        DeleteResult::Refused(Refusal { code, error, .. }) if code != 404 => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            let message =
                "The listing is under review and could not be hidden; it was not deleted.";
            reply.error(status, error, message, Some(&rate))
        }
        // Gone already is as good.
        DeleteResult::Deleted | DeleteResult::NotFound | DeleteResult::Refused(_) => {
            reply.ok(&json!({ "ok": true }), Some(&rate), StatusCode::OK)
        }
    });
    or_500(answer, "v1.listing.delete")
}
