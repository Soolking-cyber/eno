//! `src/lib/listing-photo-queue.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_db::{Db, DbError};
use serde_json::{Value, json};

pub const PENDING_PHOTO_PREFIX: &str = "listing-photo:pending:";
pub const PENDING_PHOTO_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

#[must_use]
pub fn pending_photo_key(id: &str) -> String {
    format!("{PENDING_PHOTO_PREFIX}{id}")
}

pub(crate) async fn mark_pending(db: &Db, ids: &[String]) -> Result<(), DbError> {
    let entries: Vec<(String, Value)> = ids
        .iter()
        .map(|id| (pending_photo_key(id), json!(1)))
        .collect();
    db.kv().set_many(&entries, PENDING_PHOTO_TTL).await
}

/// For an import: the listings' photos are checked in the next hours. Answers how many wait; a failure is none, the weekly pass sees them.
pub async fn enqueue_photo_checks(db: &Db, ids: &[String]) -> usize {
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids.iter().filter(|id| seen.insert(*id)).cloned().collect();
    for part in ids.chunks(1000) {
        if let Err(error) = mark_pending(db, part).await {
            tracing::warn!(%error, "photo check queue failed — the weekly full pass will check them");
            return 0;
        }
    }
    if !ids.is_empty() {
        tracing::info!(listings = ids.len(), "photo check queued");
    }
    ids.len()
}
