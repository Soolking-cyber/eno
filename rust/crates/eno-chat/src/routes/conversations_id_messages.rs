//! `src/app/api/conversations/[id]/messages/route.ts`; unit `shared:app/api/conversations/[id]/messages#1`, note `shared-app_api_conversations_id_messages-1.md`.
//!
//! Sends a message or an offer into a thread.
//!
//! ⛔ The order of the refusals in [`Attempt::send`] is part of the answer: a suspended account that sends a broken body reads 403, and an
//! offer on a listing that is gone costs its buyer no trust.
//!
//! On a phone the answer to a saved message is often lost, and the app sends it again under the same `clientId`. The first request claims
//! that id, and a later one gets the saved answer. ⛔ Whatever fails before the message is saved must free the claim, or the next try is
//! refused for five minutes.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{StatusCode, header::USER_AGENT},
    response::{IntoResponse, Response},
};
use eno_base::{
    app_review_gates::Gates,
    edition::{Edition, EditionConfig},
    feed_text::cut_text,
    ios_hide_visa::ios_hide_visa_for,
    listing_removed::is_removed_status,
    support_thread::SUPPORT_SELLER_ID,
    taxonomy::{offerless_type, takes_offers},
    teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    ios_hide_visa_server::is_evisa_thread,
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, DbTime, TxOptions};
use eno_guard::{
    ApiError, ClientIp, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, exports,
    read_json_within,
};
use eno_messages::{
    messages::{
        ConvoForSend, PlainKind, SendError, SendOpts, SendRefusal, SerializedMessage,
        insert_message, insert_message_with,
    },
    partner_welcome::maybe_send_partner_welcome,
    whatsapp_bridge::whatsapp_recipient_for,
};
use eno_oauth::agent_auth::Caller;
use eno_send::whatsapp::SendResult;
use eno_session::{
    admin::{self, put_set_cookies},
    agent_actor::AgentActor,
};
use eno_teachers::{
    dm_quota::{TeacherGuard, TeacherThread, may_write_to_teacher, send_to_teacher_guarded},
    notify::{is_quiet_gap, notify_teacher_of_message},
};
use eno_trust::{
    enforcement::messaging_gate,
    offer_guard::record_fixed_price_offer_attempt,
    push::by_next,
    ugc_filter::{UgcSurface, refuse_objectionable},
    user_blocks::is_blocked_between,
};
use js_compat::{
    number,
    text::{trim, utf16_truncate},
    value::{to_number, to_text, truthy},
};
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::conversations::Refusal;

#[cfg(not(test))]
use eno_send::whatsapp::send_whatsapp_text;
// A test's message stays on the computer.
#[cfg(test)]
use tests::stand_in::send_whatsapp_text;

const SEND: Limit = Limit {
    bucket: "msg:send",
    max: 20,
    window_sec: 60,
    strict: false,
};
/// UTF-16 units.
const MAX_TEXT: f64 = 2000.0;
const MAX_ID: usize = 64;
/// Đồng.
const MAX_OFFER: f64 = 1e12;

/// What stands under a claimed `clientId` until the message is saved.
const PENDING: &str = "pending";
const CLAIM: Duration = Duration::from_secs(300);
const REPLAY: Duration = Duration::from_secs(86_400);

/// For the work after an answer.
const AFTER: Duration = Duration::from_secs(15);
/// Longer than the call to WhatsApp may take, so that its own failure is the one in the log.
const RELAY: Duration = Duration::from_secs(20);
/// Three calls of five seconds and the pauses between them.
const TELL: Duration = Duration::from_secs(25);

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    mount(Arc::default(), to_next)
}

fn mount(state: Arc<ThreadMessages>, to_next: fn() -> Response) -> Router<Cx> {
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let Some(session) = state.session(&cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        if session.needs_a_refresh() {
            return to_next();
        }
        let path = request.uri().path().to_owned();
        // ⛔ Before anything is counted, and nothing else is in that answer.
        let sent = match for_the_desk(&cx, &session, &id).await {
            Ok(true) => return to_next(),
            Ok(false) => state.send_by_person(&cx, &session, &id, request).await,
            Err(error) => Err(error.into()),
        };
        let mut answer = sent.map_or_else(
            |refusal| {
                if let Refusal::Failed(error) = &refusal {
                    tracing::error!(%error, op = "route.unhandled", path, method = "POST");
                }
                refusal.into_response()
            },
            |sent| Json(sent).into_response(),
        );
        put_set_cookies(&session, answer.headers_mut());
        answer
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/messages", route)
}

/// The answer.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Sent {
    Now(Box<SerializedMessage>),
    /// What an earlier request with this `clientId` was answered.
    Before(Value),
}

/// What the route keeps while the server runs; one for the server, which the MCP tools share.
#[derive(Default)]
pub struct ThreadMessages {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Result<EditionScope, String>>,
}

impl fmt::Debug for ThreadMessages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadMessages").finish_non_exhaustive()
    }
}

impl ThreadMessages {
    fn session(&self, cx: &Cx, request: &Request) -> Option<Arc<admin::Caller>> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            let path = request.uri().path();
            tracing::error!(path, "no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        let session = admin::Caller::new(cx, http, request.headers(), visitor);
        Some(Arc::new(session))
    }

    fn scope(&self, cx: &Cx) -> Result<&EditionScope, &String> {
        let scope = self.scope.get_or_init(|| {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            Ok(EditionScope::new(cx.db.clone(), &edition))
        });
        scope.as_ref()
    }

    async fn send_by_person(
        self: &Arc<Self>,
        cx: &Cx,
        session: &Arc<admin::Caller>,
        id: &str,
        request: Request,
    ) -> Result<Sent, Refusal> {
        let me = session.profile_id().await.filter(|id| !id.is_empty());
        let me = me.ok_or(ApiError::auth_required())?;
        let me = Uuid::try_parse(me)
            .map_err(|_| Refusal::Failed(Error::Other("the account is no uuid".to_owned())))?;
        admit(cx, &Caller::Person(me)).await?;
        let user_agent = request.headers().get(USER_AGENT);
        let user_agent =
            user_agent.map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        let body = read_json_within(request, JSON_BODY_CAP).await;
        let attempt = Attempt {
            state: self.clone(),
            cx: cx.clone(),
            me,
            session: Some(session.clone()),
            agents: None,
            user_agent,
            id: id.to_owned(),
            body: body.map_err(|fault| fault.or(code!("bad_request")))?,
        };
        attempt.run().await
    }

    /// The same for a person's AI agent, from the MCP server: `{ "body": …, "offerAmount": …, "clientId": … }`.
    ///
    /// # Errors
    /// See [`Refusal`].
    pub async fn send_by_agent(
        self: &Arc<Self>,
        cx: &Cx,
        agent: AgentActor,
        id: &str,
        body: Value,
    ) -> Result<Sent, Refusal> {
        self.send_by_agent_in(cx, agent, None, id, body).await
    }

    /// [`ThreadMessages::send_by_agent`] for an agent in the person's own browser: `session` is theirs, and the sign-in server has just said yes
    /// to it. The service's login writes no message without one.
    ///
    /// # Errors
    /// See [`Refusal`].
    pub async fn send_by_agent_in(
        self: &Arc<Self>,
        cx: &Cx,
        agent: AgentActor,
        session: Option<Uuid>,
        id: &str,
        body: Value,
    ) -> Result<Sent, Refusal> {
        let me = agent.profile_id;
        admit(cx, &Caller::Agent(agent)).await?;
        let attempt = Attempt {
            state: self.clone(),
            cx: cx.clone(),
            me,
            session: None,
            agents: session,
            user_agent: None,
            id: id.to_owned(),
            body,
        };
        attempt.run().await
    }
}

/// Whether staff write in a support thread, which is not their own: Next asks who is staff, and saves it. Here the address in the token is enough
/// to hand it on.
async fn for_the_desk(cx: &Cx, session: &admin::Caller, id: &str) -> Result<bool, DbError> {
    if id.contains('\0') || !session.admin_by_claims().await {
        return Ok(false);
    }
    let me = session.profile_id().await.unwrap_or_default();
    let desk: Option<bool> = sqlx::query_scalar(
        r#"SELECT "sellerId" = $2 AND "buyerProfileId"::text <> $3 AND "sellerProfileId"::text IS DISTINCT FROM $3 FROM "Conversation" WHERE id = $1"#,
    )
    .bind(id)
    .bind(SUPPORT_SELLER_ID)
    .bind(me)
    .fetch_optional(&cx.db)
    .await?;
    Ok(desk == Some(true))
}

/// What is asked before the body is read.
async fn admit(cx: &Cx, caller: &Caller) -> Result<(), Refusal> {
    let limit = Limit {
        strict: caller.strict(SEND.strict),
        ..SEND
    };
    enforce(&cx.db, &limit, &caller.limit_key()).await?;
    if messaging_gate(&cx.db, caller.id()).await?.is_some() {
        return forbidden(code!("account_suspended"));
    }
    Ok(())
}

fn no<T>(status: StatusCode, code: ErrorCode) -> Result<T, Refusal> {
    Err(ApiError::new(code, status).into())
}

fn bad<T>(code: ErrorCode) -> Result<T, Refusal> {
    no(StatusCode::BAD_REQUEST, code)
}

fn forbidden<T>(code: ErrorCode) -> Result<T, Refusal> {
    no(StatusCode::FORBIDDEN, code)
}

fn conflict<T>(code: ErrorCode) -> Result<T, Refusal> {
    no(StatusCode::CONFLICT, code)
}

/// One of the two caps on a teacher who has not answered: the early read, or the guard in the message's own transaction.
fn teacher_awaits<T>() -> Result<T, Refusal> {
    no(
        StatusCode::TOO_MANY_REQUESTS,
        code!("teacher_awaiting_reply"),
    )
}

/// An id the app made or repeats: a string, trimmed and cut. None for an empty one.
fn short_id(body: &Value, key: &str) -> Option<String> {
    let id = utf16_truncate(trim(body.get(key)?.as_str()?), MAX_ID);
    (!id.is_empty()).then_some(id)
}

/// What the body asks for, as JavaScript reads it: no schema, whatever comes is made to fit.
#[derive(Debug, PartialEq)]
struct Wish {
    text: String,
    offer: Option<f64>,
    reply_to: Option<String>,
}

impl Wish {
    /// None: neither a text nor an offer.
    fn read(body: &Value) -> Option<Self> {
        let text = body.get("body").filter(|text| truthy(Some(text)));
        let text = text.map_or_else(String::new, |text| to_text(Some(text)));
        let text = cut_text(trim(&text), MAX_TEXT);
        let offer = Some(to_number(body.get("offerAmount")))
            .filter(|amount| amount.is_finite())
            .map(|amount| number::round(amount).min(MAX_OFFER))
            // ⛔ After rounding: 0.4 would be an offer of nothing, which the seller could accept.
            .filter(|amount| *amount > 0.0);
        (!text.is_empty() || offer.is_some()).then(|| Self {
            text,
            offer,
            reply_to: short_id(body, "replyToId"),
        })
    }
}

/// The thread before this message, and the listing it is about. A support thread has none.
#[derive(FromRow)]
struct Thread {
    id: String,
    buyer: Uuid,
    /// None while nobody has claimed the shop.
    seller: Option<Uuid>,
    seller_id: String,
    last_message_at: DbTime,
    listing_id: Option<String>,
    negotiable: Option<bool>,
    listing_type: Option<String>,
    status: Option<String>,
}

impl Thread {
    fn is_with_teacher(&self) -> bool {
        self.listing_type.as_deref() == Some(TEACHER_LISTING_TYPE)
    }

    fn is_support(&self) -> bool {
        self.seller_id == SUPPORT_SELLER_ID
    }

    fn is_active(&self) -> bool {
        self.status.as_deref() == Some("active")
    }
}

/// A body somebody may send, on its way into a thread.
struct Attempt {
    state: Arc<ThreadMessages>,
    cx: Cx,
    me: Uuid,
    /// None for an agent.
    session: Option<Arc<admin::Caller>>,
    /// The person's session that an agent in their browser has.
    agents: Option<Uuid>,
    user_agent: Option<String>,
    id: String,
    body: Value,
}

impl Attempt {
    /// To its end, also when the visitor leaves: a saved message must not stay under a claim.
    async fn run(self) -> Result<Sent, Refusal> {
        let db = self.cx.db.clone();
        db.run_to_end(async move { self.once().await }).await
    }

    async fn once(&self) -> Result<Sent, Refusal> {
        let kv = self.cx.db.kv();
        let client_id = short_id(&self.body, "clientId");
        let key = client_id.map(|id| format!("msgid:{}:{}:{id}", self.id, self.me));
        if let Some(key) = &key {
            // A store that does not answer stops nobody.
            let claimed = kv.set_if_absent(key, &PENDING, Some(CLAIM)).await;
            if !claimed.unwrap_or(true) {
                let stored: Option<Value> = kv.get(key).await.unwrap_or_default();
                let stored = stored.filter(|stored| truthy(Some(stored)) && stored != PENDING);
                return stored.map_or_else(
                    || conflict(code!("send_in_flight")),
                    |stored| Ok(Sent::Before(stored)),
                );
            }
        }
        let sent = self.send().await;
        let kept = match (&key, &sent) {
            (None, _) => Ok(()),
            (Some(key), Ok((message, _, _))) => kv.set(key, message, Some(REPLAY)).await,
            (Some(key), Err(_)) => kv.delete(key).await,
        };
        if let Err(error) = kept {
            let op = if sent.is_ok() {
                "messages.set"
            } else {
                "messages.del"
            };
            tracing::error!(%error, op);
        }
        let (message, thread, wish) = sent?;
        if by_next(&self.cx.config) {
            tell_next(&self.cx, message.id.clone(), thread.last_message_at);
        } else {
            self.follow_up(thread, wish.text);
        }
        Ok(Sent::Now(Box::new(message)))
    }

    async fn thread(&self) -> Result<Option<Thread>, Refusal> {
        // PostgreSQL takes no NUL in a text, so no row has one.
        if self.id.contains('\0') {
            return Ok(None);
        }
        let thread = sqlx::query_as(
            r#"SELECT c.id, c."buyerProfileId" AS buyer, c."sellerProfileId" AS seller, c."sellerId" AS seller_id,
                      c."lastMessageAt" AS last_message_at, l.id AS listing_id, l.negotiable, l."listingType" AS listing_type, l.status
               FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#,
        );
        Ok(thread.bind(&self.id).fetch_optional(&self.cx.db).await?)
    }

    /// Everything between the claim and the saved message.
    async fn send(&self) -> Result<(SerializedMessage, Thread, Wish), Refusal> {
        let (cx, db, me) = (&self.cx, &self.cx.db, self.me);
        let Some(wish) = Wish::read(&self.body) else {
            return bad(code!("empty"));
        };
        let Some(thread) = self.thread().await? else {
            return no(StatusCode::NOT_FOUND, code!("not_found"));
        };
        let (buyer, seller) = (thread.buyer, thread.seller);
        let is_buyer = buyer == me;
        if is_buyer || seller == Some(me) {
            if is_blocked_between(cx, Some(buyer), seller).await? {
                return forbidden(code!("blocked"));
            }
            // ⛔ On either side, and also in a thread that is older than the rule.
            let other = if is_buyer { seller } else { Some(buyer) };
            let seat = SeatOpts {
                teacher_seller: seller.filter(|_| thread.is_with_teacher()),
                ..SeatOpts::default()
            };
            if review_seat_meets_teacher(db, me, other, seat).await? {
                return forbidden(code!("forbidden"));
            }
        } else {
            return forbidden(code!("forbidden"));
        }
        let to_teacher = is_buyer && thread.is_with_teacher();
        // An early answer; what holds is the guard in `put`.
        if to_teacher && !may_write_to_teacher(db, &thread.id, buyer, seller).await? {
            return teacher_awaits();
        }
        if wish.offer.is_some() {
            self.refuse_offer(&thread, is_buyer).await?;
        }
        let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
        let gates = Gates::parse(gates.unwrap_or_default());
        // The applicant's side only: the page is read-only there, and this stops an old or a scripted app.
        if is_buyer
            && ios_hide_visa_for(&gates, self.user_agent.as_deref())
            && is_evisa_thread(db, &cx.config, &thread.id).await?
        {
            return Err(Refusal::IosApp);
        }
        // ⛔ After the offer rules, so that a refused note never skips their count. ⛔ Not in a support thread, on either side: there somebody
        // tells us word for word what was written to them.
        if !thread.is_support() {
            let texts = [Some(wish.text.as_str())];
            let edition = Edition::Marketplace;
            if refuse_objectionable(db, &gates, edition, UgcSurface::Chat, &texts).await {
                return bad(code!("objectionable_content"));
            }
        }
        let message = self.put(&thread, &wish, to_teacher).await?;
        Ok((message, thread, wish))
    }

    async fn refuse_offer(&self, thread: &Thread, is_buyer: bool) -> Result<(), Refusal> {
        let status = thread.status.as_deref();
        // ⛔ First, because this is no attempt on a fixed price.
        if status.is_none() || is_removed_status(status) {
            return conflict(code!("listing_unavailable"));
        }
        let negotiable = thread.negotiable == Some(true);
        let kind = thread.listing_type.as_deref();
        if !takes_offers(negotiable, kind) {
            // Not for the seller, and not for a job or a wanted ad: an old page may still have shown the button.
            if is_buyer && !negotiable && !offerless_type(kind) {
                count_fixed_price_offer(&self.cx, self.me, &thread.id).await;
            }
            return conflict(code!("not_negotiable"));
        }
        // Only an offer: a question about a sold thing is fine.
        if !thread.is_active() {
            return conflict(code!("listing_unavailable"));
        }
        Ok(())
    }

    async fn put(
        &self,
        thread: &Thread,
        wish: &Wish,
        to_teacher: bool,
    ) -> Result<SerializedMessage, Refusal> {
        let (cx, me, text) = (&self.cx, self.me, wish.text.as_str());
        let convo = ConvoForSend {
            id: thread.id.clone(),
            buyer_profile_id: thread.buyer,
            seller_profile_id: thread.seller,
            listing_id: thread.listing_id.clone(),
            visa_application_id: None,
        };
        let opts = SendOpts {
            kind: if wish.offer.is_some() {
                PlainKind::Offer
            } else {
                PlainKind::Text
            },
            offer_amount: wish.offer,
            reply_to_id: wish.reply_to.clone(),
            session: match &self.session {
                Some(session) => session.session_id().await,
                None => self.agents,
            },
        };
        let sent = if to_teacher {
            // ⛔ The rule of `may_write_to_teacher` once more under the thread's lock: two messages at once both passed there.
            let guarded = TeacherThread {
                conversation_id: thread.id.clone(),
                guard: thread.seller.map(|teacher| TeacherGuard {
                    buyer: me,
                    teacher,
                    repeat_of: None,
                }),
            };
            let send = |guarded: TeacherThread| {
                let options = TxOptions::default();
                insert_message_with(cx, options, &convo, me, text, opts, move |tx| {
                    Box::pin(async move { guarded.hold(tx).await })
                })
            };
            match send_to_teacher_guarded(guarded, send).await {
                Ok(Err(_)) => return teacher_awaits(),
                Ok(Ok(sent)) => Ok(sent),
                Err(error) => Err(error),
            }
        } else {
            insert_message(cx, &convo, me, text, opts).await
        };
        match sent {
            // PostgreSQL takes no NUL in a text (decision 27).
            Err(SendError::Refused(SendRefusal::BodyNul)) => bad(code!("bad_request")),
            // What was looked at before has changed.
            Err(SendError::Refused(SendRefusal::NoSession)) => {
                Err(ApiError::auth_required().into())
            }
            Err(SendError::Refused(SendRefusal::NotInThread)) => forbidden(code!("forbidden")),
            sent => Ok(sent?),
        }
    }

    /// What happens after the answer. Nothing of it can take the message back.
    fn follow_up(&self, thread: Thread, text: String) {
        let db = &self.cx.db;
        if thread.buyer != self.me {
            if !text.is_empty() {
                let cx = self.cx.clone();
                let relay = async move { relay_to_whatsapp(&cx, &thread.id, &text).await };
                db.spawn_tracked("messages.whatsapp relay", RELAY, relay);
            }
            return;
        }
        let (state, cx, id) = (self.state.clone(), self.cx.clone(), thread.id.clone());
        db.spawn_tracked("messages.partner welcome", AFTER, async move {
            match state.scope(&cx) {
                Ok(scope) => {
                    maybe_send_partner_welcome(&cx, scope, &id, DbTime::now()).await;
                }
                Err(error) => tracing::error!(error, "[messages] partner welcome"),
            }
        });
        // A thread that went quiet: a new request in it must not wait until the teacher opens the app. Not for a hidden profile.
        let rings = thread.is_with_teacher()
            && thread.is_active()
            && is_quiet_gap(Some(thread.last_message_at), DbTime::now());
        if let Some(teacher) = thread.seller.filter(|_| rings) {
            let cx = self.cx.clone();
            db.spawn_tracked("messages.ring teacher", AFTER, async move {
                let listing = thread.listing_id.as_deref();
                notify_teacher_of_message(&cx, teacher, &thread.id, listing).await;
            });
        }
    }
}

/// The keys and the people's data that [`Attempt::follow_up`] needs are Next's, which reads from the row who gets what. It takes each message
/// once, so asking again within a few seconds is safe.
pub(super) fn tell_next(cx: &Cx, message: String, before: DbTime) {
    let (bridge, before) = (cx.bridge.clone(), before.to_string());
    follow_up(cx, move || {
        let (bridge, message, before) = (bridge.clone(), message.clone(), before.clone());
        async move { bridge.message_sent(&message, &before).await }
    });
}

/// Asks up to three times.
pub(super) fn follow_up<F>(cx: &Cx, ask: impl Fn() -> F + Send + 'static)
where
    F: Future<Output = Result<(), eno_bridge::BridgeError>> + Send,
{
    let tell = async move {
        for wait in [2, 6, 0] {
            let Err(error) = ask().await else {
                return;
            };
            tracing::error!(%error, op = "messages.follow-up", "Next did not take what follows");
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    };
    cx.db.spawn_tracked("messages.follow-up", TELL, tell);
}

/// Counted before the answer. ⛔ The trust score is written by one server.
pub(super) async fn count_fixed_price_offer(cx: &Cx, buyer: Uuid, thread: &str) {
    if !by_next(&cx.config) {
        return record_fixed_price_offer_attempt(&cx.db, buyer).await;
    }
    if let Err(error) = cx.bridge.fixed_price_offer(buyer, thread).await {
        tracing::error!(%error, op = "messages.fixed-price offer", "Next did not count one");
    }
}

/// An answer to somebody who wrote to our WhatsApp number goes back there too. ⛔ Only if they did: a number in a profile is no consent.
/// The message is saved in the thread already, so a failure only goes to the log.
async fn relay_to_whatsapp(cx: &Cx, conversation_id: &str, text: &str) {
    let op = "whatsapp.relayOut";
    let to = match whatsapp_recipient_for(&cx.db, conversation_id).await {
        Ok(Some(to)) if !to.is_empty() => to,
        Ok(_) => return,
        Err(error) => return tracing::error!(%error, op),
    };
    if let SendResult::Failed {
        error,
        outside_window,
    } = send_whatsapp_text(cx, &to, text).await
    {
        let window = if outside_window {
            " (24h window closed)"
        } else {
            ""
        };
        tracing::error!(op, "whatsapp relay failed: {error}{window}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_messages_tests.rs"]
mod tests;
