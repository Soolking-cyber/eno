//! `src/lib/released-charge-gate.ts`; unit `shared:lib#44`, note `shared-lib-44.md`.
//!
//! Posting after an admin released a scam hold. The confirmed charge stays on the record, so such a shop may post again, but holds at most
//! [`RELEASED_CHARGE_MAX_ACTIVE`] active listings while a released charge stands. A charge still on hold blocks as before.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::enforcement_machine::RESTRICTED_SCORE;
use eno_base::trust_math::{SCAM_RELEASE_PREFIX, ScamCharge, ScamStage};
use eno_core::cx::Error;
use eno_db::{Db, DbError};
use uuid::Uuid;

use crate::released_charge_copy::RELEASED_CHARGE_MAX_ACTIVE;
use crate::trust::compute_trust_v2;

/// The account's half. A sync asks once and counts for each listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleasedChargeStanding {
    /// The refusal of the restricted tier does not apply: only released charges stand, and without them the score is high enough.
    pub waives_restricted: bool,
    pub limit: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleasedChargeGate {
    pub waives_restricted: bool,
    pub limit: i64,
    /// Listings of the shop in status `active`, hidden ones included.
    pub active: i64,
    /// How many more may become active. 0 refuses the next one.
    pub remaining: i64,
}

/// `None`: no released charge stands and the ordinary rules hold. An error must refuse, never let a listing through.
pub async fn released_charge_standing(
    db: &Db,
    owner: Option<Uuid>,
) -> Result<Option<ReleasedChargeStanding>, Error> {
    let Some(owner) = owner else { return Ok(None) };
    // One cheap read for nearly everybody: without a release there is nothing to work out.
    if !was_ever_released(db, owner).await? {
        return Ok(None);
    }
    let trust = compute_trust_v2(db, owner)
        .await
        .map_err(|error| Error::Other(format!("the trust of a released account: {error:?}")))?;
    Ok(trust.and_then(|trust| {
        standing(
            &trust.inputs.scam_charges,
            trust.inputs.score_without_released_scams,
        )
    }))
}

async fn was_ever_released(db: &Db, owner: Uuid) -> Result<bool, DbError> {
    let found = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TrustEvent" WHERE "subjectProfileId" = $1 AND "type" = 'manual_adjust' AND "reason" LIKE $2 || '%')"#,
    )
    .bind(owner)
    .bind(SCAM_RELEASE_PREFIX)
    .fetch_one(db)
    .await?;
    Ok(found)
}

fn standing(charges: &[ScamCharge], score_without_released: i32) -> Option<ReleasedChargeStanding> {
    let released = |charge: &ScamCharge| charge.stage == ScamStage::Released;
    charges
        .iter()
        .any(released)
        .then(|| ReleasedChargeStanding {
            waives_restricted: charges.iter().all(released)
                && score_without_released >= RESTRICTED_SCORE,
            limit: RELEASED_CHARGE_MAX_ACTIVE,
        })
}

pub async fn released_charge_gate_for(
    db: &Db,
    s: ReleasedChargeStanding,
    seller_id: &str,
) -> Result<ReleasedChargeGate, DbError> {
    let active: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Listing" WHERE "sellerId" = $1 AND "status" = 'active'"#,
    )
    .bind(seller_id)
    .fetch_one(db)
    .await?;
    Ok(ReleasedChargeGate {
        waives_restricted: s.waives_restricted,
        limit: s.limit,
        active,
        remaining: (s.limit - active).max(0),
    })
}

/// What a create, a relist and a confirm ask.
pub async fn released_charge_gate(
    db: &Db,
    owner: Option<Uuid>,
    seller_id: &str,
) -> Result<Option<ReleasedChargeGate>, Error> {
    match released_charge_standing(db, owner).await? {
        None => Ok(None),
        Some(standing) => Ok(Some(
            released_charge_gate_for(db, standing, seller_id).await?,
        )),
    }
}

#[cfg(test)]
#[path = "released_charge_gate_tests.rs"]
mod tests;
