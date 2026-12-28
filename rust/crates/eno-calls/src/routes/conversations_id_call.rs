//! `src/app/api/conversations/[id]/call/route.ts`; unit `area:conversations#1`, note `area-conversations-1.md`.
//!
//! The call button of a thread. `GET`: what it may offer here, and why not. `POST`: starts a call. `DELETE`: gives up a start whose answer
//! never came; the phone then has no id to end the call by.
//!
//! ⛔ A login for the relay that was made for a call which does not ring is taken back, whatever the answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::{CALL_PROTOCOL_VERSION, CallEndReason, CallMedia, RING_TIMEOUT_S};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, DbTime};
use eno_guard::{
    ApiError, ClientIp, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, exports,
    read_json_within,
};
use eno_session::admin::{Caller, put_set_cookies};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    protocol::{is_tab_id, opaque_within_limit},
    server_cards::RingRow,
    server_config::RelayProvider,
    server_eligibility::{self, CallRefusalCode, ConversationForCall, Permit},
    server_session::{Ended, StartInput, StartResult, SweepOptions},
};
#[cfg(not(test))]
use crate::{
    server_cards::send_ring_push,
    server_eligibility::{
        call_limit_refusal, call_permit, has_call_consent, load_conversation_for_call,
    },
    server_finish::after_call_ended,
    server_http::{peer_card, relay_for_client},
    server_relay::{mint_relay_credential, relay_configured, revoke_relay_credential},
    server_session::{abandon_start, start_call, sweep_stale},
};
#[cfg(test)]
use stand_ins::{
    abandon_start, after_call_ended, call_limit_refusal, call_permit, has_call_consent,
    load_conversation_for_call, mint_relay_credential, peer_card, relay_configured,
    relay_for_client, revoke_relay_credential, send_ring_push, start_call, sweep_stale,
};

const BUTTON: Limit = Limit {
    bucket: "calls:button",
    max: 120,
    window_sec: 60,
    strict: false,
};
const START: Limit = Limit {
    bucket: "calls:start",
    max: 20,
    window_sec: 3600,
    strict: false,
};
const ABANDON: Limit = Limit {
    bucket: "calls:abandon",
    max: 30,
    window_sec: 60,
    strict: false,
};
/// For the work after an answer.
const AFTER: Duration = Duration::from_secs(15);
/// JavaScript's largest safe integer.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let (for_post, for_delete) = (auth.clone(), auth.clone());
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let read = async |me, _| button(&cx, me, &id).await;
        for_user(&cx, &auth, &BUTTON, request, read).await
    };
    // Both to their end, also when the visitor leaves: a call that rings needs its push, an ended one its record.
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let start = async |me, request| {
            let wish = Wish::read(&json_body(request).await?).ok_or(Refusal::bad_request())?;
            let own = cx.clone();
            let work = async move { start(&own, me, &id, wish).await };
            cx.db.run_to_end(work).await
        };
        for_user(&cx, &for_post, &START, request, start).await
    };
    let delete = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let give_up = async |me, request| {
            let body = json_body(request).await?;
            let start_id = only(&body, &["startId"]).and_then(start_id);
            let start_id = start_id.ok_or(Refusal::bad_request())?;
            let own = cx.clone();
            let work = async move { give_up(&own, me, &id, &start_id).await };
            cx.db.run_to_end(work).await
        };
        for_user(&cx, &for_delete, &ABANDON, request, give_up).await
    };
    let route = exports().get(get).post(post).delete(delete).done();
    Router::new().route("/api/conversations/{id}/call", route)
}

/// The settings of the sign-in service, read at the first request.
pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// Why there is no answer.
#[derive(Debug)]
pub(super) enum Refusal {
    Said(ApiError),
    /// For the log; the caller reads `internal_error`.
    Failed(Error),
}

impl Refusal {
    pub(super) const fn bad_request() -> Self {
        Self::Said(ApiError::bad_request())
    }

    pub(super) const fn not_found() -> Self {
        Self::Said(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))
    }
}

impl From<ApiError> for Refusal {
    fn from(refusal: ApiError) -> Self {
        Self::Said(refusal)
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<server_eligibility::Refusal> for Refusal {
    fn from(refusal: server_eligibility::Refusal) -> Self {
        let code = match refusal.error {
            CallRefusalCode::NotParticipant => code!("not_participant"),
            CallRefusalCode::Blocked => code!("blocked"),
            CallRefusalCode::RateLimited => code!("rate_limited"),
            CallRefusalCode::CallsUnavailable => code!("calls_unavailable"),
            CallRefusalCode::CallsNotVerified => code!("calls_not_verified"),
            CallRefusalCode::CallsPeerNotVerified => code!("calls_peer_not_verified"),
            CallRefusalCode::CallsConsentRequired => code!("calls_consent_required"),
            CallRefusalCode::CallsThreadUnavailable => code!("calls_thread_unavailable"),
            CallRefusalCode::CallsCooldown => code!("calls_cooldown"),
        };
        Self::Said(ApiError::new(code, refusal.status))
    }
}

pub(super) fn no<T>(code: ErrorCode, status: StatusCode) -> Result<T, Refusal> {
    Err(Refusal::Said(ApiError::new(code, status)))
}

/// `route({ auth: 'userId', rateLimit })`: `work` gets the id of the account, and the request for its body.
pub(super) async fn for_user(
    cx: &Cx,
    auth: &Auth,
    limit: &Limit,
    request: Request,
    work: impl AsyncFnOnce(Uuid, Request) -> Result<Value, Refusal>,
) -> Response {
    let (path, method) = (request.uri().path().to_owned(), request.method().clone());
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        // As `getCurrentProfileId()`, which never throws: nobody is signed in.
        tracing::error!(path, "no sign-in with these settings");
        return ApiError::auth_required().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let caller = Caller::new(cx, http, request.headers(), visitor);
    let done = async {
        let me = caller.profile_id().await.filter(|id| !id.is_empty());
        let me = me.ok_or(ApiError::auth_required())?;
        enforce(&cx.db, limit, me).await?;
        let me =
            Uuid::try_parse(me).map_err(|_| Error::Other("the account is no uuid".to_owned()))?;
        work(me, request).await
    };
    let mut answer = match done.await {
        Ok(answer) => Json(answer).into_response(),
        Err(Refusal::Said(refusal)) => refusal.into_response(),
        Err(Refusal::Failed(error)) => {
            tracing::error!(%error, op = "route.unhandled", path, %method);
            ApiError::internal().into_response()
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

pub(super) async fn json_body(request: Request) -> Result<Value, Refusal> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    Ok(body.map_err(|fault| fault.or(code!("bad_request")))?)
}

/// The object, if it has no other keys than these.
pub(super) fn only<'a>(body: &'a Value, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    body.as_object()
        .filter(|body| body.keys().all(|key| keys.contains(&key.as_str())))
}

pub(super) async fn thread_of(cx: &Cx, id: &str) -> Result<ConversationForCall, Refusal> {
    // PostgreSQL takes no NUL in a text, so no row has one.
    if id.contains('\0') {
        return Err(Refusal::not_found());
    }
    let thread = load_conversation_for_call(&cx.db, id).await?;
    thread.ok_or(Refusal::not_found())
}

/// The phone's own id of one start.
fn start_id(body: &Map<String, Value>) -> Option<String> {
    let id = body.get("startId")?.as_str()?;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    ((8..=64).contains(&id.len()) && id.bytes().all(word)).then(|| id.to_owned())
}

/// The body of `POST`.
struct Wish {
    /// `None`: another number than this server's version.
    version: Option<i16>,
    media: CallMedia,
    tab: String,
    /// The phone's report on what it can, which nobody reads here.
    capabilities: Option<Value>,
    start_id: String,
}

impl Wish {
    fn read(body: &Value) -> Option<Self> {
        let keys = ["v", "media", "tabId", "commit", "capabilities", "startId"];
        let body = only(body, &keys)?;
        let version = body.get("v")?.as_f64()?;
        if version.fract() != 0.0 || version.abs() > MAX_SAFE {
            return None;
        }
        // Tabs of version 1 still send it. It is let through so that they read "reload" and not a bare 400.
        if let Some(commit) = body.get("commit")
            && commit.as_str()?.chars().count() > 64
        {
            return None;
        }
        let capabilities = body.get("capabilities");
        if capabilities.is_some_and(|report| !opaque_within_limit(report)) {
            return None;
        }
        let tab = body.get("tabId")?.as_str().filter(|tab| is_tab_id(tab))?;
        #[allow(clippy::float_cmp)] // Both are whole.
        let ours = version == f64::from(CALL_PROTOCOL_VERSION);
        Some(Self {
            version: i16::try_from(CALL_PROTOCOL_VERSION).ok().filter(|_| ours),
            media: body.get("media")?.as_str()?.parse().ok()?,
            tab: tab.to_owned(),
            capabilities: capabilities.filter(|report| !report.is_null()).cloned(),
            start_id: start_id(body)?,
        })
    }
}

type Permitted = Result<Permit, server_eligibility::Refusal>;

async fn button(cx: &Cx, me: Uuid, id: &str) -> Result<Value, Refusal> {
    let thread = thread_of(cx, id).await?;
    let now = DbTime::now();
    let (audio, video) = tokio::try_join!(
        call_permit(cx, &thread, me, CallMedia::Audio, now),
        call_permit(cx, &thread, me, CallMedia::Video, now),
    )?;
    let callee = audio.as_ref().or(video.as_ref()).ok();
    let callee = callee.map(|permit| permit.callee_id);
    let (they, i) = match callee {
        Some(callee) => tokio::try_join!(
            has_call_consent(cx, &thread.id, callee, me),
            has_call_consent(cx, &thread.id, me, callee),
        )?,
        None => (false, false),
    };
    let relay = audio
        .as_ref()
        .is_ok_and(|permit| relay_configured(&cx.config, &permit.config.relay));
    // Only where a call is possible: somebody who is blocked learns nothing more about the other person than the thread shows.
    let peer = match callee {
        Some(callee) => Some(peer_card(&cx.db, Some(callee), Some(thread.buyer_profile_id)).await?),
        None => None,
    };
    let state = |permit: &Permitted| match permit {
        Ok(_) if relay => json!("ok"),
        Ok(_) => json!("relay_unavailable"),
        Err(refusal) => json!(refusal.error),
    };
    Ok(json!({
        "protocolVersion": CALL_PROTOCOL_VERSION,
        "audio": state(&audio),
        "video": state(&video),
        "consent": { "theyAllowMe": they, "iAllowThem": i },
        "peer": peer,
    }))
}

/// The record in the thread, the push and the relay logins of an ended call, after the answer.
fn follow_up(cx: &Cx, Ended { call, reason }: Ended) {
    let own = cx.clone();
    cx.db
        .spawn_tracked("calls.afterCallEnded", AFTER, async move {
            after_call_ended(&own, call, reason).await;
        });
}

fn take_back(cx: &Cx, provider: RelayProvider, handle: String) {
    let own = cx.clone();
    cx.db
        .spawn_tracked("calls.relay.revoke", AFTER, async move {
            revoke_relay_credential(&own, &provider, Some(&handle)).await;
        });
}

async fn give_up(cx: &Cx, me: Uuid, id: &str, start_id: &str) -> Result<Value, Refusal> {
    // No thread has such an id, and an unknown one is no error here.
    if id.contains('\0') {
        return Ok(json!({ "ended": 0 }));
    }
    let ended = abandon_start(cx, id, me, start_id).await?;
    let count = ended.len();
    for call in ended {
        follow_up(cx, call);
    }
    Ok(json!({ "ended": count }))
}

async fn start(cx: &Cx, me: Uuid, id: &str, wish: Wish) -> Result<Value, Refusal> {
    let Some(protocol_version) = wish.version else {
        return no(code!("protocol_mismatch"), StatusCode::CONFLICT);
    };
    let thread = thread_of(cx, id).await?;
    let permit = call_permit(cx, &thread, me, wish.media, DbTime::now()).await??;
    let callee = permit.callee_id;
    if !has_call_consent(cx, &thread.id, callee, me).await? {
        return no(code!("calls_consent_required"), StatusCode::FORBIDDEN);
    }
    // ⚠️ Before the limits: a ring that nobody ended counts as the unanswered call it is.
    for person in [me, callee] {
        let stale = SweepOptions {
            only_profile: Some(person),
            limit: Some(5),
            ..SweepOptions::default()
        };
        for call in sweep_stale(cx, stale).await? {
            follow_up(cx, call);
        }
    }
    if let Some(refusal) = call_limit_refusal(cx, me, callee, DbTime::now()).await? {
        return Err(refusal.into());
    }
    let grant = mint_relay_credential(cx, &permit.config.relay, DbTime::now()).await;
    let Some(grant) = grant else {
        return no(code!("relay_unavailable"), StatusCode::SERVICE_UNAVAILABLE);
    };
    let input = StartInput {
        conversation_id: thread.id.clone(),
        caller_id: me,
        callee_id: callee,
        media: wish.media,
        protocol_version,
        relay: grant.provider,
        caller_tab: wish.tab,
        caller_caps: wish.capabilities,
        caller_relay_user: grant.handle.clone(),
        start_id: wish.start_id,
    };
    let result = start_call(cx, input).await;
    if !matches!(result, Ok(StartResult::Ringing { .. })) {
        take_back(cx, grant.provider, grant.handle.clone());
    }
    match result? {
        StartResult::BusySelf => no(code!("call_in_progress"), StatusCode::CONFLICT),
        StartResult::Blocked => no(code!("blocked"), StatusCode::FORBIDDEN),
        StartResult::ConsentRequired => no(code!("calls_consent_required"), StatusCode::FORBIDDEN),
        StartResult::Abandoned => no(code!("call_gone"), StatusCode::CONFLICT),
        StartResult::Merge { call_id } => Ok(json!({ "kind": "merge", "callId": call_id })),
        StartResult::Unavailable(call) => {
            let call_id = call.row.id;
            let reason = CallEndReason::Unavailable;
            follow_up(
                cx,
                Ended {
                    call: *call,
                    reason,
                },
            );
            Ok(json!({ "kind": "unavailable", "callId": call_id }))
        }
        StartResult::Ringing { call_id } => {
            let ring = RingRow {
                id: call_id,
                conversation_id: thread.id,
                caller_id: Some(me),
                callee_id: Some(callee),
                media: wish.media,
            };
            let own = cx.clone();
            cx.db.spawn_tracked("calls.ringPush", AFTER, async move {
                send_ring_push(&own, ring).await;
            });
            Ok(json!({
                "kind": "ringing",
                "callId": call_id,
                "relay": relay_for_client(&grant),
                "ringTimeoutSec": RING_TIMEOUT_S,
            }))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_call_tests.rs"]
mod tests;
#[cfg(test)]
pub(super) use tests::stand_ins;
