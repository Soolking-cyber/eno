//! `src/app/api/v1/shop/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The shop behind the API key: its public page as data, and changing it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::{
    cx::{Cx, Error},
    storefront_gone::is_storefront_gone,
};
use eno_db::{Db, DbError, DbTime, RateLimit, sqlx};
use eno_guard::{ClientIp, exports, read_json_within};
use eno_listings::seller::update_seller_core;
use eno_oauth::{
    auth::{ApiAuth, resolve_api_key},
    respond::{PartnerApi, PartnerReply, or_500},
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// As much as Next hands over.
pub(super) const BODY_CAP: usize = 10 << 20;

pub fn routes() -> Router<Cx> {
    let shop = exports().get(read).patch(change).done();
    Router::new().route("/api/v1/shop", shop)
}

/// [`routes`] for a login that may not change anything.
pub fn reads() -> Router<Cx> {
    Router::new().route("/api/v1/shop", exports().get(read).done())
}

/// As the public page shows it.
#[derive(Serialize, sqlx::FromRow)]
struct Shop {
    id: String,
    #[serde(skip)]
    owner_id: Option<Uuid>,
    name: String,
    bio: Option<String>,
    location: Option<String>,
    phone: Option<String>,
    avatar_url: Option<String>,
    trust_score: i32,
    trust_tier: String,
    response_rate: i32,
    member_since: DbTime,
    active_listings: i64,
}

async fn read(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let shop = shop(&grants.db, &auth.key_id).await;
    let answer = shop.map(|shop| match shop {
        Some(shop) => reply.ok(&json!({ "shop": shop }), Some(&rate), StatusCode::OK),
        None => reply.error(
            StatusCode::NOT_FOUND,
            "not_found",
            "Shop not found.",
            Some(&rate),
        ),
    });
    or_500(answer, "v1.shop.get")
}

/// None also for a shop that is gone, which has no page either.
async fn shop(db: &Db, key: &str) -> Result<Option<Shop>, DbError> {
    let shop: Option<Shop> = sqlx::query_as(
        r#"SELECT s.id, s."ownerId" AS owner_id, s.name, s.bio, s.location, s.phone, s."avatarUrl" AS avatar_url,
            s."trustScore" AS trust_score, s."trustTier" AS trust_tier, s."responseRate" AS response_rate,
            s."memberSince" AS member_since,
            (SELECT count(*) FROM "Listing" l WHERE l."sellerId" = s.id AND l.verified AND l.status = 'active') AS active_listings
            FROM shop_of_key($1) s"#,
    )
    .bind(key)
    .fetch_optional(db)
    .await?;
    let Some(shop) = shop else {
        return Ok(None);
    };
    let active = shop.active_listings.unsigned_abs();
    let gone = is_storefront_gone(db, &shop.id, shop.owner_id, active).await?;
    Ok((!gone).then_some(shop))
}

/// Changes the fields that were sent and no others.
async fn change(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let asked = resolve_api_key(&grants, headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let body = read_json_within(request, BODY_CAP).await;
    let Some(body) = body.ok().filter(|body| !body.is_null()) else {
        return no_json(&reply, &rate);
    };
    let done = update(cx, auth, body).await;
    let answer = done.and_then(|done| changed(&reply, &rate, &done));
    or_500(answer, "v1.shop.patch")
}

/// To its end, also when the partner hangs up.
async fn update(cx: Cx, auth: ApiAuth, body: Value) -> Result<Value, Error> {
    let db = cx.db.clone();
    db.run_to_end(async move {
        let person = auth.profile_id.to_string();
        update_seller_core(&cx, &auth.seller_id, &person, &body).await
    })
    .await
}

/// `done` is `{ ok: true }` or `{ ok: false, code, error }`, with a status as the code. The message repeats the error, as in TypeScript.
/// Anything else is a fault of ours, never a shop that was changed.
fn changed(reply: &PartnerReply, rate: &RateLimit, done: &Value) -> Result<Response, Error> {
    if done["ok"] == true {
        return Ok(reply.ok(&json!({ "ok": true }), Some(rate), StatusCode::OK));
    }
    let status = done["code"]
        .as_f64()
        .and_then(|code| format!("{code:.0}").parse().ok())
        .and_then(|code| StatusCode::from_u16(code).ok());
    match (status, done["error"].as_str()) {
        (Some(status), Some(error)) => Ok(reply.error(status, error, error, Some(rate))),
        _ => Err(Error::Other("a refusal without its code".to_owned())),
    }
}

pub(super) fn no_json(reply: &PartnerReply, rate: &RateLimit) -> Response {
    let status = StatusCode::BAD_REQUEST;
    reply.error(status, "bad_request", "Invalid JSON body.", Some(rate))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    #[tokio::test]
    async fn a_refusal_of_the_core_is_handed_on() {
        let reply = PartnerReply {
            iss: "https://eno.vn".into(),
        };
        let rate = RateLimit {
            success: true,
            limit: 60,
            remaining: 59,
            reset_sec: 60,
            window_sec: 60,
        };
        let taken = json!({ "error": { "code": "phone_taken", "message": "phone_taken" } });
        for (done, status, body) in [
            (json!({ "ok": true }), 200, json!({ "ok": true })),
            (
                json!({ "ok": false, "code": 409, "error": "phone_taken" }),
                409,
                taken.clone(),
            ),
            (
                json!({ "ok": false, "code": 409.0, "error": "phone_taken" }),
                409,
                taken,
            ),
        ] {
            let answer = changed(&reply, &rate, &done).unwrap();
            assert_eq!(answer.status().as_u16(), status, "{done}");
            let got = to_bytes(answer.into_body(), 999).await.unwrap();
            let mut got: Value = serde_json::from_slice(&got).unwrap();
            if let Some(error) = got.get_mut("error").and_then(Value::as_object_mut) {
                error.retain(|name, _| name == "code" || name == "message");
            }
            assert_eq!(got, body, "{done}");
        }
        for odd in [
            json!(null),
            json!({}),
            json!({ "ok": false }),
            json!({ "ok": false, "code": 400 }),
            json!({ "ok": false, "error": "x" }),
            json!({ "ok": false, "code": 7, "error": "x" }),
        ] {
            assert!(changed(&reply, &rate, &odd).is_err(), "{odd}");
        }
    }
}
