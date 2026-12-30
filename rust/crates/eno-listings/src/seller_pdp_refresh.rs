//! `src/lib/seller-pdp-refresh.ts`; unit `shared:lib#50`, note `shared-lib-50.md`.
//!
//! A seller's identity, account type or picture changed: purge their listing pages. Both run after the write and never fail it. Call them
//! inside `Db::run_to_end` together with the write, as `Bridge::refresh` asks.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::log::{ErrorInfo, log_error};
use eno_base::storefront_avatar::storefront_avatar_url;
use eno_bridge::{Pattern, Purge};
use eno_core::cx::Cx;
use eno_core::listing_surfaces::REVALIDATE_CAP;
use eno_db::DbError;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::seller_info::SELLER_INFO_NOTICE_SINCE;

/// The profile's picture and account type before the write.
#[derive(Clone, Debug, Default)]
pub struct ProfilePicture {
    pub avatar_url: Option<String>,
    pub account_type: Option<String>,
}

/// Does nothing while the "Seller information" display is off: a save then changes no page.
pub async fn refresh_seller_pdps(ctx: &Cx, seller_id: &str, op: &str) {
    refresh_from(ctx, seller_id, op, SELLER_INFO_NOTICE_SINCE).await;
}

async fn refresh_from(ctx: &Cx, seller_id: &str, op: &str, since: Option<&str>) {
    if since.is_none_or(str::is_empty) {
        return;
    }
    purge_seller_pdps(ctx, seller_id, op).await;
}

/// Purges only when the picture the shop shows really changed. `op` is `shopPicture` or the caller's own.
pub async fn refresh_shop_picture_pdps(ctx: &Cx, profile_id: Uuid, was: ProfilePicture, op: &str) {
    // The caller's own storefront, by owner: read only to decide about the purge.
    let seller = sqlx::query_as::<_, (String, Option<String>, Option<String>, Option<String>)>(
        r#"SELECT s.id, s."avatarUrl", p."avatarUrl", p."accountType" FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId"
 WHERE s."ownerId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(&ctx.db)
    .await;
    match seller {
        Err(error) => log(
            DbError::from(error),
            op,
            "profileId",
            &profile_id.to_string(),
        ),
        Ok(None) => {}
        Ok(Some((id, own, face, account_type))) => {
            let before = storefront_avatar_url(
                own.as_deref(),
                Some((was.avatar_url.as_deref(), was.account_type.as_deref())),
            );
            let now = storefront_avatar_url(
                own.as_deref(),
                Some((face.as_deref(), account_type.as_deref())),
            );
            if before != now {
                purge_seller_pdps(ctx, &id, op).await;
            }
        }
    }
}

/// `logError(e, { op, <key>: <id> })`.
fn log(error: DbError, op: &str, key: &str, id: &str) {
    let context = Map::from_iter([
        ("op".to_owned(), Value::String(op.to_owned())),
        (key.to_owned(), Value::String(id.to_owned())),
    ]);
    let info = ErrorInfo {
        name: Some("DbError".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(info, context);
}

/// A count as Postgres takes it, whichever whole number it was.
fn whole(count: impl TryInto<i64>) -> i64 {
    count.try_into().unwrap_or(i64::MAX)
}

/// The pages of the seller's live listings; past the cap the whole route once, never a silent first few thousand.
async fn pages_of(ctx: &Cx, seller_id: &str) -> Result<Purge, DbError> {
    let cap = whole(REVALIDATE_CAP);
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "Listing" WHERE "sellerId" = $1 AND status = 'active' LIMIT $2"#,
    )
    .bind(seller_id)
    .bind(cap.saturating_add(1))
    .fetch_all(&ctx.db)
    .await?;
    let mut pages = Purge::default();
    if whole(ids.len()) > cap {
        pages.pattern(Pattern::Listings);
    } else {
        for id in &ids {
            pages.listing(id);
        }
    }
    Ok(pages)
}

/// For a caller that knows already that these pages show something old.
pub async fn purge_seller_pdps(ctx: &Cx, seller_id: &str, op: &str) {
    match pages_of(ctx, seller_id).await {
        Ok(pages) => ctx.bridge.refresh(&ctx.db, pages).await,
        Err(error) => log(error, op, "sellerId", seller_id),
    }
}

#[cfg(test)]
#[path = "seller_pdp_refresh_tests.rs"]
mod tests;
