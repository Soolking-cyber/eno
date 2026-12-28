//! `src/app/api/conversations/[id]/offer/route.ts`; unit `shared:app/api/conversations/[id]/offer#1`, note `shared-app_api_conversations_id_offer-1.md`.
//!
//! Accepts or declines an open offer. `act_on_offer` holds that nobody answers an offer of their own and that a thread has one accepted
//! offer; here is who may ask at all.
//!
//! ⚠️ The order of the refusals is part of the answer: a suspended account that sends a broken body reads 403, not 400.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use eno_base::acting_account::acting_account_mismatch;
use eno_core::{
    cx::{Cx, Error},
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::DbError;
use eno_guard::{
    ApiError, ClientIp, ErrorCode, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_messages::messages::{ConvoForSend, OfferAction, SendError, act_on_offer};
use eno_oauth::agent_auth::Caller;
use eno_session::{
    admin::{self, put_set_cookies},
    agent_actor::AgentActor,
};
use eno_trust::{enforcement::messaging_gate, user_blocks::is_blocked_between};
use js_compat::value::{to_text, truthy};
use serde_json::{Value, json};
use uuid::Uuid;

const OFFER_ACT: Limit = Limit {
    bucket: "offer:act",
    max: 30,
    window_sec: 60,
    strict: false,
};
/// The largest body that is read.
const BODY_CAP: usize = 10 << 20;

/// The thread, its buyer and seller, its listing and that one's status.
type Row = (String, Uuid, Option<Uuid>, Option<String>, Option<String>);
type SignIn = OnceLock<Result<Option<SupabaseHttp>, String>>;

pub fn routes() -> Router<Cx> {
    let sign_in = Arc::new(SignIn::new());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let Some(session) = session(&cx, &sign_in, &request) else {
            return ApiError::auth_required().into_response();
        };
        let path = request.uri().path().to_owned();
        let done = by_person(&cx, &session, &id, request).await;
        let mut answer = match done {
            Ok(()) => Json(json!({ "ok": true })).into_response(),
            Err(refusal) => {
                if let Refusal::Failed(error) = &refusal {
                    tracing::error!(%error, op = "route.unhandled", path, method = "POST");
                }
                ApiError::from(refusal).into_response()
            }
        };
        put_set_cookies(&session, answer.headers_mut());
        answer
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/offer", route)
}

fn session(cx: &Cx, sign_in: &SignIn, request: &Request) -> Option<admin::Caller> {
    let Ok(Some(http)) = sign_in.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        let path = request.uri().path();
        tracing::error!(path, "no sign-in with these settings");
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(admin::Caller::new(cx, http, request.headers(), visitor))
}

/// Why the offer was not answered. Also the MCP tool reads it, as the [`ApiError`] it turns into.
#[derive(Debug)]
pub enum Refusal {
    Said(ApiError),
    /// For the log; the caller reads `internal_error`.
    Failed(Error),
}

impl From<ApiError> for Refusal {
    fn from(refusal: ApiError) -> Self {
        Self::Said(refusal)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<SendError> for Refusal {
    fn from(error: SendError) -> Self {
        Self::Failed(match error {
            SendError::Db(error) => error.into(),
            other => Error::Other(other.to_string()),
        })
    }
}

impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Said(refusal) => refusal,
            Refusal::Failed(_) => Self::internal(),
        }
    }
}

const fn forbidden(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::FORBIDDEN)
}

const fn conflict(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::CONFLICT)
}

async fn by_person(
    cx: &Cx,
    session: &admin::Caller,
    id: &str,
    request: Request,
) -> Result<(), Refusal> {
    let me = session.profile_id().await.filter(|id| !id.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let me = Uuid::try_parse(me)
        .map_err(|_| Refusal::Failed(Error::Other("the account is no uuid".to_owned())))?;
    let caller = Caller::Person(me);
    admit(cx, &caller, request.headers()).await?;
    let body = read_json_within(request, BODY_CAP).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    answer_offer(cx, &caller, id, &body).await
}

/// The same for a person's AI agent, from the MCP server: `{ "messageId": …, "action": "decline" }`.
///
/// # Errors
/// See [`Refusal`].
pub async fn by_agent(cx: &Cx, agent: AgentActor, id: &str, body: &Value) -> Result<(), Refusal> {
    let caller = Caller::Agent(agent);
    admit(cx, &caller, &HeaderMap::new()).await?;
    answer_offer(cx, &caller, id, body).await
}

/// What is asked before the body is read.
async fn admit(cx: &Cx, caller: &Caller, headers: &HeaderMap) -> Result<(), Refusal> {
    let limit = Limit {
        strict: caller.strict(OFFER_ACT.strict),
        ..OFFER_ACT
    };
    enforce(&cx.db, &limit, &caller.limit_key()).await?;
    // ⛔ The tap waited five seconds for an undo, and the browser may have changed accounts by then.
    if acting_account_mismatch(headers, Some(caller.id())) {
        return Err(conflict(code!("account_changed")).into());
    }
    if messaging_gate(&cx.db, caller.id()).await?.is_some() {
        return Err(forbidden(code!("account_suspended")).into());
    }
    Ok(())
}

/// `String(messageId || '')`, and an action that is exactly one of the two words.
fn parse(body: &Value) -> Option<(String, OfferAction)> {
    let message = body.get("messageId").filter(|id| truthy(Some(id)))?;
    let message = to_text(Some(message));
    let action = match body.get("action")?.as_str()? {
        "accept" => OfferAction::Accept,
        "decline" => OfferAction::Decline,
        _ => return None,
    };
    (!message.is_empty()).then_some((message, action))
}

async fn answer_offer(cx: &Cx, caller: &Caller, id: &str, body: &Value) -> Result<(), Refusal> {
    let (message, action) = parse(body).ok_or(ApiError::bad_request())?;
    let me = caller.id();
    let accept = action == OfferAction::Accept;
    // ⛔ An accepted offer is never revoked and counts as a deal, and only the app gives five seconds to undo it.
    if accept && matches!(caller, Caller::Agent(_)) {
        return Err(forbidden(code!("forbidden")).into());
    }
    // PostgreSQL takes no NUL in a text, so no row has one.
    let has_nul = |text: &str| text.contains('\0');
    let not_found = ApiError::new(code!("not_found"), StatusCode::NOT_FOUND);
    if has_nul(id) {
        return Err(not_found.into());
    }
    let convo: Option<Row> = sqlx::query_as(
        r#"SELECT c.id, c."buyerProfileId", c."sellerProfileId", l.id, l.status
           FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let (id, buyer, seller, listing_id, status) = convo.ok_or(not_found)?;
    if buyer != me && seller != Some(me) {
        return Err(forbidden(code!("forbidden")).into());
    }
    // ⛔ Also a decline: it writes a line of the seat into the teacher's thread, with a bell and a push.
    let other = if buyer == me { seller } else { Some(buyer) };
    if review_seat_meets_teacher(&cx.db, me, other, SeatOpts::default()).await? {
        return Err(forbidden(code!("forbidden")).into());
    }
    // A decline works on a sold listing and across a block, or the open card would stay for good. A support thread has no offers.
    if listing_id.is_none() || accept && status.as_deref() != Some("active") {
        return Err(conflict(code!("listing_unavailable")).into());
    }
    if accept && is_blocked_between(cx, Some(buyer), seller).await? {
        return Err(forbidden(code!("blocked")).into());
    }
    let convo = ConvoForSend {
        id,
        buyer_profile_id: buyer,
        seller_profile_id: seller,
        listing_id,
        visa_application_id: None,
    };
    if has_nul(&message) || !act_on_offer(cx, &convo, me, &message, action).await? {
        return Err(conflict(code!("not_actionable")).into());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_offer_tests.rs"]
mod tests;
