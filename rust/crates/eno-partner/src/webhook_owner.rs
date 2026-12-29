//! `src/lib/api/webhook-owner.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.
//!
//! Who asks, and for which shop, is `caller_shop` in `routes/webhooks.rs`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, sqlx};

/// ⛔ No `Debug`: the secret must not reach a log.
#[derive(sqlx::FromRow)]
pub struct OwnedHook {
    pub id: String,
    pub secret: String,
}

/// `ownedHook`: the webhook, only if it belongs to `shop`. One answer for "there is none" and "another shop's", so that nobody can ask which
/// ids exist.
pub async fn owned_hook(db: &Db, shop: &str, id: &str) -> Result<Option<OwnedHook>, DbError> {
    // Postgres holds no NUL.
    if id.contains('\0') {
        return Ok(None);
    }
    Ok(sqlx::query_as(
        r#"SELECT id, secret FROM "WebhookEndpoint" WHERE id = $1 AND "sellerId" = $2"#,
    )
    .bind(id)
    .bind(shop)
    .fetch_optional(db)
    .await?)
}
