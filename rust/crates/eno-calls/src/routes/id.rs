//! `src/app/api/calls/[id]/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! Who is calling, and about what. The broadcast that makes a phone ring carries ids only, so the ring screen and the call screen read the
//! rest here. What the routes under `/api/calls/` share stands here too: who asks, the limit, and work that goes on when the phone has gone.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::{RawPathParams, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use eno_base::calls_types::{CallEndReason, CallMedia, CallRole, CallState, RING_TIMEOUT_S};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{
    ApiError, ClientIp, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, exports, only_get,
    read_bytes,
};
use eno_session::admin::{Caller, put_set_cookies};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    protocol::is_tab_id,
    server_http::{PeerCard, participant_call},
    server_session::{CallSessionRow, EndedCallRow, call_clock, end_reason_for},
};

/// What decides, or reaches a relay or a push service. The tests play it from a script.
#[cfg(not(test))]
pub(super) use crate::{
    server_cards::replace_ring_push,
    server_config::calls_enabled_for,
    server_eligibility::{call_permit, live_call_refusal, load_conversation_for_call},
    server_finish::after_call_ended,
    server_http::{end_by_participant, peer_card},
    server_relay::{
        mint_relay_credential, relay_allow_list, relay_configured, revoke_relay_credential,
    },
};
#[cfg(test)]
pub(super) use tests::script::{
    after_call_ended, call_permit, calls_enabled_for, end_by_participant, live_call_refusal,
    load_conversation_for_call, mint_relay_credential, peer_card, relay_allow_list,
    relay_configured, replace_ring_push, revoke_relay_credential,
};

/// For work after an answer.
const AFTER: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let details = for_person(per_minute("calls:details", 120), details);
    Router::new().route("/api/calls/{id}", only_get(details))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    call_id: Uuid,
    conversation_id: String,
    media: CallMedia,
    role: CallRole,
    state: CallState,
    end_reason: Option<CallEndReason>,
    protocol_version: i16,
    ringing_at: DbTime,
    ring_timeout_sec: u32,
    /// By the clock of the database: the phone's own can be minutes off, and a ring timed by it could last a second.
    ring_remaining_ms: i64,
    connected_at: Option<DbTime>,
    peer: PeerCard,
    listing: Option<Listing>,
}

#[derive(Serialize)]
struct Listing {
    id: String,
    title: String,
}

/// Also for a call that is over. It never ends a stale one: that is for the snapshot and the heartbeat.
async fn details(asked: Asked, _: Request) -> Result<Response, Failure> {
    let (row, role) = asked.call().await?;
    let cx = &asked.cx;
    let peer = match role {
        CallRole::Caller => row.callee_id,
        CallRole::Callee => row.caller_id,
    };
    let (buyer, listing) = thread(&cx.db, &row.conversation_id).await?;
    let (peer, clock) = tokio::join!(peer_card(&cx.db, peer, buyer), call_clock(cx, row.id));
    let (peer, clock) = (peer?, clock?);
    let details = Details {
        call_id: row.id,
        media: row.media,
        role,
        state: row.state,
        end_reason: end_reason_for(row.end_reason, row.accepted_at.is_some(), role),
        protocol_version: row.protocol_version,
        ringing_at: row.ringing_at,
        ring_timeout_sec: RING_TIMEOUT_S,
        ring_remaining_ms: clock.map_or(0, |clock| clock.ring_remaining_ms),
        connected_at: row.connected_at,
        peer,
        listing,
        conversation_id: row.conversation_id,
    };
    Ok(Json(details).into_response())
}

/// The buyer of a conversation and what it is about, whatever the listing's status. Both `None` when the conversation is gone.
async fn thread(db: &Db, id: &str) -> Result<(Option<Uuid>, Option<Listing>), DbError> {
    let row: Option<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT c."buyerProfileId", l.id, l.title
           FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    let Some((buyer, id, title)) = row else {
        return Ok((None, None));
    };
    let listing = id.zip(title).map(|(id, title)| Listing { id, title });
    Ok((Some(buyer), listing))
}

// ── For all routes under /api/calls ──

pub(super) const fn per_minute(bucket: &'static str, max: i32) -> Limit {
    Limit {
        bucket,
        max,
        window_sec: 60,
        strict: false,
    }
}

/// A request before anybody has asked who sends it. The request itself comes beside it, its body unread.
pub(super) struct Visit {
    pub cx: Cx,
    pub caller: Arc<Caller>,
    /// The `[id]` of the path; empty where it has none.
    id: String,
}

/// A person who is signed in and within the limit.
pub(super) struct Asked {
    pub cx: Cx,
    pub me: Uuid,
    pub id: String,
}

impl Asked {
    /// The call of the path and this person's side of it.
    pub(super) async fn call(&self) -> Result<(CallSessionRow, CallRole), Failure> {
        Ok(participant_call(&self.cx, &self.id, self.me).await?)
    }
}

/// Why a route does not answer 200.
pub(super) enum Failure {
    Refused(ApiError),
    /// What TypeScript throws: it is logged, and the phone reads `internal_error`.
    Broke(Error),
}

impl From<ApiError> for Failure {
    fn from(refusal: ApiError) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Broke(error)
    }
}

impl From<DbError> for Failure {
    fn from(error: DbError) -> Self {
        Self::Broke(error.into())
    }
}

pub(super) fn bad_request() -> Failure {
    ApiError::bad_request().into()
}

pub(super) fn not_found() -> Failure {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into()
}

pub(super) fn conflict(code: ErrorCode) -> Failure {
    ApiError::new(code, StatusCode::CONFLICT).into()
}

pub(super) fn call_gone() -> Failure {
    conflict(code!("call_gone"))
}

type SignIn = OnceLock<Result<Option<SupabaseHttp>, String>>;

/// None where the settings name no sign-in service.
fn caller(cx: &Cx, sign_in: &SignIn, request: &Request) -> Option<Caller> {
    let Ok(Some(http)) = sign_in.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(Caller::new(cx, http, request.headers(), visitor))
}

/// Something axum takes as a handler: the closure of [`for_anybody`].
pub(super) trait Serves:
    Fn(State<Cx>, RawPathParams, Request) -> eno_db::BoxFuture<'static, Response>
    + Clone
    + Send
    + Sync
    + 'static
{
}

impl<T> Serves for T where
    T: Fn(State<Cx>, RawPathParams, Request) -> eno_db::BoxFuture<'static, Response>
        + Clone
        + Send
        + Sync
        + 'static
{
}

/// `route()` with `auth: 'public'`.
///
/// ⛔ It runs to its end when the phone has gone: a hang-up is sent while the page closes, and an answer holds a live relay login for a
/// moment. What is owed after a call is started from inside it.
pub(super) fn for_anybody<F, W>(work: W) -> impl Serves
where
    W: Fn(Visit, Request) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Result<Response, Failure>> + Send + 'static,
{
    let sign_in = Arc::new(SignIn::new());
    move |State(cx): State<Cx>, params: RawPathParams, request: Request| {
        let (sign_in, work) = (sign_in.clone(), work.clone());
        let id = params.iter().next().map(|(_, id)| id.to_owned());
        let answer: eno_db::BoxFuture<'static, Response> = Box::pin(async move {
            let path = request.uri().path().to_owned();
            let method = request.method().clone();
            let failed = |error: Error| {
                tracing::error!(op = "route.unhandled", %error, path, %method);
                ApiError::internal().into_response()
            };
            let Some(caller) = caller(&cx, &sign_in, &request).map(Arc::new) else {
                return failed(Error::Other("no sign-in with these settings".to_owned()));
            };
            let db = cx.db.clone();
            let visit = Visit {
                cx,
                caller: caller.clone(),
                id: id.unwrap_or_default(),
            };
            let done = db
                .run_to_end(async move { work(visit, request).await })
                .await;
            let mut answer = done.unwrap_or_else(|failure| match failure {
                Failure::Refused(refusal) => refusal.into_response(),
                Failure::Broke(error) => failed(error),
            });
            put_set_cookies(&caller, answer.headers_mut());
            answer
        });
        answer
    }
}

/// `route()` with `auth: 'userId'` and a limit for each person: 401 before 429, and both before the body is read.
pub(super) fn for_person<F, W>(limit: Limit, work: W) -> impl Serves
where
    W: Fn(Asked, Request) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Result<Response, Failure>> + Send + 'static,
{
    for_anybody(move |visit: Visit, request: Request| {
        let work = work.clone();
        async move {
            let me = visit.caller.profile_id().await.filter(|id| !id.is_empty());
            let me = person(me.ok_or(ApiError::auth_required())?)?;
            let Visit { cx, id, .. } = visit;
            if cx.config.get("NODE_ENV") != Some("development") {
                enforce(&cx.db, &limit, &me.to_string()).await?;
            }
            work(Asked { cx, me, id }, request).await
        }
    })
}

/// A route file that exports `POST` alone.
pub(super) fn only_post(handler: impl Serves) -> MethodRouter<Cx> {
    exports().post(handler).done()
}

pub(super) fn person(id: &str) -> Result<Uuid, Error> {
    Uuid::try_parse(id).map_err(|_| Error::Other("the account is no uuid".to_owned()))
}

/// The bytes of the body of a route with a schema: 413 above 64 KB.
pub(super) async fn body_bytes(request: Request) -> Result<Bytes, Failure> {
    let bytes = read_bytes(request, JSON_BODY_CAP).await;
    Ok(bytes.map_err(|fault| fault.or(code!("bad_request")))?)
}

/// The same as JSON.
pub(super) async fn body_json(request: Request) -> Result<Value, Failure> {
    let bytes = body_bytes(request).await?;
    js_compat::json::parse_bytes(&bytes).map_err(|_| bad_request())
}

/// `z.strictObject`: an object without any other key.
pub(super) fn strict<'a>(body: &'a Value, known: &[&str]) -> Option<&'a Map<String, Value>> {
    let fields = body.as_object()?;
    let all = fields.keys().all(|key| known.contains(&key.as_str()));
    all.then_some(fields)
}

/// `tabIdSchema`.
pub(super) fn tab_id(value: &Value) -> Option<String> {
    let id = value.as_str().filter(|id| is_tab_id(id))?;
    Some(id.to_owned())
}

/// `after(() => afterCallEnded(…))`: takes back the relay logins, writes the call into the chat and stops the ringing.
pub(super) fn owe_after_end(cx: &Cx, call: EndedCallRow, reason: CallEndReason) {
    let own = cx.clone();
    cx.db.spawn_tracked("calls.after_end", AFTER, async move {
        after_call_ended(&own, call, reason).await;
    });
}

/// `after()` for anything else.
pub(super) fn after<F>(cx: &Cx, what: &'static str, work: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    cx.db.spawn_tracked(what, AFTER, work);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "calls_tests.rs"]
mod tests;
