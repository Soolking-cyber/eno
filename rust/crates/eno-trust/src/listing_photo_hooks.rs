//! `src/lib/listing-photo-hooks.ts`; unit `shared:lib#27`, note `shared-lib-27.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbError, sqlx};
use futures_util::{StreamExt, stream};

use crate::ai_guard::PhotoCheckLane;
use crate::listing_photo_hold::PHOTO_HELD_NOTE;
use crate::listing_photo_pass::{PhotoPassOptions, photo_pass_by_id};
use crate::listing_photo_queue::{mark_pending, pending_photo_key};

/// While this is off the pass only says what it would do.
#[must_use]
pub fn photo_rules_live(config: &Config) -> bool {
    config.get("PHOTO_RULES_WRITE") == Some("1")
}

pub async fn photo_held_ids(db: &Db, ids: &[String]) -> Result<HashSet<String>, DbError> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let held: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "Listing" WHERE id = ANY($1) AND "verificationNotes" = $2"#,
    )
    .bind(ids)
    .bind(PHOTO_HELD_NOTE)
    .fetch_all(db)
    .await?;
    Ok(held.into_iter().collect())
}

/// For the site: a failure is written down, and the weekly pass sees the listing.
pub async fn enqueue_photo_checks(db: &Db, ids: &[String]) {
    if let Err(error) = mark_pending(db, ids).await {
        tracing::error!(op = "listing-photo.enqueue", %error, "photo check");
    }
}

pub async fn photo_check_done(db: &Db, id: &str) {
    if let Err(error) = db.kv().delete(&pending_photo_key(id)).await {
        tracing::error!(op = "listing-photo.done", %error, "photo check");
    }
}

const AT_ONCE: usize = 4;
/// Two downloads and reads of a listing's photos, with room.
const FOUR_LISTINGS: Duration = Duration::from_secs(120);

/// Looks at listings that just went public, after the answer. They wait in the queue as well, so a stopped server forgets none.
pub fn photo_pass_soon(ctx: &Cx, ids: Vec<String>, lane: PhotoCheckLane) {
    if ids.is_empty() || !photo_rules_live(&ctx.config) {
        return;
    }
    let cx = ctx.clone();
    let rounds = u32::try_from(ids.len().div_ceil(AT_ONCE)).unwrap_or(u32::MAX);
    let limit = FOUR_LISTINGS.saturating_mul(rounds);
    ctx.db
        .spawn_tracked("listing-photo.soon", limit, async move {
            enqueue_photo_checks(&cx.db, &ids).await;
            for four in ids.chunks(AT_ONCE) {
                stream::iter(four)
                    .for_each_concurrent(AT_ONCE, |id| async {
                        photo_pass_by_id(&cx, id, lane, &PhotoPassOptions::default()).await;
                    })
                    .await;
            }
        });
}

#[cfg(test)]
#[path = "listing_photo_hooks_tests.rs"]
mod tests;
