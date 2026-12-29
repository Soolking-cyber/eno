//! `src/lib/api/webhook-owner.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.
//!
//! Who asks, and for which shop, is `caller_with_shop` in `routes/keys.rs`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, sqlx};
use uuid::Uuid;

/// ⛔ No `Debug`: the secret must not reach a log.
#[derive(sqlx::FromRow)]
pub struct OwnedHook {
    pub id: String,
    pub secret: String,
}

/// `ownedHook`: the webhook, only if it belongs to the shop of `who`. One answer for "there is none" and "another shop's", so that nobody can
/// ask which ids exist.
///
/// The login of the service may not read a secret, so the route that shows one is not mounted.
pub async fn owned_hook(db: &Db, who: Uuid, id: &str) -> Result<Option<OwnedHook>, DbError> {
    // Postgres holds no NUL.
    if id.contains('\0') {
        return Ok(None);
    }
    Ok(sqlx::query_as(
        r#"SELECT w.id, w.secret FROM "WebhookEndpoint" w JOIN "Seller" s ON s.id = w."sellerId" WHERE w.id = $1 AND s."ownerId" = $2"#,
    )
    .bind(id)
    .bind(who)
    .fetch_optional(db)
    .await?)
}
