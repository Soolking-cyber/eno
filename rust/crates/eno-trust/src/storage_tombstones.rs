//! `src/lib/core/storage-tombstones.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! Others also import `TOMBSTONE_GRACE_MS`.

use eno_db::Tx;

use eno_core::cx::Cx;

use eno_core::cx::Error;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TombstoneReason {
    #[serde(rename = "account_deleted")]
    AccountDeleted,
    #[serde(rename = "visa_document_replaced")]
    VisaDocumentReplaced,
    #[serde(rename = "visa_application_deleted")]
    VisaApplicationDeleted,
    #[serde(rename = "visa_upload_intent")]
    VisaUploadIntent,
    #[serde(rename = "verification_doc_orphaned")]
    VerificationDocOrphaned,
    #[serde(rename = "kyc_capture_intent")]
    KycCaptureIntent,
    #[serde(rename = "teacher_cv_replaced")]
    TeacherCvReplaced,
    #[serde(rename = "teacher_profile_deleted")]
    TeacherProfileDeleted,
    #[serde(rename = "listing_retention_expired")]
    ListingRetentionExpired,
    #[serde(rename = "dead_stock")]
    DeadStock,
    #[serde(rename = "listing_photo_stripped")]
    ListingPhotoStripped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TombstoneRef {
    pub bucket: String,
    pub path: String,
}

/// Signed from the TypeScript: the note does not name it.
pub async fn clear_tombstones(cx: &Cx, refs: &[TombstoneRef]) -> Result<f64, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn write_tombstones(
    cx: &Cx,
    tx: &mut Tx<'_>,
    refs: &[TombstoneRef],
    reason: &TombstoneReason,
    now: DbTime,
    opts: &Value,
) -> Result<f64, Error> {
    todo!()
}
