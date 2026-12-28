//! `src/lib/image-owner.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! Who uploaded a headshot, for seven days: the early check of a teacher's photo is only for a photo that the same account just uploaded.
//! A cache: the table is not kept through a crash, and without a record the check says nothing.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::listing_image::listing_object_key;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use serde_json::{Map, Value};

const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);

/// Only for a photo in our bucket `listings`. A failure is logged and swallowed: the upload stands.
pub async fn record_image_owner(cx: &Cx, url: &str, profile_id: &str) {
    let Some(key) = key(cx, url) else { return };
    if let Err(error) = store(&cx.db, &key, profile_id).await {
        let error = ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        };
        let op = Value::from("upload.imageOwner");
        log_error(error, Map::from_iter([("op".to_owned(), op)]));
    }
}

/// The account that uploaded this photo in the last seven days. `None` also when the database does not answer.
pub async fn image_owner(cx: &Cx, url: &str) -> Option<String> {
    owner_of(&cx.db, &key(cx, url)?).await
}

fn key(cx: &Cx, url: &str) -> Option<String> {
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    let object = listing_object_key(url, host)?;
    (object.bucket == "listings").then(|| format!("image-owner:{}", object.key))
}

async fn store(db: &Db, key: &str, profile_id: &str) -> Result<(), DbError> {
    db.kv().set(key, &profile_id, Some(KEPT)).await
}

async fn owner_of(db: &Db, key: &str) -> Option<String> {
    match db.kv().get(key).await {
        Ok(Some(Value::String(owner))) => Some(owner),
        _ => None,
    }
}

#[cfg(test)]
#[path = "image_owner_tests.rs"]
mod tests;
