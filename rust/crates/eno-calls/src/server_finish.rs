//! `src/lib/calls/server/finish.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::calls_card_text::RING_OVER_TEXT;
use eno_base::calls_types::{CallEndReason, CallState};
use eno_core::cx::Cx;

use crate::server_cards::{replace_ring_push, write_call_record};
use crate::server_relay::revoke_relay_credential;
use crate::server_session::EndedCallRow;

/// What every ended call owes, after the change is saved: both logins for the relay are taken back, the thread gets its line, and a call
/// that ended while it rang leaves no "Incoming call" on a lock screen.
///
/// Never fails. Run it after the answer (`Db::spawn_tracked`), so that a slow relay does not keep the person who hung up waiting.
pub async fn after_call_ended(app: &Cx, before: EndedCallRow, reason: CallEndReason) {
    let row = &before.row;
    let take_back =
        |login| revoke_relay_credential(app, row.relay_provider, Option::as_deref(login));
    tokio::join!(
        take_back(&row.caller_relay_user),
        take_back(&row.callee_relay_user)
    );
    let replaced = write_call_record(app, &before, reason).await;
    if row.state == CallState::Ringing && !replaced {
        // After a block no name survives.
        let named = reason != CallEndReason::Blocked;
        replace_ring_push(app, row, RING_OVER_TEXT, named).await;
    }
}
