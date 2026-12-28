//! `src/lib/compliance/recompute-verification.ts`; unit `shared:lib/compliance#2`, note `shared-lib_compliance-2.md`.
//!
//! The status on a profile is a copy of what its identity rows say. This is the one place that writes it.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::compliance_account_state::VerificationStatus;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, sqlx};
use uuid::Uuid;

pub use crate::compliance_derive_verification::derive_verification;
use crate::compliance_derive_verification::{VerificationRow, as_status};
pub use crate::compliance_identity_effects::IdentitySideEffects;
use crate::compliance_identity_effects::{IdentityEffects, apply_identity_effects};
use crate::compliance_identity_holds::release_identity_holds;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub from: VerificationStatus,
    pub to: VerificationStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecomputeResult {
    /// What the profile says now. After a refused step that is still the old status.
    pub status: VerificationStatus,
    pub source_id: Option<String>,
    pub changed: bool,
    pub illegal_transition: Option<Transition>,
    pub effects: Option<IdentityEffects>,
}

/// Reads the rows again, writes the status if it moved, releases what waited for a verified owner and brings trust and the teacher's mark up
/// to date. Neither of the last two can undo the status.
pub async fn recompute_verification(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    profile_id: Uuid,
    now: DbTime,
) -> Result<RecomputeResult, DbError> {
    let (mut result, derived) = recompute_cache(&ctx.db, profile_id, now).await?;
    if derived == VerificationStatus::Verified && result.status == VerificationStatus::Verified {
        match release_identity_holds(ctx, profile_id).await {
            Ok(0) => {}
            Ok(released) => {
                tracing::info!(profile = %profile_id, released, "[recompute-verification] released identity holds");
            }
            Err(error) => {
                tracing::error!(profile = %profile_id, %error, "[recompute-verification] identity-hold release failed");
            }
        }
    }
    result.effects = Some(apply_identity_effects(ctx, fx, profile_id, derived, now).await);
    Ok(result)
}

type RowCells = (
    String,
    String,
    String,
    String,
    Option<DbTime>,
    Option<DbTime>,
    Option<String>,
);

/// The newest first; the id decides between two of one moment.
async fn rows_of(db: &Db, profile: Uuid) -> Result<Vec<VerificationRow>, DbError> {
    let rows = sqlx::query_as::<_, RowCells>(
        r#"SELECT id, tier, method, status, "decidedAt", "documentExpiresAt", "assuranceLevel" FROM identity_verifications
            WHERE "profileId" = $1 ORDER BY "submittedAt" DESC, id"#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    let row = |cells: RowCells| {
        let (id, tier, method, status, decided_at, document_expires_at, assurance_level) = cells;
        VerificationRow {
            id,
            tier,
            method,
            status,
            decided_at,
            document_expires_at,
            assurance_level,
        }
    };
    Ok(rows.into_iter().map(row).collect())
}

pub(crate) async fn recompute_cache(
    db: &Db,
    profile: Uuid,
    now: DbTime,
) -> Result<(RecomputeResult, VerificationStatus), DbError> {
    let rows = rows_of(db, profile).await?;
    let (status, source) = derive_verification(&rows, now);
    let cached: Option<String> =
        sqlx::query_scalar(r#"SELECT "verificationStatus" FROM "Profile" WHERE id = $1"#)
            .bind(profile)
            .fetch_optional(db)
            .await?;
    let from = cached
        .as_deref()
        .and_then(as_status)
        .unwrap_or(VerificationStatus::Unverified);
    let mut result = RecomputeResult {
        status,
        source_id: source.map(|row| row.id.clone()),
        changed: false,
        illegal_transition: None,
        effects: None,
    };
    if from == status {
        return Ok((result, status));
    }
    if !from.can_transition(status) {
        tracing::error!(%profile, from = from.as_str(), to = status.as_str(), source = result.source_id, "[recompute-verification] illegal transition");
        result.status = from;
        result.illegal_transition = Some(Transition { from, to: status });
        return Ok((result, status));
    }
    let verified_at = source
        .filter(|_| status == VerificationStatus::Verified)
        .and_then(|row| row.decided_at);
    let written = sqlx::query(
        r#"UPDATE "Profile" SET "verificationStatus" = $2, "verificationTier" = $3, "verificationMethod" = $4, "verifiedAt" = $5,
               "updatedAt" = $6 WHERE id = $1"#,
    )
    .bind(profile)
    .bind(status.as_str())
    .bind(source.map(|row| row.tier.as_str()))
    .bind(source.map(|row| row.method.as_str()))
    .bind(verified_at)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    // Prisma's `update` throws for a missing row.
    if written.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    result.changed = true;
    Ok((result, status))
}

/// From the rows, never from the copy on the profile: for a decision that must not trust a stale one.
pub async fn verification_status_for_decision(
    db: &Db,
    owner: Uuid,
    now: DbTime,
) -> Result<VerificationStatus, DbError> {
    Ok(derive_verification(&rows_of(db, owner).await?, now).0)
}
