//! `src/lib/calls/server/http.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! What the routes of calls share. The decisions are in `server_session` and `server_eligibility`.
//!
//! `boundedCapabilities` is [`capabilities_within_bound`]; `tabBody` had no caller.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header::CONTENT_LENGTH};
use eno_base::calls_types::{CallEndReason, CallRole, CallState};
use eno_base::utils::mask_email_handle;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, BodyFault, code, read_bytes};
use eno_trust::kyc_identity::verified_profile_ids;
use js_compat::{json, text::utf16_len};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::protocol::{PEER_END_REASONS, is_call_id, opaque_within_limit};
use crate::server_config::RelayProvider;
use crate::server_finish::after_call_ended;
use crate::server_relay::RelayGrant;
use crate::server_session::{CallSessionRow, EndInput, EndedCallRow, end_call, load_call, role_of};

/// What a phone needs to reach the relay. ⛔ With a password, so it has no `Debug`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayForClient {
    pub provider: RelayProvider,
    pub ice_servers: Vec<Value>,
    /// Always "relay": no phone may try without one.
    pub ice_transport_policy: &'static str,
    /// Milliseconds since 1970.
    pub expires_at: f64,
}

/// Who the other person is, for a call screen. A stranger must not pass for eno, so it says what is known of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerCard {
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub verified: bool,
    pub member_since: Option<String>,
    /// `buyer` or `seller`.
    pub side: Option<String>,
}

/// The call, and which side of it this person is.
///
/// # Errors
/// `not_found` for everybody else too: a refusal would say that there is such a call.
pub async fn participant_call(
    cx: &Cx,
    call_id: &str,
    person: Uuid,
) -> Result<(CallSessionRow, CallRole), ApiError> {
    let id = Uuid::try_parse(call_id)
        .ok()
        .filter(|_| is_call_id(call_id));
    let row = match id {
        Some(id) => load_call(cx, id).await.map_err(Error::from)?,
        None => None,
    };
    row.and_then(|row| role_of(&row, person).map(|role| (row, role)))
        .ok_or(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))
}

/// `buyer` is the buyer of the conversation, for the side.
///
/// # Errors
/// The database's.
pub async fn peer_card(
    db: &Db,
    peer: Option<Uuid>,
    buyer: Option<Uuid>,
) -> Result<PeerCard, Error> {
    /// Name, address (only where there is no name), picture, since when.
    type Row = (Option<String>, Option<String>, Option<String>, DbTime);

    let Some(peer) = peer else {
        return Ok(PeerCard {
            name: None,
            avatar_url: None,
            verified: false,
            member_since: None,
            side: None,
        });
    };
    let profile = async {
        let row: Option<Row> = sqlx::query_as(
            r#"SELECT c.name, c.email, p."avatarUrl", p."createdAt" FROM "Profile" p, public.called_in_a_notice(p.id) c WHERE p.id = $1"#,
        )
        .bind(peer)
        .fetch_optional(db)
        .await?;
        Ok::<_, DbError>(row)
    };
    // By the decisions alone: the login of this service may not read the papers. ⛔ All of them, a revoked one too.
    let ids = [peer];
    let (profile, verified) =
        tokio::try_join!(profile, verified_profile_ids(db, &ids, DbTime::now(), None))?;
    let verified = verified.contains(&peer);
    let side = buyer.map(|buyer| if buyer == peer { "buyer" } else { "seller" });
    let (name, avatar_url, member_since) = match profile {
        Some((name, email, avatar, since)) => (
            name.filter(|name| !name.is_empty())
                .or_else(|| mask_email_handle(email.as_deref())),
            avatar,
            Some(since.to_string()),
        ),
        None => (None, None, None),
    };
    Ok(PeerCard {
        name,
        avatar_url,
        verified,
        member_since,
        side: side.map(str::to_owned),
    })
}

/// A JSON body of at most `max_chars` UTF-16 units. Reading stops at three bytes for each, the most that UTF-8 needs for one.
///
/// # Errors
/// `bad_request`, whatever is wrong with the body, its length too.
pub async fn read_json_capped(
    headers: &HeaderMap,
    body: Body,
    max_chars: usize,
) -> Result<Value, ApiError> {
    let mut request = Request::new(body);
    if let Some(length) = headers.get(CONTENT_LENGTH) {
        request.headers_mut().insert(CONTENT_LENGTH, length.clone());
    }
    let bytes = read_bytes(request, max_chars.saturating_mul(3)).await;
    let bytes = bytes.map_err(|fault| match fault {
        // The visitor is gone. In TypeScript nobody catches it either.
        BodyFault::CutOff => ApiError::internal(),
        _ => ApiError::bad_request(),
    })?;
    // A byte-order mark stays, and is no JSON.
    let text = String::from_utf8_lossy(&bytes);
    if utf16_len(&text) > max_chars {
        return Err(ApiError::bad_request());
    }
    json::parse(&text).map_err(|_| ApiError::bad_request())
}

/// Whether a phone's report on what it can do is short enough to store and send on. None at all is fine.
#[must_use]
pub fn capabilities_within_bound(v: Option<&Value>) -> bool {
    v.is_none_or(opaque_within_limit)
}

/// ⛔ Without the handle, which could take the login back.
#[must_use]
pub fn relay_for_client(grant: &RelayGrant) -> RelayForClient {
    RelayForClient {
        provider: grant.provider,
        ice_servers: grant.ice_servers.clone(),
        ice_transport_policy: "relay",
        expires_at: grant.expires_at,
    }
}

/// For what an ended call owes, after the answer.
const AFTER: Duration = Duration::from_secs(15);

/// One of the two ends the call. Answers the row as it was, or `None` when it was over already.
///
/// While it rings, the caller's end is a cancel and the other's a decline, from any of their tabs. Once answered, each side can end it only
/// from the tab that is in the call, and for a reason a phone may give ([`PEER_END_REASONS`]); any other counts as a hang-up.
///
/// Goes on to its end when the visitor leaves: the logins of the relay must be taken back.
///
/// # Errors
/// `wrong_tab`, or the database's.
pub async fn end_by_participant(
    cx: &Cx,
    row: &CallSessionRow,
    role: CallRole,
    person: Uuid,
    tab_id: &str,
    claimed: CallEndReason,
) -> Result<Option<EndedCallRow>, ApiError> {
    let (own, row, tab) = (cx.clone(), row.clone(), tab_id.to_owned());
    let work = async move { Ok::<_, DbError>(end(&own, row, role, person, &tab, claimed).await) };
    cx.db.run_to_end(work).await.map_err(Error::from)?
}

async fn end(
    cx: &Cx,
    mut row: CallSessionRow,
    role: CallRole,
    person: Uuid,
    tab: &str,
    claimed: CallEndReason,
) -> Result<Option<EndedCallRow>, ApiError> {
    const WRONG_TAB: ApiError = ApiError::new(code!("wrong_tab"), StatusCode::CONFLICT);
    if row.state == CallState::Ended {
        return Ok(None);
    }
    if role == CallRole::Caller && tab != row.caller_tab {
        return Err(WRONG_TAB);
    }
    let end_from = async |reason, from_states: &'static [CallState]| {
        let input = EndInput {
            call_id: row.id,
            reason,
            from_states: Some(from_states),
            profile_id: Some(person),
        };
        let ended = end_call(cx, input).await?;
        if let Some(call) = ended.clone() {
            let own = cx.clone();
            let owed = async move { after_call_ended(&own, call, reason).await };
            cx.db.spawn_tracked("calls.afterCallEnded", AFTER, owed);
        }
        Ok::<_, ApiError>(ended)
    };
    if row.state == CallState::Ringing {
        // ⛔ Only from ringing: an answer that came since must not be ended as a decline, nor without a look at the tab.
        let reason = match role {
            CallRole::Caller => CallEndReason::Cancelled,
            CallRole::Callee => CallEndReason::Declined,
        };
        let ended = end_from(reason, &[CallState::Ringing]).await?;
        if ended.is_some() {
            return Ok(ended);
        }
        match load_call(cx, row.id).await.map_err(Error::from)? {
            Some(now) if now.state != CallState::Ended => row.callee_tab = now.callee_tab,
            _ => return Ok(None),
        }
    }
    if role == CallRole::Callee && row.callee_tab.as_deref() != Some(tab) {
        return Err(WRONG_TAB);
    }
    let reason = if PEER_END_REASONS.contains(&claimed) {
        claimed
    } else {
        CallEndReason::Hangup
    };
    const ANSWERED: &[CallState] = &[CallState::Accepted, CallState::Ready, CallState::Connected];
    end_from(reason, ANSWERED).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "server_http_tests.rs"]
mod tests;
