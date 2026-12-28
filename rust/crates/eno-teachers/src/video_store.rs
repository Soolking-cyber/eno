//! `src/lib/teachers/video-store.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! Moves a teacher's intro video between the public bucket and the private one: a copy first, and the old file goes after the commit.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_image::listing_object_key;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_core::supabase_admin::{LISTING_VIDEOS_BUCKET, TEACHER_VIDEOS_BUCKET, admin_storage};
use eno_db::{DbError, DbTime, sqlx};
use eno_fetch::storage::{Download, Upload};
use eno_trust::media::VIDEO_MAX_BYTES;
use eno_trust::storage_tombstones::TombstoneRef;
use eno_trust::video_owner::{record_video_owner, video_owner};
use serde_json::{Map, Value};

const LINK_SECONDS: u32 = 600;
/// A year: the name of a public video is never used again.
const PUBLIC_CACHE_SECONDS: u32 = 31_536_000;
/// The largest file moved. An upload has at most half of it.
const LARGEST: u64 = 2 * VIDEO_MAX_BYTES;

fn report(op: &str, bucket: Option<&str>, error: &Error) {
    let error = ErrorInfo {
        name: Some("StorageError".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    let mut context = Map::from_iter([("op".to_owned(), Value::from(op))]);
    context.extend(bucket.map(|bucket| ("bucket".to_owned(), Value::from(bucket))));
    log_error(error, context);
}

/// The ending of a file name; `mp4` for any other.
fn ext_of(path: &str) -> &'static str {
    let ending = path.rsplit_once('.').map_or("", |(_, ending)| ending);
    ["webm", "mov"]
        .into_iter()
        .find(|known| ending.eq_ignore_ascii_case(known))
        .unwrap_or("mp4")
}

/// The name of a public video of ours, from the one spelling of its address that counts.
fn public_key(cx: &Cx, url: &str) -> Option<String> {
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    let object = listing_object_key(url, host)?;
    (object.bucket == LISTING_VIDEOS_BUCKET).then_some(object.key)
}

/// Whether this account uploaded the video. `false` also when nobody knows any more: the record lives two days.
pub async fn owns_public_video(cx: &Cx, url: &str, profile_id: &str) -> bool {
    let Some(key) = public_key(cx, url) else {
        return false;
    };
    matches!(video_owner(cx, &key).await, Ok(Some(owner)) if owner == profile_id)
}

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes)
}

/// A new name under the teacher's own id. `None` when the system gives no random bytes, where TypeScript throws.
#[must_use]
pub fn private_video_path_for(profile_id: &str, src: &str) -> Option<String> {
    let id = uuid::Builder::from_random_bytes(random()?).into_uuid();
    Some(format!("{profile_id}/{id}.{}", ext_of(src)))
}

/// A new name as an upload gets it. `None` as in [`private_video_path_for`].
#[must_use]
pub fn public_video_key_for(src: &str) -> Option<String> {
    let id = u32::from_be_bytes(random()?);
    let now = DbTime::now().millis();
    Some(format!("{now}-{id:08x}.{}", ext_of(src)))
}

async fn copy(
    cx: &Cx,
    (from, path): (&str, &str),
    (to, key): (&str, &str),
    cache_seconds: u32,
    op: &str,
) -> bool {
    let read = async {
        let most = usize::try_from(LARGEST).unwrap_or(usize::MAX);
        let storage = admin_storage(cx.storage.as_ref())?;
        let reply = storage.bucket(from).download(path, most).await?;
        // What the store keeps as its type is what it said the type was.
        let kind = reply
            .header("content-type")
            .unwrap_or("application/octet-stream")
            .to_owned();
        let body = reply.bytes().await?;
        Ok::<_, Error>((storage, kind, body))
    };
    let (storage, content_type, body) = match read.await {
        Ok(read) => read,
        Err(error) => {
            report("teachers.video.download", Some(from), &error);
            return false;
        }
    };
    let how = Upload {
        content_type: &content_type,
        cache_seconds,
        upsert: false,
    };
    match storage.bucket(to).upload(key, body, how).await {
        Ok(()) => true,
        Err(error) => {
            report(op, None, &error.into());
            false
        }
    }
}

/// `path` is a new name of [`private_video_path_for`]. `false` when there is no copy; the public file stays in any case.
pub async fn copy_public_video_to_private(cx: &Cx, url: &str, path: &str) -> bool {
    let Some(key) = public_key(cx, url) else {
        return false;
    };
    to_private(cx, &key, path).await
}

pub(crate) async fn to_private(cx: &Cx, key: &str, path: &str) -> bool {
    let (from, to) = ((LISTING_VIDEOS_BUCKET, key), (TEACHER_VIDEOS_BUCKET, path));
    // Never in a cache for longer than its link.
    copy(cx, from, to, 0, "teachers.video.toPrivate").await
}

/// `key` is a new name of [`public_video_key_for`]. The public address, or `None` when there is no copy. The teacher is noted as the one who
/// uploaded it, so that it can be made private again.
pub async fn copy_private_video_to_public(
    cx: &Cx,
    path: &str,
    key: &str,
    profile_id: &str,
) -> Option<String> {
    let url = to_public(cx, path, key).await?;
    // It logs its own failure, and the copy stands without it.
    let _ = record_video_owner(cx, key, profile_id).await;
    Some(url)
}

pub(crate) async fn to_public(cx: &Cx, path: &str, key: &str) -> Option<String> {
    let (from, to) = ((TEACHER_VIDEOS_BUCKET, path), (LISTING_VIDEOS_BUCKET, key));
    let copied = copy(
        cx,
        from,
        to,
        PUBLIC_CACHE_SECONDS,
        "teachers.video.toPublic",
    )
    .await;
    let storage = cx.storage.as_ref().filter(|_| copied)?;
    Some(storage.bucket(LISTING_VIDEOS_BUCKET).public_url(key))
}

/// A link to a private video for ten minutes. The caller has checked that this person may see it.
pub async fn sign_teacher_video(cx: &Cx, path: &str) -> Option<String> {
    let signed = async {
        let bucket = admin_storage(cx.storage.as_ref())?.bucket(TEACHER_VIDEOS_BUCKET);
        let link = bucket.signed_url(path, LINK_SECONDS, Download::Show);
        Ok::<_, Error>(link.await?)
    };
    signed
        .await
        .inspect_err(|error| report("teachers.video.sign", None, error))
        .ok()
}

/// Deletes the private videos no profile has any more and answers which: their notes for deletion can go. After a failure none, so that all of
/// them are tried again.
///
/// # Errors
/// The database's: without its answer nothing is deleted.
pub async fn remove_unreferenced_private_videos(
    cx: &Cx,
    paths: &[String],
) -> Result<Vec<TombstoneRef>, DbError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let still: Vec<String> = sqlx::query_scalar(
        r#"SELECT "videoPath" FROM "TeacherPrivate" WHERE "videoPath" = ANY($1)"#,
    )
    .bind(paths)
    .fetch_all(&cx.db)
    .await?;
    let gone: Vec<&String> = paths.iter().filter(|path| !still.contains(path)).collect();
    if gone.is_empty() {
        return Ok(Vec::new());
    }
    let removed = async {
        let bucket = admin_storage(cx.storage.as_ref())?.bucket(TEACHER_VIDEOS_BUCKET);
        bucket.remove(&gone, &mut Vec::new()).await?;
        Ok::<_, Error>(())
    };
    if let Err(error) = removed.await {
        report("teachers.video.removePrivate", None, &error);
        return Ok(Vec::new());
    }
    let tombstone = |path: &String| TombstoneRef {
        bucket: TEACHER_VIDEOS_BUCKET.to_owned(),
        path: path.clone(),
    };
    Ok(gone.into_iter().map(tombstone).collect())
}

#[cfg(test)]
#[path = "video_store_tests.rs"]
mod tests;
