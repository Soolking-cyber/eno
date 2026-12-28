//! `src/lib/teachers/writer-verified.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::business_verification::{VerificationFacts, is_business_verified};
use eno_base::compliance_account_state::VerificationStatus;
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_trust::compliance_recompute_verification::verification_status_for_decision;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What a teacher is told about who writes to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WriterVerified {
    Business,
    Identity,
    Unverified,
}

/// ⛔ Read from the identity rows, never from the copy on the profile. A business badge stands for itself, whatever the identity says,
/// unless that was revoked.
///
/// # Errors
/// A read fails, or `profile_id` is no id.
pub async fn writer_verified(db: &Db, profile_id: &str) -> Result<WriterVerified, DbError> {
    let id = Uuid::parse_str(profile_id).map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
    let now = DbTime::now();
    let identity = verification_status_for_decision(db, id, now).await?;
    if !identity.can_message() {
        return Ok(WriterVerified::Unverified);
    }
    let shop: Option<VerificationFacts> = sqlx::query_as(
        r#"SELECT s.name, s."legalName", s."legalAddress", s."idNumber", s."taxCode", s."taxCheckedAt", s."taxRegisteredName", s."taxActive",
                  s."verifiedIdentityHash", s."verifiedUntil"
             FROM "Profile" p JOIN "Seller" s ON s."ownerId" = p.id WHERE p.id = $1 AND p."accountType" = 'business'"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(
        if shop.is_some_and(|shop| is_business_verified(&shop, now)) {
            WriterVerified::Business
        } else if identity == VerificationStatus::Verified {
            WriterVerified::Identity
        } else {
            WriterVerified::Unverified
        },
    )
}
