//! `src/lib/teachers/photo-verdict.ts`; unit `shared:lib/teachers#5`, note `shared-lib_teachers-5.md`.
//!
//! The verdict on a teacher's stored photo: first an admin's "this photo is fine", then the remembered verdict, then the check itself.
//! ⛔ "Could not check" is never "your photo is wrong": it is [`PhotoCheckUnavailable`], and the caller says "try again".
//!
//! What is remembered is a cache, and a crash of the database empties it. Files of the bucket `listings` are never overwritten, so a
//! verdict by file name always speaks of the same bytes.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_ai::claude_first::GoogleGenAI;
use eno_base::listing_image::listing_object_key;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::teachers_photo_focus::photo_focus_y;
use eno_core::cx::Cx;
use eno_core::supabase_admin::LISTINGS_BUCKET;
use eno_db::{Db, DbError, DbTime, TxOptions, Window, sqlx};
use eno_photos::PhotoError;
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use js_compat::value::truthy;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::photo_check::{PhotoReason, PhotoVerdict, Pixels, check_teacher_photo};

/// `/privacy` says "up to 180 days".
const KEPT: Duration = Duration::from_secs(180 * 24 * 3600);
/// How long one refusal keeps the next from being recorded. No longer: a process that dies in between costs a day.
const CLAIMED: Duration = Duration::from_secs(24 * 3600);
/// The largest file read. An upload has at most 12 MB, and is stored smaller.
const LARGEST_PHOTO: usize = 25 * 1024 * 1024;

const OVERRIDE: &str = "teacher.photo.override";
const REFUSED: &str = "teacher.photo.refused";

/// Checks of all accounts together, a day. One for each door, so that nobody can use up the saves with the form's early check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoBudget {
    /// The form's early check.
    Check,
    Save,
    /// The job that looks again at the photos already on the site.
    Recheck,
}

impl PhotoBudget {
    fn limit(self) -> (&'static str, i32) {
        match self {
            Self::Check => ("teacher-photo-check-global", 3000),
            Self::Save => ("teacher-photo-save-global", 2000),
            Self::Recheck => ("teacher-photo-recheck-global", 1000),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PhotoResult {
    /// No AI is set up on this server.
    Off,
    /// `focus_y`: how the card cuts this photo. `None` when it is not tall, or no head was found.
    Ok {
        focus_y: Option<f64>,
    },
    Refused(PhotoReason),
}

/// It cannot be told now. The callers answer 503.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhotoCheckUnavailable {
    /// `not_a_listing_image`, `override_read`, `budget`, `download`, `decode`, `photo_process` or `model`.
    pub why: &'static str,
}

impl std::fmt::Display for PhotoCheckUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "photo_check_unavailable:{}", self.why)
    }
}

impl std::error::Error for PhotoCheckUnavailable {}

/// The version changes when something else is checked: then every remembered verdict is forgotten.
fn cache_key(key: &str) -> String {
    format!("teacher-photo:v1:{key}")
}

/// The file name of a photo in our bucket `listings`, `None` for any other address.
#[must_use]
pub fn teacher_photo_key(cx: &Cx, url: &str) -> Option<String> {
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    let object = listing_object_key(url, host)?;
    (object.bucket == LISTINGS_BUCKET).then_some(object.key)
}

/// Whether the audit log has this act for this account and photo.
async fn on_record(db: &Db, action: &str, person: Uuid, key: &str) -> Result<bool, DbError> {
    let found = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM public.compliance_audit
            WHERE action = $1 AND "subjectType" = 'profile' AND "subjectId" = $2 AND detail->'key' = to_jsonb($3::text))"#,
    )
    .bind(action)
    .bind(person.to_string())
    .bind(key)
    .fetch_one(db)
    .await?;
    Ok(found)
}

/// An admin said that this account's photo is fine.
///
/// # Errors
/// When the query fails.
pub async fn photo_overridden(db: &Db, person: Uuid, key: &str) -> Result<bool, DbError> {
    on_record(db, OVERRIDE, person, key).await
}

/// The remembered verdict. A failed read, or a value this file does not write, is none: the check runs then.
async fn cached_photo_verdict(db: &Db, key: &str) -> Option<PhotoResult> {
    let cached: Value = db.kv().get(&cache_key(key)).await.ok()??;
    let cached = cached.as_object()?;
    if truthy(cached.get("ok")) {
        let focus_y = cached.get("focusY").and_then(Value::as_f64);
        return Some(PhotoResult::Ok { focus_y });
    }
    let reason = cached.get("reason")?.as_str()?;
    [PhotoReason::NotPhoto, PhotoReason::NoFace]
        .into_iter()
        .find(|known| known.as_str() == reason)
        .map(PhotoResult::Refused)
}

/// The verdict on this account's photo. The file is read from storage, never through its public address.
///
/// ⛔ Run it inside `Db::run_to_end`: a visitor who leaves would stop a check that is already paid.
///
/// # Errors
/// When it cannot be told.
pub async fn teacher_photo_verdict(
    cx: &Cx,
    ai: Option<&GoogleGenAI>,
    pixels: &impl Pixels,
    person: Uuid,
    url: &str,
    budget: PhotoBudget,
) -> Result<PhotoResult, PhotoCheckUnavailable> {
    let unavailable = |why| PhotoCheckUnavailable { why };
    let Some(ai) = ai else {
        return Ok(PhotoResult::Off);
    };
    let key = teacher_photo_key(cx, url).ok_or(unavailable("not_a_listing_image"))?;
    let overridden = photo_overridden(&cx.db, person, &key).await;
    if overridden.map_err(|_| unavailable("override_read"))? {
        return Ok(PhotoResult::Ok { focus_y: None });
    }
    if let Some(cached) = cached_photo_verdict(&cx.db, &key).await {
        return Ok(cached);
    }
    let (name, a_day) = budget.limit();
    let counted = cx.db.rate_limit_strict(name, "all", a_day, Window::days(1));
    if !counted.await.success {
        return Err(unavailable("budget"));
    }
    let photo = download(cx, &key).await.ok_or(unavailable("download"))?;
    let jpeg = pixels.for_check(&photo).await;
    let jpeg = jpeg.map_err(|error| unavailable(not_drawn(&error)))?;
    let checked = check_teacher_photo(ai, &jpeg.bytes).await;
    let checked = checked.map_err(|_| unavailable("model"))?;

    let mut kept = Map::new();
    let result = match checked.verdict {
        PhotoVerdict::Ok { head } => {
            kept.insert("ok".to_owned(), true.into());
            let focus_y = photo_focus_y(head, jpeg.width, jpeg.height);
            if let Some(y) = focus_y {
                kept.insert("focusY".to_owned(), y.into());
            }
            PhotoResult::Ok {
                focus_y: focus_y.map(f64::from),
            }
        }
        PhotoVerdict::Refused(reason) => {
            kept.insert("ok".to_owned(), false.into());
            kept.insert("reason".to_owned(), reason.as_str().into());
            PhotoResult::Refused(reason)
        }
    };
    kept.insert("model".to_owned(), checked.model.into());
    kept.insert("at".to_owned(), DbTime::now().to_string().into());
    if let Err(error) = cx.db.kv().set(&cache_key(&key), &kept, Some(KEPT)).await {
        // The next save checks again.
        report(&error, "teachers.photo.cache");
    }
    Ok(result)
}

/// Neither is a refusal: the caller says "try again" to both.
const fn not_drawn(error: &PhotoError) -> &'static str {
    match error {
        PhotoError::Refused(_) => "decode",
        PhotoError::Unavailable(_) => "photo_process",
    }
}

async fn download(cx: &Cx, key: &str) -> Option<Vec<u8>> {
    let bucket = cx.storage.as_ref()?.bucket(LISTINGS_BUCKET);
    let reply = bucket.download(key, LARGEST_PHOTO).await.ok()?;
    reply.bytes().await.ok()
}

/// Records a refusal for the admins, whose "this photo is fine" needs it. Once for each account and photo: first a claim for a day, given
/// back when the record cannot be written. A failure is logged and swallowed.
pub async fn record_photo_refusal(db: &Db, person: Uuid, key: &str, reason: PhotoReason) {
    let claim = format!("teacher-photo:refused-logged:{person}:{key}");
    match db.kv().set_if_absent(&claim, &1, Some(CLAIMED)).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => return report(&error, "teachers.photo.refusal.claim"),
    }
    if let Err(error) = record(db, person, key, reason).await {
        report(&error, "teachers.photo.refusal.record");
        if let Err(error) = db.kv().delete(&claim).await {
            report(&error, "teachers.photo.refusal.release");
        }
    }
}

async fn record(db: &Db, person: Uuid, key: &str, reason: PhotoReason) -> Result<(), DbError> {
    // The claim only spaces the attempts: what is on record already is not written again.
    if on_record(db, REFUSED, person, key).await? {
        return Ok(());
    }
    let detail = json!({ "key": key, "reason": reason.as_str() });
    let options = TxOptions {
        wait: Duration::from_secs(1),
        ..TxOptions::default()
    };
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            // The whole audit log has one lock: this note must not queue in front of others.
            sqlx::query("SELECT set_config('lock_timeout', '1000ms', true)")
                .execute(&mut **tx)
                .await?;
            let person = person.to_string();
            let row = AuditInput {
                actor_type: ActorType::System,
                actor_id: None,
                actor_ip: None,
                action: REFUSED,
                subject_type: SubjectType::Profile,
                subject_id: &person,
                detail: &detail,
                legal_basis: None,
            };
            append_audit(tx, row).await
        })
    })
    .await
}

fn report(error: &DbError, op: &str) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

#[cfg(test)]
#[path = "photo_verdict_tests.rs"]
mod tests;
