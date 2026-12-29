//! `src/app/api/listings/[id]/contact/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! The seller's phone number, for a signed-in person the seller has answered. ⛔ The one place it leaves the server: the auth server judges
//! the session (never the token alone), and a limiter that does not answer refuses.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, Once},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    apple_signin::is_apple_linked,
    contact::{phone_for_seller, tel_href, zalo_href},
    teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_core::{
    cx::Cx,
    meta_capi::{MetaIdentifiers, meta_user_data_from_headers, send_meta_capi_event},
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    supabase_server_fetch::AuthUser,
};
use eno_db::{DbError, DbErrorKind, DbTime, Window, cuid};
use eno_guard::{Json, bare_500, error_text, exports};
use eno_trust::user_blocks::is_blocked_between;
use serde::Serialize;
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::{
    id_save::address,
    id_status::{Asked, Door, Failure, one_listing},
};
use crate::listing_counters::{ListingCounter, bump_listing_counter};

const CAPI_LIMIT: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            contact(&asked, request.headers(), &address(&request)).await
        })
        .await
    };
    Router::new().route("/api/listings/{id}/contact", exports().post(post).done())
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Contacted {
    verified: bool,
    listing_type: String,
    owner_id: Option<Uuid>,
    phone: Option<String>,
    official_partner: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Revealed {
    phone: String,
    tel_href: String,
    zalo_href: String,
}

async fn contact(asked: &Asked, headers: &HeaderMap, ip: &str) -> Result<Response, Failure> {
    let (cx, id) = (&asked.cx, &asked.id);
    let db = &cx.db;
    let refuse = |status: StatusCode, code: &str| Ok(error_text(status, code));
    let Some(user) = asked.caller()?.session_user().await else {
        return refuse(StatusCode::UNAUTHORIZED, "auth_required");
    };
    let me = user.id.to_string();
    // Both count, also when one of them refuses.
    let (by_user, by_ip) = tokio::join!(
        db.rate_limit_strict("contact:user", &me, 30, Window::hours(1)),
        db.rate_limit_strict("contact:ip", ip, 60, Window::hours(1)),
    );
    if !by_user.success || !by_ip.success {
        return refuse(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT l.verified, l."listingType", s."ownerId", s.phone, s."officialPartner"
 FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = "#,
    );
    q.push_bind(id);
    asked.push_scope(&mut q, None, false).await?;
    let row: Option<Contacted> = q.build_query_as().fetch_optional(db).await?;
    let Some(row) = row.filter(|row| row.verified) else {
        return refuse(StatusCode::NOT_FOUND, "not_found");
    };
    // By policy, not for want of a number, and whether or not the partner has answered.
    if row.official_partner {
        return refuse(StatusCode::FORBIDDEN, "partner_chat_only");
    }
    // ⛔ Only after the seller wrote back about this listing: ids are public, and one account could collect every number.
    let answered: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Conversation" c JOIN "Message" m ON m."conversationId" = c.id
 WHERE c."listingId" = $1 AND c."buyerProfileId" = $2 AND m."senderProfileId" <> $2)"#,
    )
    .bind(id)
    .bind(user.id)
    .fetch_one(db)
    .await?;
    if !answered {
        return refuse(StatusCode::FORBIDDEN, "reply_required");
    }
    if is_blocked_between(cx, Some(user.id), row.owner_id).await? {
        return refuse(StatusCode::FORBIDDEN, "blocked");
    }
    // ⛔ A store's reviewer never gets a teacher's number.
    let seat = SeatOpts {
        teacher_seller: row
            .owner_id
            .filter(|_| row.listing_type == TEACHER_LISTING_TYPE),
        ..SeatOpts::default()
    };
    if review_seat_meets_teacher(db, user.id, row.owner_id, seat).await? {
        return refuse(StatusCode::FORBIDDEN, "forbidden");
    }
    let Some(phone) = phone_for_seller(row.phone.as_deref(), row.official_partner) else {
        return refuse(StatusCode::NOT_FOUND, "no_contact");
    };
    match reveal(
        cx,
        id,
        user.id,
        hash_ip(cx.config.get("CONTACT_IP_SALT"), ip),
    )
    .await
    {
        Ok(()) => tell_meta(cx, id, &user, headers, ip),
        // Shown to this person before: not counted again.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {}
        Err(error) => tracing::error!(%error, "[contact] log failed"),
    }
    Ok(Json(Revealed {
        tel_href: tel_href(&phone),
        zalo_href: zalo_href(&phone),
        phone,
    })
    .into_response())
}

/// `None` without a salt of our own: the plain hash of an address is as good as the address.
fn hash_ip(salt: Option<&str>, ip: &str) -> Option<String> {
    let Some(salt) = salt.filter(|salt| !salt.is_empty()) else {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            tracing::error!("[contact] CONTACT_IP_SALT is unset — storing ipHash=null instead of a guessable digest");
        });
        return None;
    };
    let hash = Sha256::new().chain_update(salt).chain_update(ip).finalize();
    Some(hash.iter().take(16).map(|b| format!("{b:02x}")).collect())
}

/// The row and the count, or neither: a row without its count could never be counted again.
async fn reveal(cx: &Cx, id: &str, viewer: Uuid, ip_hash: Option<String>) -> Result<(), DbError> {
    let id = id.to_owned();
    cx.db
        .transaction(move |tx| {
            Box::pin(async move {
                sqlx::query(
                    r#"INSERT INTO "ContactReveal" (id, "listingId", "viewerId", "ipHash", "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
                )
                .bind(cuid())
                .bind(&id)
                .bind(viewer)
                .bind(ip_hash)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
                bump_listing_counter(&mut **tx, &id, ListingCounter::ContactCount).await?;
                Ok::<_, DbError>(())
            })
        })
        .await
}

/// A new lead, told to Meta after the answer. ⛔ The address and the number the auth server confirmed, never what the profile claims.
fn tell_meta(cx: &Cx, id: &str, user: &AuthUser, headers: &HeaderMap, ip: &str) {
    let known = MetaIdentifiers {
        email: user.email.clone(),
        phone: user.phone.clone(),
        external_id: Some(user.id.to_string()),
        apple_linked: Some(is_apple_linked(Some(&user.app_metadata))),
    };
    let Ok(data) = meta_user_data_from_headers(headers, ip, known) else {
        tracing::error!("[contact] a Meta cookie with a broken escape");
        return;
    };
    let referer = headers.get(header::REFERER);
    let referer: Option<String> =
        referer.map(|v| v.as_bytes().iter().copied().map(char::from).collect());
    let mut custom = Map::new();
    custom.insert("content_ids".to_owned(), json!([id]));
    custom.insert("content_type".to_owned(), json!("product"));
    let own = cx.clone();
    cx.db
        .spawn_tracked("contact.metaCapi", CAPI_LIMIT, async move {
            let (page, data) = (referer.as_deref(), Some(&data));
            send_meta_capi_event(&own, "Contact", None, page, data, Some(custom)).await;
        });
}

#[cfg(test)]
mod tests {
    use super::hash_ip;

    #[test]
    fn an_address_is_never_hashed_without_a_salt() {
        assert_eq!(hash_ip(None, "203.0.113.9"), None);
        assert_eq!(hash_ip(Some(""), "203.0.113.9"), None);
        // `createHash('sha256').update('salt').update('203.0.113.9').digest('hex').slice(0, 32)`
        assert_eq!(
            hash_ip(Some("salt"), "203.0.113.9").as_deref(),
            Some("da7a909553e4c58553d68db7fdef013f")
        );
    }
}
