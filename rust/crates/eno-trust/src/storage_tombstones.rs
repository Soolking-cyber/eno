//! `src/lib/core/storage-tombstones.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! A tombstone says that a stored file is to be deleted once nothing names it. It is written before the row that names the file goes, in the
//! same transaction where there is one, so a deletion that fails half way is finished by the nightly sweep. Whoever finishes a file at once
//! clears its tombstone.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::{Cx, Error};
use eno_db::sqlx;
use eno_db::{DbError, DbTime, Tx, cuid};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// ⚠️ What every tombstone waits. Without it the sweep could delete a file just before the row that names it is committed, or drop the
/// tombstone of a file whose row is about to go.
pub const TOMBSTONE_GRACE_MS: i64 = 60 * 60 * 1000;

/// A `DELETE` takes this many files.
const CLEAR_AT_ONCE: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TombstoneReason {
    AccountDeleted,
    VisaDocumentReplaced,
    VisaApplicationDeleted,
    VisaUploadIntent,
    VerificationDocOrphaned,
    KycCaptureIntent,
    TeacherCvReplaced,
    TeacherProfileDeleted,
    ListingRetentionExpired,
    DeadStock,
    /// A copy made before its save commits.
    TeacherVideoPending,
    TeacherVideoReplaced,
    TeacherCvPending,
    /// A picture fetched for an import, until a listing holds it.
    ListingImageRehostPending,
    EvidenceUploadPending,
    /// Kept for 180 days, so that the photo can be put back.
    ListingPhotoStripped,
}

impl TombstoneReason {
    /// As it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AccountDeleted => "account_deleted",
            Self::VisaDocumentReplaced => "visa_document_replaced",
            Self::VisaApplicationDeleted => "visa_application_deleted",
            Self::VisaUploadIntent => "visa_upload_intent",
            Self::VerificationDocOrphaned => "verification_doc_orphaned",
            Self::KycCaptureIntent => "kyc_capture_intent",
            Self::TeacherCvReplaced => "teacher_cv_replaced",
            Self::TeacherProfileDeleted => "teacher_profile_deleted",
            Self::ListingRetentionExpired => "listing_retention_expired",
            Self::DeadStock => "dead_stock",
            Self::TeacherVideoPending => "teacher_video_pending",
            Self::TeacherVideoReplaced => "teacher_video_replaced",
            Self::TeacherCvPending => "teacher_cv_pending",
            Self::ListingImageRehostPending => "listing_image_rehost_pending",
            Self::EvidenceUploadPending => "evidence_upload_pending",
            Self::ListingPhotoStripped => "listing_photo_stripped",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TombstoneRef {
    pub bucket: String,
    pub path: String,
}

/// The two columns of the refs.
fn columns<'a>(refs: impl IntoIterator<Item = &'a TombstoneRef>) -> (Vec<&'a str>, Vec<&'a str>) {
    refs.into_iter()
        .map(|r| (r.bucket.as_str(), r.path.as_str()))
        .unzip()
}

/// These files are finished: gone, or somebody else's. How many tombstones went.
///
/// # Errors
/// The database's; the files of earlier hundreds are cleared then.
pub async fn clear_tombstones(cx: &Cx, refs: &[TombstoneRef]) -> Result<f64, Error> {
    let mut cleared = 0.0;
    for some in refs.chunks(CLEAR_AT_ONCE) {
        let (buckets, paths) = columns(some);
        let done = sqlx::query(
            r#"DELETE FROM "StorageTombstone"
                WHERE ("bucket", "path") IN (SELECT * FROM unnest($1::text[], $2::text[]))"#,
        )
        .bind(buckets)
        .bind(paths)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
        cleared += done.rows_affected() as f64;
    }
    Ok(cleared)
}

/// Writes them, and renews those that are there: the new reason, a new clock, no attempts. An empty bucket or path is passed over, a file
/// named twice counts once. `opts.graceMs`: a longer wait than [`TOMBSTONE_GRACE_MS`], never a shorter one. How many were written or renewed.
///
/// ⚠️ One statement: between an insert and an update of its own, the sweep could drop the old row.
///
/// # Errors
/// The database's, and a wait past the end of time.
pub async fn write_tombstones(
    _: &Cx,
    tx: &mut Tx<'_>,
    refs: &[TombstoneRef],
    reason: &TombstoneReason,
    now: DbTime,
    opts: &Value,
) -> Result<f64, Error> {
    let mut seen = std::collections::HashSet::new();
    let refs = refs
        .iter()
        .filter(|r| !r.bucket.is_empty() && !r.path.is_empty() && seen.insert(*r));
    let (buckets, paths) = columns(refs);
    if buckets.is_empty() {
        return Ok(0.0);
    }
    let asked = opts.get("graceMs").and_then(Value::as_f64);
    let grace = TOMBSTONE_GRACE_MS.max(asked.unwrap_or_default() as i64);
    let not_before = now
        .millis()
        .checked_add(grace)
        .and_then(DbTime::from_millis)
        .ok_or_else(|| Error::Other("a tombstone past the end of time".to_owned()))?;
    let ids: Vec<String> = buckets.iter().map(|_| cuid()).collect();
    let done = sqlx::query(
        r#"INSERT INTO "StorageTombstone" ("id", "bucket", "path", "reason", "notBefore")
           SELECT r.id, r.bucket, r.path, $4, $5 FROM unnest($1::text[], $2::text[], $3::text[]) AS r(id, bucket, path)
           ON CONFLICT ("bucket", "path") DO UPDATE
              SET "reason" = excluded."reason", "notBefore" = excluded."notBefore", "lastError" = NULL, "attempts" = 0"#,
    )
    .bind(ids)
    .bind(buckets)
    .bind(paths)
    .bind(reason.as_str())
    .bind(not_before)
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;
    Ok(done.rows_affected() as f64)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "storage_tests.rs"]
mod tests;
