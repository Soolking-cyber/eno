//! `src/lib/core/video-owner.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! Who uploaded a file of `listing-videos`. The bucket is flat and anyone may paste a video's address, so the uploader is written down for
//! two days. No entry means "not yours": the film is uploaded again, never taken over.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbError;
use serde_json::{Map, Value};

const TTL: Duration = Duration::from_secs(2 * 24 * 3600);

fn key(path: &str) -> String {
    format!("vown:{path}")
}

fn failed(op: &str, error: &DbError) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

/// A failure is logged and is no error: the owner is then nobody.
pub async fn record_video_owner(cx: &Cx, path: &str, profile_id: &str) -> Result<(), Error> {
    if let Err(error) = cx.db.kv().set(&key(path), &profile_id, Some(TTL)).await {
        failed("video.recordOwner", &error);
    }
    Ok(())
}

/// The uploader. A failure is logged and reads as nobody.
pub async fn video_owner(cx: &Cx, path: &str) -> Result<Option<String>, Error> {
    match cx.db.kv().get::<Value>(&key(path)).await {
        Ok(Some(Value::String(owner))) => Ok(Some(owner)),
        Ok(_) => Ok(None),
        Err(error) => {
            failed("video.owner", &error);
            Ok(None)
        }
    }
}
