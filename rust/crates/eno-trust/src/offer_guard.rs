//! `src/lib/offer-guard.ts`; unit `shared:lib#35`, note `shared-lib-35.md`.
//!
//! Offers on listings with a fixed price. The screens have no such button, so a few are strays from an old tab and many are abuse.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_db::Db;
use uuid::Uuid;

use crate::trust::{EventKind, EventMeta, apply_trust_event};

/// Free attempts before a penalty.
const GRACE: i64 = 2;
/// Trust points.
const PENALTY: i32 = 3;
const WINDOW: Duration = Duration::from_secs(24 * 60 * 60);
const PENALTY_COOLDOWN: Duration = Duration::from_secs(60 * 60);

/// Counts one refused offer of this buyer and, past the grace, takes trust points, at most once an hour. The caller awaits it before its
/// 409. It never fails a request: an error is logged, and a database in trouble punishes nobody.
///
/// ⛔ The count is for the buyer, not for a listing. The day starts again with each
/// attempt.
pub async fn record_fixed_price_offer_attempt(db: &Db, buyer: Uuid) {
    let penalise = async || {
        // People read this reason in the export of their data.
        let why = EventMeta::because("nonneg_offer_spam");
        apply_trust_event(db, buyer, EventKind::ManualAdjust, -PENALTY, why)
            .await
            .map(|_| ())
            .map_err(|error| format!("{error:?}"))
    };
    if let Err(error) = attempt(db, buyer, penalise).await {
        tracing::error!(%error, "[offer-guard] penalty");
    }
}

/// A penalty that fails leaves the hour claimed: this buyer gets none until it is over.
async fn attempt(
    db: &Db,
    buyer: Uuid,
    penalise: impl AsyncFnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let kv = db.kv();
    let count = kv
        .incr_by(&format!("nonneg-offer:{buyer}"), 1, Some(WINDOW))
        .await
        .map_err(|e| e.to_string())?;
    if count <= GRACE {
        return Ok(());
    }
    let claimed = kv
        .set_if_absent(
            &format!("nonneg-offer-pen:{buyer}"),
            &"1",
            Some(PENALTY_COOLDOWN),
        )
        .await
        .map_err(|e| e.to_string())?;
    if claimed { penalise().await } else { Ok(()) }
}

#[cfg(test)]
#[path = "offer_guard_tests.rs"]
mod tests;
