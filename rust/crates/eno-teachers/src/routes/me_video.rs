//! `src/app/api/teachers/me/video/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! The teacher's own private intro video. `GET`: a link of ten minutes to watch it. `DELETE ?base=&tp=`: removes it, if the form that asks
//! was loaded for this profile and this version of the video.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, Json, Limit, code, exports};
use eno_session::admin::{Own, Profile};
use js_compat::number::from_text;
use serde_json::json;

use super::{
    me::{refused, teacher_profile_id, unexpected},
    video::{Door, Me, Refusal, asked_for, not_stored},
};
use crate::{
    publish::{SaveError, delete_teacher_video},
    video_store::sign_teacher_video,
};

const WATCH: Limit = Limit {
    bucket: "teacher-video-own",
    max: 60,
    window_sec: 3600,
    strict: true,
};
const REMOVE: Limit = Limit {
    bucket: "teacher-video-remove",
    max: 20,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/video");
    let (get, delete) = (door.profile(&WATCH, watch), door.profile(&REMOVE, remove));
    Router::new().route(door.path, exports().get(get).delete(delete).done())
}

/// The GET alone: a video is removed by Next.
pub fn reads() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/video");
    let get = door.profile(&WATCH, watch);
    Router::new().route(door.path, exports().get(get).done())
}

fn missing() -> ApiError {
    ApiError::new(code!("video_missing"), StatusCode::NOT_FOUND)
}

/// ⛔ For the server alone, never in an answer.
async fn private_path(db: &Db, me: Own) -> Result<Option<String>, DbError> {
    let path: Option<String> = sqlx::query_scalar("SELECT public.own_video_file($1, $2)")
        .bind(me.id)
        .bind(me.session)
        .fetch_one(db)
        .await?;
    Ok(path.filter(|path| !path.is_empty()))
}

async fn watch(cx: Cx, me: Me, _: Request) -> Result<Response, Refusal> {
    let path = private_path(&cx.db, me.own()).await?.ok_or(missing())?;
    let url = sign_teacher_video(&cx, &path).await;
    let url = url.filter(|url| !url.is_empty()).ok_or(ApiError::new(
        code!("video_store_failed"),
        StatusCode::BAD_GATEWAY,
    ))?;
    Ok(not_stored(
        StatusCode::OK,
        json!({ "url": url, "expiresIn": 600 }),
    ))
}

/// The `videoVersion` the form was loaded with; anything but digits is none, which is a conflict where there is a video.
fn version(text: &str) -> Option<f64> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| from_text(text))
}

async fn remove(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let base = version(&asked_for(request.uri(), "base"));
    let expected = asked_for(request.uri(), "tp");
    if expected.is_empty() {
        return Err(ApiError::bad_request().into());
    }
    let changed = || {
        let body = json!({ "error": "video_changed" });
        refused(StatusCode::CONFLICT, &body)
    };
    // ⛔ A form loaded as another account never removes this one's video. This only answers sooner: the removal looks again under its lock.
    if teacher_profile_id(&cx.db, me.id).await?.as_deref() != Some(expected.as_str()) {
        return Ok(changed());
    }
    let own = cx.clone();
    cx.db
        .run_to_end(async move {
            match delete_teacher_video(&own, me.id, base, &expected).await {
                Ok(Some(video)) => Ok(Json(json!({ "ok": true, "video": video })).into_response()),
                Ok(None) => Err(missing().into()),
                Err(SaveError::VideoConflict) => Ok(changed()),
                Err(other) => Err(unexpected(other)),
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_digits() {
        assert_eq!(version("3"), Some(3.0));
        assert_eq!(version("007"), Some(7.0));
        assert_eq!(version(&"9".repeat(400)), Some(f64::INFINITY));
        for text in ["", "abc", "-1", "+1", "1.0", " 1", "1\n", "１"] {
            assert_eq!(version(text), None, "{text:?}");
        }
    }
}
