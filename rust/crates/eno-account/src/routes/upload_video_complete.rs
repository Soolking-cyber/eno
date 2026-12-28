//! `src/app/api/upload/video/complete/route.ts`; unit `area:upload#1`, note `area-upload-1.md`.
//!
//! The second step of a video: whether what arrived in the bucket is one. What the browser called it was looked at before; here the stored
//! bytes are, and a file that is no video goes at once.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::{LISTING_VIDEOS_BUCKET, admin_storage},
};
use eno_fetch::{Bounds, Call};
use eno_guard::{Json, Limit, error_text, exports};
use eno_trust::media::{is_video_path, looks_like_video};
use serde_json::json;

use super::upload_video_sign::{Door, body, text};
use super::upload_video_transcode::is_owner;

const PATH: &str = "/api/upload/video/complete";
pub(super) const LIMIT: Limit = Limit {
    bucket: "upload-video-complete",
    max: 60,
    window_sec: 3600,
    strict: false,
};
/// Enough to know a video by.
const HEAD: usize = 16;
/// How long the storage may take.
const WAIT: Duration = Duration::from_secs(10);

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let work = async move |me, request| {
            complete(own, me, request).await.unwrap_or_else(|error| {
                tracing::error!(%error, "[POST /api/upload/video/complete]");
                error_text(StatusCode::INTERNAL_SERVER_ERROR, "complete_failed")
            })
        };
        door.person(&cx, Some(&LIMIT), request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn complete(cx: Cx, me: String, request: Request) -> Result<Response, Error> {
    let path = text(body(request).await.get("path"));
    if !is_video_path(&path) {
        return Ok(error_text(StatusCode::BAD_REQUEST, "bad_path"));
    }
    // ⛔ Only who uploaded it: this step can delete the file.
    if !is_owner(&cx, &path, &me).await {
        return Ok(error_text(StatusCode::FORBIDDEN, "forbidden"));
    }
    let videos = admin_storage(cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
    let url = videos.public_url(&path);
    let call = Call::get(&url).header("range", &format!("bytes=0-{}", HEAD - 1));
    let reply = cx.fetch.send(call, Bounds::new(WAIT, HEAD)).await?;
    if !reply.ok() {
        return Ok(error_text(StatusCode::NOT_FOUND, "not_found"));
    }
    // No more than that, also from a server that sends the whole file.
    if looks_like_video(&reply.first_bytes().await?) {
        return Ok(Json(json!({ "url": url })).into_response());
    }
    // It goes on if the visitor leaves.
    let db = cx.db.clone();
    let gone = db.run_to_end(async move { evict(&cx, &path).await });
    if let Err(error) = gone.await {
        tracing::error!(op = "upload.evictNonVideo", bucket = LISTING_VIDEOS_BUCKET, %error, "a file that is no video stays");
    }
    Ok(error_text(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "not_a_video",
    ))
}

/// Deletes one video.
pub(super) async fn evict(cx: &Cx, path: &str) -> Result<(), Error> {
    let videos = admin_storage(cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
    Ok(videos.remove(&[path], &mut Vec::new()).await?)
}
