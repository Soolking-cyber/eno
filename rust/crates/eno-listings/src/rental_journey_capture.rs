//! `src/lib/rental-journey-capture.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! A row exists only when the tab-session exists (it was created with analytics consent) and the request passes the same gate: consent
//! now, not a crawler, not staff.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{district_query::districts, outcome_contract::is_session_id};
use eno_core::outcome_store::session_started_at;
use eno_db::{Db, DbError};
use serde_json::Value;

use crate::rent_check::RENT_CHECK_KINDS;

/// `ACTION_CREDIT_WINDOW_MS` of `outcome-cohorts.ts`, whose Rust file belongs to another unit and has no such constant yet.
pub const ACTION_CREDIT_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

pub const JOURNEY_EVENT_KINDS: [&str; 3] =
    ["empty_result", "alternative_opened", "requirement_saved"];

/// What the request is allowed to store. `outcome_capture` uses the same one.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub consent: bool,
    pub bot: bool,
    pub staff: bool,
}

/// What a beacon did. A journey event is never `Purged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeaconStatus {
    Recorded,
    Skipped,
    Purged,
    Invalid,
}

/// The `sid` of a beacon's body, if it is one.
#[must_use]
pub fn session_id(body: &Value) -> Option<&str> {
    body.get("sid")?.as_str().filter(|sid| is_session_id(sid))
}

fn is_district_slug(slug: &str) -> bool {
    slug != "all" && districts().iter().any(|district| district.slug == slug)
}

pub async fn handle_journey_beacon(
    db: &Db,
    body: &Value,
    gate: Gate,
    now_ms: i64,
) -> Result<BeaconStatus, DbError> {
    let text = |name: &str| body.get(name).and_then(Value::as_str);
    let kind = text("kind").filter(|kind| JOURNEY_EVENT_KINDS.contains(kind));
    let district = text("district").unwrap_or_default();
    let band = text("band").unwrap_or_default();
    let (Some(sid), Some(kind)) = (session_id(body), kind) else {
        return Ok(BeaconStatus::Invalid);
    };
    if !district.is_empty() && !is_district_slug(district)
        || !band.is_empty() && !RENT_CHECK_KINDS.contains(&band)
    {
        return Ok(BeaconStatus::Invalid);
    }
    if !gate.consent || gate.bot || gate.staff {
        return Ok(BeaconStatus::Skipped);
    }
    // Not bounded by the 24 hours of action credit, but a session that does not exist cannot carry an event.
    let started = session_started_at(db, sid).await?;
    let open = started.is_some_and(|started| {
        now_ms >= started && now_ms <= started.saturating_add(7 * ACTION_CREDIT_WINDOW_MS)
    });
    if !open {
        return Ok(BeaconStatus::Skipped);
    }
    let done = sqlx::query(
        "INSERT INTO rental_journey_event (session_id, kind, district, band) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
    )
    .bind(sid)
    .bind(kind)
    .bind(district)
    .bind(band)
    .execute(db.one_write())
    .await?;
    Ok(if done.rows_affected() > 0 {
        BeaconStatus::Recorded
    } else {
        BeaconStatus::Skipped
    })
}
