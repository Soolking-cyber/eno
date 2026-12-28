//! `src/lib/outcome-capture.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! A session exists only when analytics consent is in force on this request, the sender is no crawler and no staff browser, and the
//! request is same-origin (the route's check). Everything else stores nothing. Each statement stands alone, as in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

pub use eno_core::outcome_store::ActionKind;
use eno_core::outcome_store::{
    NewAction, NewSession, insert_action, insert_session, purge_profile_sessions, purge_session,
    session_started_at,
};
use eno_db::{Db, DbError};
use eno_listings::rental_journey_capture::{ACTION_CREDIT_WINDOW_MS, session_id};
pub use eno_listings::rental_journey_capture::{BeaconStatus, Gate};
use js_compat::text::utf16_truncate;
use serde_json::Value;
use uuid::Uuid;

use eno_base::languages::language_code;

use crate::outcome_channel::{LandingSignals, label_landing};

/// What proves a claim: the shop of the caller's own listing, or the caller's thread about it.
#[derive(Clone, Debug)]
pub struct Owned {
    pub seller_id: Option<String>,
    pub conversation_id: Option<String>,
}

/// `owns` says whether the claim is true for the signed-in caller; `profile` is that caller, asked for a withdrawal only.
pub async fn handle_beacon<F, Fut>(
    db: &Db,
    body: &Value,
    gate: Gate,
    owns: F,
    now_ms: i64,
    profile: Option<Uuid>,
) -> Result<BeaconStatus, DbError>
where
    F: FnOnce(ActionKind, String) -> Fut,
    Fut: Future<Output = Result<Option<Owned>, DbError>>,
{
    let text = |name: &str| body.get(name).and_then(Value::as_str);
    let cut = |name: &str, most: usize| text(name).map(|value| utf16_truncate(value, most));
    let sid = session_id(body);
    let op = text("op");
    // A withdrawal is always honoured, consent or not.
    if op == Some("revoke") {
        if let Some(sid) = sid {
            purge_session(db.one_write(), sid).await?;
        }
        if let Some(profile) = profile {
            purge_profile_sessions(db.one_write(), profile, false).await?;
        }
        return Ok(if sid.is_some() || profile.is_some() {
            BeaconStatus::Purged
        } else {
            BeaconStatus::Invalid
        });
    }
    let Some(sid) = sid else {
        return Ok(BeaconStatus::Invalid);
    };
    if !gate.consent || gate.bot || gate.staff {
        return Ok(BeaconStatus::Skipped);
    }
    match op {
        Some("landing") => {
            let signals = LandingSignals {
                ref_host: cut("refHost", 120),
                utm_source: cut("utmSource", 60),
                utm_medium: cut("utmMedium", 60),
                ad_click_id: Some(body.get("adClickId") == Some(&Value::Bool(true))),
            };
            let path = cut("path", 200);
            let html_lang = cut("lang", 12);
            let labels = label_landing(&signals, path.as_deref(), html_lang.as_deref());
            let session = NewSession {
                id: sid,
                channel: labels.channel,
                family: labels.family,
                lang: language_code(labels.lang),
                market: labels.market,
            };
            Ok(if insert_session(db.one_write(), &session).await? {
                BeaconStatus::Recorded
            } else {
                BeaconStatus::Skipped
            })
        }
        Some("action") => {
            let kind = match text("kind") {
                Some("listing") => Some(ActionKind::Listing),
                Some("contact") => Some(ActionKind::Contact),
                _ => None,
            };
            // Cut first, then checked, as TypeScript does.
            let listing_id = cut("listingId", 60).filter(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            });
            let (Some(kind), Some(listing_id)) = (kind, listing_id) else {
                return Ok(BeaconStatus::Invalid);
            };
            let started = session_started_at(db, sid).await?;
            let open = started.is_some_and(|started| {
                now_ms >= started && now_ms <= started.saturating_add(ACTION_CREDIT_WINDOW_MS)
            });
            if !open {
                return Ok(BeaconStatus::Skipped);
            }
            let Some(own) = owns(kind, listing_id.clone()).await? else {
                return Ok(BeaconStatus::Skipped);
            };
            let action = NewAction {
                session_id: sid,
                kind,
                listing_id: &listing_id,
                conversation_id: own.conversation_id.as_deref(),
                seller_id: own.seller_id.as_deref(),
            };
            insert_action(db.one_write(), &action).await?;
            Ok(BeaconStatus::Recorded)
        }
        _ => Ok(BeaconStatus::Invalid),
    }
}
