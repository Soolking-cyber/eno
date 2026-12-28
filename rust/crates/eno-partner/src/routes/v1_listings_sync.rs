//! `src/app/api/v1/listings/sync/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! Brings the shop's listings in line with the partner's catalogue. Sent twice it changes nothing more, so `Idempotency-Key` is not read.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_guard::{ClientIp, exports};
use eno_listings::sync::{SYNC_MAX_ROWS, SyncMode, SyncOutcome, SyncRow};
use eno_oauth::{
    auth::resolve_api_key,
    idempotency::Outcome,
    respond::{PartnerApi, or_500},
};
use eno_trust::compliance_publish_block_response::publish_blocked_v1;
use serde_json::{Value, json};

use super::{
    v1_listings::{Cores, Live, body_of, broken_body, no_shop, refused, seller, shut},
    v1_listings_bulk::without_phone,
};

pub fn routes() -> Router<Cx> {
    group(Live)
}

pub(super) fn group(cores: impl Cores) -> Router<Cx> {
    let post = async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, r: Request| {
        post(cx, api, ip, r, cores).await
    };
    Router::new().route("/api/v1/listings/sync", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    cores: impl Cores,
) -> Response {
    let headers = request.headers();
    let asked = resolve_api_key(&grants, headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let work = sync(cx, cores, auth.seller_id, request);
    let answer = grants.db.run_to_end(work).await.map(|done| {
        let status = StatusCode::from_u16(done.status);
        let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        reply.ok(&done.body, Some(&rate), status)
    });
    or_500(answer, "v1.listings.sync")
}

async fn sync(cx: Cx, cores: impl Cores, shop: String, request: Request) -> Result<Outcome, Error> {
    let Some(mut body) = body_of(request).await else {
        return Ok(broken_body());
    };
    let rows = match body.get_mut("listings").map(Value::take) {
        Some(Value::Array(rows)) if !rows.is_empty() => rows,
        _ => {
            let message = "Provide a non-empty `listings` array, each with an externalId.";
            return Ok(refused(422, "invalid_input", message));
        }
    };
    if rows.len() > SYNC_MAX_ROWS {
        let message = format!("At most {SYNC_MAX_ROWS} listings per sync call.");
        return Ok(refused(422, "too_many_rows", &message));
    }
    let (mode, name) = match body.get("mode").and_then(Value::as_str) {
        Some("full") => (SyncMode::Full, "full"),
        _ => (SyncMode::Partial, "partial"),
    };
    let Some(seller) = seller(&cx.db, &shop).await? else {
        return Ok(no_shop());
    };
    if let Some(shut) = shut(&cx, &seller).await? {
        return Ok(shut);
    }
    let rows: Vec<SyncRow> = rows.into_iter().map(SyncRow).collect();
    let done = cores.sync(&cx, &without_phone(seller), &rows, mode).await?;
    let body = answer(name, &done)?;
    Ok(Outcome { status: 200, body })
}

/// A 200 also when the seller's identity refused some rows: the others were applied.
fn answer(mode: &str, done: &SyncOutcome) -> Result<Value, Error> {
    let mut answer = json!({
        "mode": mode,
        "created": done.created,
        "updated": done.updated,
        "retired": done.retired,
        "failed": done.failed,
        "results": done.results,
    });
    if let Some(code) = done.blocked {
        answer["publish_blocked"] = serde_json::to_value(publish_blocked_v1(code))?;
    }
    Ok(answer)
}
