//! `src/app/api/conversations/route.ts`; unit `shared:app/api/conversations#1`, note `shared-app_api_conversations-1.md`.
//!
//! POST opens the caller's thread about a listing, with a first message or offer if there is one. GET is the caller's inbox.
//!
//! ⛔ The order of the refusals in [`Conversations::open`] is part of the answer. Above all: a suspended or new account is stopped before
//! anything about visas, and nothing is written before the last refusal, so that no refusal leaves an empty thread.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::USER_AGENT},
    response::{IntoResponse, Response},
};
use eno_base::{
    admin_macros::{Locale2, pick_locale},
    affiliate_qr::safe_affiliate_url,
    app_review_gates::Gates,
    edition::{Edition, EditionConfig},
    evisa_listing::is_evisa_product_listing,
    feed_text::cut_text,
    ios_hide_visa::{IOS_APP_UNAVAILABLE, ios_hide_visa_for},
    review_seat_accounts::is_review_seat_email,
    storefront_avatar::storefront_avatar_url,
    taxonomy::{VISA_SUBCATEGORY_SLUG, offerless_type, takes_offers},
    teachers_constants::TEACHER_LISTING_TYPE,
    utils::mask_email_handle,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo, ScopeError, SellerFilter},
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    supabase_server_fetch::SupabaseHttp,
    thread_kind::thread_kind_resolver,
    visa_shop::{is_visa_shop_listing, visa_shop_seller},
};
use eno_db::{BoxFuture, Db, DbError, DbErrorKind, DbTime, TxOptions, Window, cuid, float15};
use eno_guard::{
    ApiError, ClientIp, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, error_text, exports,
    read_json_within,
};
use eno_listings::service_deal_server::{thread_holds_deal, thread_holds_deal_tx};
use eno_messages::{
    messages::{
        ConvoForSend, PlainKind, SendError, SendOpts, SendRefusal, SerializedMessage,
        insert_message, insert_message_with,
    },
    partner_welcome::maybe_send_partner_welcome,
};
use eno_oauth::{
    agent_auth::Caller,
    agent_text::{AGENT_NEW_THREADS_PER_DAY, AI_PREFIX, agent_text_problem, is_eno_desk},
};
use eno_session::{
    admin::{self, PhoneCredit, put_set_cookies},
    agent_actor::AgentActor,
};
use eno_teachers::{
    dm_quota::{
        self, GuardRefusal, OpenThread, PoolSecret, Standing, TeacherGuard, TeacherThread,
        may_write_to_teacher, open_teacher_thread, opener_against, revoked_standing,
        send_to_teacher_guarded, teacher_dm_refusal, teacher_dm_standing,
    },
    notify::{is_quiet_gap, notify_teacher_of_message},
};
use eno_trust::{
    enforcement::{GateError, conversation_gate},
    offer_guard::record_fixed_price_offer_attempt,
    push::{PushDelivery, PushInput, PushText, by_next},
    trust::record_phone_verified,
    ugc_filter::{UgcSurface, refuse_objectionable},
    user_blocks::{blocked_conversation_ids, is_blocked_between},
};
use js_compat::{
    json, number,
    text::{trim, utf16_slice},
    value::{to_number, to_text, truthy},
};
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::conversations_id_messages::{follow_up, tell_next};

#[cfg(not(test))]
use eno_trust::push::send_push_to_profile;
// A test's push stays on the computer.
#[cfg(test)]
use tests::stand_in::send_push_to_profile;

const PATH: &str = "/api/conversations";
/// Each new thread rings a seller.
const CREATE: Limit = Limit {
    bucket: "conversation-create",
    max: 30,
    window_sec: 3600,
    strict: false,
};
/// UTF-16 units.
const MAX_TEXT: f64 = 2000.0;
const MAX_AGENT_TEXT: f64 = 1800.0;
const MAX_TITLE: f64 = 80.0;
/// Đồng.
const MAX_OFFER: f64 = 1e12;
/// What a page's own script (`/webmcp.js`) calls itself when a browser's AI agent writes.
const WEB_AGENT: &str = "webmcp";
/// For the work after an answer.
const AFTER: Duration = Duration::from_secs(15);

/// `to_next` hands a request on. Next begins the chats with teachers, whose ladder wants a secret of the site, and answers offers at a fixed
/// price, which it counts.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    mount(Arc::default(), to_next)
}

async fn read(state: &Conversations, cx: &Cx, request: Request) -> Response {
    // As `getCurrentProfileId()`, which never throws.
    let session = state.session(cx, &request);
    // A body cannot be held over the questions below.
    drop(request);
    let Some(session) = session else {
        return ApiError::auth_required().into_response();
    };
    let session = session.asking_each_time();
    let done = match signed_in(&session).await {
        Ok(me) => state.inbox(cx, me, Some(&session)).await,
        Err(refusal) => Err(refusal),
    };
    let answer = done.map(|inbox| Json(inbox).into_response());
    finish(answer, &session, "GET")
}

fn mount(state: Arc<Conversations>, to_next: fn() -> Response) -> Router<Cx> {
    let for_post = state.clone();
    let get = async move |State(cx): State<Cx>, request: Request| read(&state, &cx, request).await;
    let post = async move |State(cx): State<Cx>, request: Request| {
        let Some(session) = for_post.session(&cx, &request) else {
            return ApiError::internal().into_response();
        };
        if session.needs_a_refresh() {
            return to_next();
        }
        let session = session.with_credit(Arc::new(Credit(cx.db.clone())));
        let done = for_post.open_by_person(&cx, &session, request).await;
        // Nothing else is in that answer, for nginx would keep it beside that of Next.
        if matches!(done, Err(Refusal::ByNext)) {
            return to_next();
        }
        let answer = done.map(|opened| Json(opened).into_response());
        finish(answer, &session, "POST")
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

fn finish(done: Result<Response, Refusal>, session: &admin::Caller, method: &str) -> Response {
    let mut answer = done.unwrap_or_else(|refusal| {
        if let Refusal::Failed(error) = &refusal {
            tracing::error!(%error, op = "route.unhandled", path = PATH, method);
        }
        refusal.into_response()
    });
    put_set_cookies(session, answer.headers_mut());
    answer
}

async fn signed_in(session: &admin::Caller) -> Result<Uuid, Refusal> {
    let me = session.profile_id().await.filter(|id| !id.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let me = Uuid::try_parse(me);
    me.map_err(|_| Refusal::Failed(Error::Other("the account is no uuid".to_owned())))
}

/// JavaScript reads a header as Latin-1: each byte is one character.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(USER_AGENT)?.as_bytes();
    Some(value.iter().copied().map(char::from).collect())
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// Why there is no thread or no inbox. The MCP tools read it as the answer it turns into.
#[derive(Debug)]
pub enum Refusal {
    Said(ApiError),
    /// The account may not write, or has begun too many chats today.
    Gate(GateError),
    /// No more new teachers for this account today.
    Ladder(Standing),
    /// The iPhone app takes no e-Visa applications.
    IosApp,
    /// Next answers it, and nothing is written or counted yet.
    ByNext,
    /// For the log; the caller reads `internal_error`.
    Failed(Error),
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Self::Said(refusal) => refusal.into_response(),
            Self::Gate(gate) => (StatusCode::FORBIDDEN, Json(gate)).into_response(),
            Self::Ladder(standing) => teacher_dm_refusal(&standing, DbTime::now()),
            Self::IosApp => error_text(StatusCode::FORBIDDEN, IOS_APP_UNAVAILABLE),
            Self::ByNext | Self::Failed(_) => ApiError::internal().into_response(),
        }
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

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<ScopeError> for Refusal {
    fn from(error: ScopeError) -> Self {
        Self::Failed(Error::Other(error.to_string()))
    }
}

impl From<SendError> for Refusal {
    fn from(error: SendError) -> Self {
        match error {
            SendError::Refused(SendRefusal::NoSession) => ApiError::auth_required().into(),
            SendError::Db(error) => error.into(),
            other => Self::Failed(Error::Other(other.to_string())),
        }
    }
}

fn no<T>(status: StatusCode, code: ErrorCode) -> Result<T, Refusal> {
    Err(ApiError::new(code, status).into())
}

fn bad<T>(code: ErrorCode) -> Result<T, Refusal> {
    no(StatusCode::BAD_REQUEST, code)
}

fn forbidden<T>() -> Result<T, Refusal> {
    no(StatusCode::FORBIDDEN, code!("forbidden"))
}

fn conflict<T>(code: ErrorCode) -> Result<T, Refusal> {
    no(StatusCode::CONFLICT, code)
}

fn not_found<T>() -> Result<T, Refusal> {
    no(StatusCode::NOT_FOUND, code!("not_found"))
}

/// The answer of POST.
#[derive(Clone, Debug, Serialize)]
pub struct Opened {
    pub id: String,
    pub created: bool,
    /// What was sent: the offer, where there is one with a note. None: the thread is open and nothing was sent.
    pub message: Option<SerializedMessage>,
    /// `teacher_awaiting_reply`: why nothing was sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<&'static str>,
}

/// What the route keeps while the server runs; one for the server, which the MCP tools share.
#[derive(Default)]
pub struct Conversations {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Result<EditionScope, String>>,
    pool: OnceLock<PoolSecret>,
}

impl fmt::Debug for Conversations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversations").finish_non_exhaustive()
    }
}

/// Who opens a thread, and from where.
struct Writer {
    me: Uuid,
    /// The database compares it with those the auth server still has. None: an agent.
    session: Option<Uuid>,
    email: Option<String>,
    ip: Option<String>,
    user_agent: Option<String>,
}

#[derive(FromRow)]
struct Listing {
    id: String,
    title: String,
    verified: bool,
    status: String,
    negotiable: bool,
    listing_type: String,
    affiliate_url: Option<String>,
    category: String,
    subcategory: Option<String>,
    seller_id: String,
    owner: Option<Uuid>,
}

impl Listing {
    fn is_teacher(&self) -> bool {
        self.listing_type == TEACHER_LISTING_TYPE
    }

    fn is_active(&self) -> bool {
        self.status == "active"
    }
}

/// The body, as JavaScript reads it: no schema, whatever comes is made to fit.
struct Wish {
    listing_id: String,
    /// Written by a browser's AI agent in the person's session.
    by_agent: bool,
    text: String,
    offer: Option<f64>,
}

/// `String(value || '').trim()`
fn text(body: &Value, key: &str) -> String {
    let value = body.get(key).filter(|value| truthy(Some(value)));
    value.map_or_else(String::new, |value| trim(&to_text(Some(value))).to_owned())
}

/// Whether Next answers this body. Asked before the limit is counted, for Next counts it itself.
async fn is_for_next(db: &Db, body: &Value) -> Result<bool, DbError> {
    let id = text(body, "listingId");
    if id.is_empty() || id.contains('\0') {
        return Ok(false);
    }
    let listing: Option<(String, bool)> =
        sqlx::query_as(r#"SELECT "listingType", negotiable FROM "Listing" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(db)
            .await?;
    let amount = to_number(body.get("offerAmount"));
    Ok(listing.is_some_and(|(kind, negotiable)| {
        let at_fixed_price = !negotiable && !offerless_type(Some(&kind));
        kind == TEACHER_LISTING_TYPE || (at_fixed_price && amount.is_finite() && amount > 0.0)
    }))
}

impl Wish {
    fn read(body: &Value, email: Option<&str>) -> Result<Self, Refusal> {
        let listing_id = text(body, "listingId");
        if listing_id.is_empty() {
            return bad(code!("missing_listing"));
        }
        let amount = to_number(body.get("offerAmount"));
        let by_agent = body.get("agent").and_then(Value::as_str) == Some(WEB_AGENT);
        if by_agent && (amount > 0.0 || is_review_seat_email(email)) {
            return forbidden();
        }
        let max = if by_agent { MAX_AGENT_TEXT } else { MAX_TEXT };
        let mut text = cut_text(&text(body, "message"), max);
        if by_agent {
            if text.is_empty() {
                return bad(code!("empty"));
            }
            if agent_text_problem(&text).is_some() {
                return bad(code!("contact_in_text"));
            }
            if !text.starts_with(AI_PREFIX) {
                text.insert_str(0, AI_PREFIX);
            }
        }
        let is_offer = amount.is_finite() && amount > 0.0;
        let rounded = number::round(amount);
        // As for a message in a thread: what rounds to nothing is no offer. ⛔ Without words it opens nothing: the seller would hear of a buyer.
        if is_offer && rounded <= 0.0 && text.is_empty() {
            return bad(code!("empty"));
        }
        let is_offer = is_offer && rounded > 0.0;
        Ok(Self {
            listing_id,
            by_agent,
            text,
            offer: is_offer.then(|| rounded.min(MAX_OFFER)),
        })
    }

    fn sends_nothing(&self) -> bool {
        self.text.is_empty() && self.offer.is_none()
    }
}

impl Conversations {
    fn session(&self, cx: &Cx, request: &Request) -> Option<admin::Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!(path = PATH, "no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(admin::Caller::new(cx, http, request.headers(), visitor))
    }

    fn scope(&self, cx: &Cx) -> Result<&EditionScope, Error> {
        let scope = self.scope.get_or_init(|| {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            Ok(EditionScope::new(cx.db.clone(), &edition))
        });
        scope.as_ref().map_err(|error| Error::Other(error.clone()))
    }

    fn pool(&self, cx: &Cx) -> &PoolSecret {
        self.pool.get_or_init(|| PoolSecret::new(&cx.config))
    }

    // ---- POST.

    async fn open_by_person(
        self: &Arc<Self>,
        cx: &Cx,
        session: &admin::Caller,
        request: Request,
    ) -> Result<Opened, Refusal> {
        let profile = session.account().await?;
        let profile = profile.ok_or(ApiError::auth_required())?;
        let ip = request.extensions().get::<ClientIp>();
        let writer = Writer {
            me: profile.id,
            // ⛔ Never none: that is the way of an agent.
            session: Some(
                session
                    .session_id()
                    .await
                    .ok_or(ApiError::auth_required())?,
            ),
            email: profile.email,
            ip: ip.map(|ClientIp(ip)| ip.to_string()),
            user_agent: user_agent(request.headers()),
        };
        let body = read_json_within(request, JSON_BODY_CAP).await;
        if let Ok(body) = &body
            && is_for_next(&cx.db, body).await?
        {
            return Err(Refusal::ByNext);
        }
        limit(cx, &Caller::Person(writer.me)).await?;
        let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
        self.run(cx, writer, &body).await
    }

    /// The same for a person's AI agent, from the MCP server: `{ "listingId": …, "message": … }`.
    ///
    /// # Errors
    /// See [`Refusal`].
    pub async fn open_by_agent(
        self: &Arc<Self>,
        cx: &Cx,
        agent: AgentActor,
        body: &Value,
    ) -> Result<Opened, Refusal> {
        let me = agent.profile_id;
        let email: Option<Option<String>> =
            sqlx::query_scalar(r#"SELECT email FROM "Profile" WHERE id = $1"#)
                .bind(me)
                .fetch_optional(&cx.db)
                .await?;
        let email = email.ok_or(ApiError::auth_required())?;
        limit(cx, &Caller::Agent(agent)).await?;
        // `clientIp()` of a request without headers: all agents share one address, and with it one pool of new teachers a day.
        let edge = cx.config.get("EDGE_SECRET").unwrap_or_default();
        let ip = if edge.is_empty() { "anon" } else { "off-edge" };
        let writer = Writer {
            me,
            session: None,
            email,
            ip: Some(ip.to_owned()),
            user_agent: None,
        };
        self.run(cx, writer, body).await
    }

    /// To its end, also when the visitor leaves: a thread must not stay without its message.
    async fn run(
        self: &Arc<Self>,
        cx: &Cx,
        writer: Writer,
        body: &Value,
    ) -> Result<Opened, Refusal> {
        let wish = Wish::read(body, writer.email.as_deref())?;
        let (state, own) = (self.clone(), cx.clone());
        let work = async move { state.open(&own, &writer, &wish).await };
        cx.db.run_to_end(work).await
    }

    async fn open(&self, cx: &Cx, writer: &Writer, wish: &Wish) -> Result<Opened, Refusal> {
        let (db, me) = (&cx.db, writer.me);
        let listing = self.listing(cx, &wish.listing_id).await?;
        let Some(listing) = listing.filter(|listing| listing.verified) else {
            return not_found();
        };
        let owner = listing.owner;
        if wish.by_agent {
            // A teacher gets a fixed opener and an email, nobody reads a shop without an owner, and a desk is ours.
            if listing.is_teacher() || owner.is_none() || is_eno_desk(&listing.seller_id) {
                return forbidden();
            }
            // ⛔ Its own bucket, not the one of the person's MCP agents. Charged after the refusals above, which cost nothing.
            let (key, day) = (format!("agent:{me}"), Window::hours(24));
            let budget =
                db.rate_limit_strict("agent-webmcp-chat", &key, AGENT_NEW_THREADS_PER_DAY, day);
            if !budget.await.success {
                return no(StatusCode::TOO_MANY_REQUESTS, code!("rate_limited"));
            }
        }
        let with_teacher = if listing.is_teacher() {
            thread_on(db, &listing.id, me).await?
        } else {
            None
        };
        // ⛔ A teacher who took the profile down is not reachable, and it reads like a listing that never was.
        if listing.is_teacher() && !listing.is_active() && with_teacher.is_none() {
            return not_found();
        }
        // Nobody reads a thread about a listing of another site. The predicate of the listing's page: a link that it does not trust makes
        // an ordinary listing.
        if safe_affiliate_url(listing.affiliate_url.as_deref()).is_some() {
            return conflict(code!("reference_listing"));
        }
        if owner == Some(me) {
            return bad(code!("own_listing"));
        }
        if is_blocked_between(cx, Some(me), owner).await? {
            return no(StatusCode::FORBIDDEN, code!("blocked"));
        }
        let email = writer.email.as_deref();
        if listing.is_teacher() {
            self.admit_to_teacher(cx, writer, wish, &listing, with_teacher.is_some())
                .await?;
        } else {
            let seat = SeatOpts {
                actor_email: Some(email),
                ..SeatOpts::default()
            };
            if review_seat_meets_teacher(db, me, owner, seat).await? {
                return forbidden();
            }
        }
        pass_gate(db, me, &listing).await?;
        refuse_visa(cx, writer, wish, &listing).await?;
        if wish.offer.is_some() {
            // Only an offer: a question about a sold thing is fine.
            if !listing.is_active() {
                return conflict(code!("listing_unavailable"));
            }
            let kind = Some(listing.listing_type.as_str());
            if !takes_offers(listing.negotiable, kind) {
                // Not for a job or a wanted ad: an old page may still have shown the button.
                if !listing.negotiable && !offerless_type(kind) {
                    record_fixed_price_offer_attempt(db, me).await;
                }
                return conflict(code!("not_negotiable"));
            }
        }
        let gates = gates(cx);
        let texts = [Some(wish.text.as_str())];
        let edition = Edition::Marketplace;
        if refuse_objectionable(db, &gates, edition, UgcSurface::Chat, &texts).await {
            return bad(code!("objectionable_content"));
        }
        // PostgreSQL takes no NUL in a text: refused before anything is written (decision 27).
        if wish.text.contains('\0') {
            return bad(code!("bad_request"));
        }
        let scope = self.scope(cx)?;
        let opener = Opener {
            cx,
            scope,
            me,
            session: writer.session,
            listing: &listing,
            wish,
        };
        opener
            .resolve(self.pool(cx), writer.ip.as_deref())
            .await
            .or_else(|halt| match halt {
                Halt::OnlyOpened(opened) => Ok(*opened),
                Halt::Refused(refusal) => Err(refusal),
            })
    }

    /// A listing this site shows, teachers too.
    async fn listing(&self, cx: &Cx, id: &str) -> Result<Option<Listing>, Refusal> {
        let memo = RequestMemo::new();
        let scope = self.scope(cx)?.scoped_listing(Some(&memo), true).await?;
        if id.contains('\0') {
            return Ok(None);
        }
        let Sellers { only, never } = scope.seller.into();
        let listing = sqlx::query_as(
            r#"SELECT l.id, l.title, l.verified, l.status, l.negotiable, l."listingType" AS listing_type, l."affiliateUrl" AS affiliate_url,
                      c.slug AS category, l."subcategorySlug" AS subcategory, l."sellerId" AS seller_id, s."ownerId" AS owner
               FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" JOIN "Category" c ON c.id = l."categoryId"
               WHERE l.id = $1 AND l."sellerId" <> ALL($2) AND ($3::text[] IS NULL OR l."sellerId" = ANY($3))"#,
        )
        .bind(id)
        .bind(never)
        .bind(only)
        .fetch_optional(&cx.db)
        .await?;
        Ok(listing)
    }

    /// The ladder of `dm_quota`: so many new teachers a day. An early answer; what holds is [`open_teacher_thread`].
    async fn admit_to_teacher(
        &self,
        cx: &Cx,
        writer: &Writer,
        wish: &Wish,
        listing: &Listing,
        has_thread: bool,
    ) -> Result<(), Refusal> {
        // ⛔ Not into a thread it already has, either.
        if is_review_seat_email(writer.email.as_deref()) {
            return Err(Refusal::Ladder(revoked_standing(DbTime::now())));
        }
        if has_thread {
            return Ok(());
        }
        // It would use up a place and ring the teacher about nothing.
        if wish.sends_nothing() {
            return bad(code!("empty"));
        }
        let (keys, ip, id) = (self.pool(cx), writer.ip.as_deref(), Some(&*listing.id));
        let now = DbTime::now();
        let standing = teacher_dm_standing(&cx.db, keys, writer.me, ip, id, now).await?;
        // A second tap may find the thread of the first.
        if standing.remaining <= 0 && !standing.has_thread() {
            return Err(Refusal::Ladder(standing));
        }
        Ok(())
    }
}

async fn limit(cx: &Cx, caller: &Caller) -> Result<(), ApiError> {
    let limit = Limit {
        strict: caller.strict(CREATE.strict),
        ..CREATE
    };
    enforce(&cx.db, &limit, &caller.limit_key()).await
}

fn gates(cx: &Cx) -> Gates {
    let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    Gates::parse(gates.unwrap_or_default())
}

/// The caller's own thread about a listing: there is one at most.
async fn thread_on(
    db: &Db,
    listing_id: &str,
    me: Uuid,
) -> Result<Option<(String, DbTime)>, DbError> {
    let thread = sqlx::query_as(
        r#"SELECT id, "lastMessageAt" FROM "Conversation" WHERE "listingId" = $1 AND "buyerProfileId" = $2"#,
    );
    let thread = thread.bind(listing_id).bind(me);
    Ok(thread.fetch_optional(db).await?)
}

/// Suspension stops everybody. The cap of new chats for a new account lets it go on with a shop it already writes to, and is not for
/// teachers, who have the ladder.
async fn pass_gate(db: &Db, me: Uuid, listing: &Listing) -> Result<(), Refusal> {
    let Some(gate) = conversation_gate(db, me).await? else {
        return Ok(());
    };
    if gate.error == "account_suspended" {
        return Err(Refusal::Gate(gate));
    }
    if listing.is_teacher() && gate.error == "probation_conversation_cap" {
        return Ok(());
    }
    let known: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Conversation" WHERE "sellerId" = $1 AND "buyerProfileId" = $2 AND "listingId" IS NOT NULL)"#,
    )
    .bind(&listing.seller_id)
    .bind(me)
    .fetch_one(db)
    .await?;
    if known {
        Ok(())
    } else {
        Err(Refusal::Gate(gate))
    }
}

/// ⛔ No chat about eno's own e-Visas: TypeScript starts an application there, which this site does not offer. Such a listing is out of
/// the scope already; what the scope let through, and what cannot be told, reads as not there.
async fn refuse_visa(
    cx: &Cx,
    writer: &Writer,
    wish: &Wish,
    listing: &Listing,
) -> Result<(), Refusal> {
    let subcategory = listing.subcategory.as_deref();
    let named = subcategory == Some(VISA_SUBCATEGORY_SLUG);
    // The desk's products are in that subcategory or in none.
    if !named && subcategory.is_some() {
        return Ok(());
    }
    let product = is_visa_shop_listing(cx, &listing.id).await?;
    if wish.by_agent && product {
        return forbidden();
    }
    // Also a partner's.
    if ios_hide_visa_for(&gates(cx), writer.user_agent.as_deref())
        && (product || is_evisa_product_listing(&listing.category, subcategory))
    {
        return Err(Refusal::IosApp);
    }
    let maybe = match visa_shop_seller(&cx.db, &cx.config).await {
        Some(desk) => desk.id == listing.seller_id,
        // Then only the subcategory can say it.
        None => named,
    };
    if product || maybe {
        return not_found();
    }
    Ok(())
}

/// Why a message was not sent, or not the whole.
enum Halt {
    /// Into a teacher's thread nothing more goes now. An opener only opens the chat, so the answer is the thread.
    OnlyOpened(Box<Opened>),
    Refused(Refusal),
}

impl<E: Into<Refusal>> From<E> for Halt {
    fn from(error: E) -> Self {
        Self::Refused(error.into())
    }
}

fn only_opened(id: &str, why: GuardRefusal) -> Halt {
    Halt::OnlyOpened(Box::new(Opened {
        id: id.to_owned(),
        created: false,
        message: None,
        held: (why == GuardRefusal::Cap).then_some("teacher_awaiting_reply"),
    }))
}

/// Why a thread was neither made nor moved.
enum Unmade {
    Refused(ApiError),
    Db(DbError),
}

fn gone() -> ApiError {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND)
}

impl<E: Into<DbError>> From<E> for Unmade {
    fn from(error: E) -> Self {
        Self::Db(error.into())
    }
}

impl From<Unmade> for Refusal {
    fn from(why: Unmade) -> Self {
        match why {
            Unmade::Refused(refusal) => refusal.into(),
            Unmade::Db(error) => error.into(),
        }
    }
}

/// A thread with the same shop.
#[derive(FromRow)]
struct Candidate {
    id: String,
    listing_id: Option<String>,
}

/// A wish nothing stands against any more.
struct Opener<'a> {
    cx: &'a Cx,
    scope: &'a EditionScope,
    me: Uuid,
    session: Option<Uuid>,
    listing: &'a Listing,
    wish: &'a Wish,
}

impl Opener<'_> {
    fn db(&self) -> &Db {
        &self.cx.db
    }

    /// The thread the message belongs into: the one about this listing, else one with the same shop, else a new one.
    async fn resolve(&self, pool: &PoolSecret, ip: Option<&str>) -> Result<Opened, Halt> {
        let listing = self.listing;
        // First, because moving another thread here would run into it.
        if let Some((id, last)) = thread_on(self.db(), &listing.id, self.me).await? {
            let first = self.may_go_in(&id).await?;
            let message = self.deliver(&id).await?;
            if first || is_quiet_gap(Some(last), DbTime::now()) {
                self.ring_teacher(&id, message.as_ref());
            }
            return Ok(opened(id, false, message));
        }
        if listing.is_teacher() {
            return self.open_teacher(pool, ip).await;
        }
        if let Some(candidate) = self.same_shop().await? {
            let id = self.move_here(candidate).await?;
            let message = self.deliver(&id).await?;
            return Ok(opened(id, false, message));
        }
        let lost = match self.create().await {
            Ok(id) => {
                let message = self.deliver(&id).await?;
                self.first_lead(&id);
                return Ok(opened(id, true, message));
            }
            Err(Unmade::Db(error)) if error.kind() == DbErrorKind::UniqueViolation => {
                self.winner().await?
            }
            Err(error) => return Err(error.into()),
        };
        // Another request was faster. Its thread may be gone again, and then the place is free.
        let (id, created) = match lost {
            Some(winner) => (self.move_here(winner).await?, false),
            None => (self.create().await?, true),
        };
        let message = self.deliver(&id).await?;
        Ok(opened(id, created, message))
    }

    /// ⛔ Only under the ladder's lock, which counts the day again. A teacher's thread is never made or moved in another way.
    async fn open_teacher(&self, pool: &PoolSecret, ip: Option<&str>) -> Result<Opened, Halt> {
        let wanted = OpenThread {
            profile: self.me,
            listing_id: self.listing.id.clone(),
            seller_id: self.listing.seller_id.clone(),
            seller_profile: self.listing.owner,
            ip: ip.map(str::to_owned),
        };
        let (id, created, first) = match open_teacher_thread(self.db(), pool, wanted).await? {
            dm_quota::Opened::Refused(standing) => return Err(Refusal::Ladder(standing).into()),
            dm_quota::Opened::Created(id) => (id, true, true),
            dm_quota::Opened::Existing(id) => {
                let first = self.may_go_in(&id).await?;
                (id, false, first)
            }
        };
        let message = self.deliver(&id).await?;
        if first {
            self.ring_teacher(&id, message.as_ref());
        }
        Ok(opened(id, created, message))
    }

    /// Before a message goes into a teacher's thread that is there: the same words again, or a third message without an answer, only open
    /// it. In this order, so that a second tap on "Message" is no refusal. Answers whether the thread is still empty.
    async fn may_go_in(&self, id: &str) -> Result<bool, Halt> {
        if !self.listing.is_teacher() || self.wish.sends_nothing() {
            return Ok(false);
        }
        let (db, me, teacher) = (self.db(), self.me, self.listing.owner);
        let text = self.wish.offer.is_none().then_some(&*self.wish.text);
        let tail = opener_against(db, id, me, teacher, text).await?;
        if tail.repeat {
            return Err(only_opened(id, GuardRefusal::Repeat));
        }
        if !may_write_to_teacher(db, id, me, teacher).await? {
            return Err(only_opened(id, GuardRefusal::Cap));
        }
        Ok(tail.empty)
    }

    /// The offer first, without words, then the note. Answers with the first of them.
    async fn deliver(&self, id: &str) -> Result<Option<SerializedMessage>, Halt> {
        let text = &self.wish.text;
        let sent = if let Some(amount) = self.wish.offer {
            let offer = self.put(id, "", Some(amount)).await?;
            if !text.is_empty() {
                self.put(id, text, None).await?;
            }
            offer
        } else if text.is_empty() {
            return Ok(None);
        } else {
            self.put(id, text, None).await?
        };
        if by_next(&self.cx.config) {
            tell_next(self.cx, sent.id.clone(), DbTime::now());
            return Ok(Some(sent));
        }
        let (cx, scope, id) = (self.cx.clone(), self.scope.clone(), id.to_owned());
        self.db()
            .spawn_tracked("conversations.partner welcome", AFTER, async move {
                maybe_send_partner_welcome(&cx, &scope, &id, DbTime::now()).await;
            });
        Ok(Some(sent))
    }

    async fn put(
        &self,
        id: &str,
        text: &str,
        offer: Option<f64>,
    ) -> Result<SerializedMessage, Halt> {
        let convo = ConvoForSend {
            id: id.to_owned(),
            buyer_profile_id: self.me,
            seller_profile_id: self.listing.owner,
            listing_id: Some(self.listing.id.clone()),
            visa_application_id: None,
        };
        let opts = SendOpts {
            kind: if offer.is_some() {
                PlainKind::Offer
            } else {
                PlainKind::Text
            },
            offer_amount: offer,
            reply_to_id: None,
            session: self.session,
        };
        if !self.listing.is_teacher() {
            return Ok(insert_message(self.cx, &convo, self.me, text, opts).await?);
        }
        // ⛔ The rules of `may_go_in` once more under the thread's lock: two taps at once both passed there.
        let thread = TeacherThread {
            conversation_id: convo.id.clone(),
            guard: self.listing.owner.map(|teacher| TeacherGuard {
                buyer: self.me,
                teacher,
                repeat_of: offer.is_none().then(|| text.to_owned()),
            }),
        };
        let send = |thread: TeacherThread| {
            let options = TxOptions::default();
            insert_message_with(self.cx, options, &convo, self.me, text, opts, move |tx| {
                Box::pin(async move { thread.hold(tx).await })
            })
        };
        let sent = send_to_teacher_guarded(thread, send).await?;
        sent.map_err(|why| only_opened(id, why))
    }

    /// Only where something was sent, and only to a teacher who is on show.
    fn ring_teacher(&self, id: &str, sent: Option<&SerializedMessage>) {
        let listing = self.listing;
        let teacher = listing
            .owner
            .filter(|_| sent.is_some() && listing.is_teacher() && listing.is_active());
        let Some(teacher) = teacher else { return };
        let (cx, id, listing) = (self.cx.clone(), id.to_owned(), listing.id.clone());
        self.db()
            .spawn_tracked("conversations.ring teacher", AFTER, async move {
                notify_teacher_of_message(&cx, teacher, &id, Some(&listing)).await;
            });
    }

    async fn create(&self) -> Result<String, Unmade> {
        let id = cuid();
        if self.session.is_some() {
            let made: String = sqlx::query_scalar("SELECT public.begin_thread($1, $2, $3, $4)")
                .bind(&id)
                .bind(self.me)
                .bind(self.session)
                .bind(&self.listing.id)
                .fetch_one(self.db().one_write())
                .await?;
            return match made.as_str() {
                "ok" => Ok(id),
                "no_session" => Err(Unmade::Refused(ApiError::auth_required())),
                "too_many" => Err(Unmade::Refused(ApiError::rate_limited(CREATE.window_sec))),
                // Taken down since it was read.
                _ => Err(Unmade::Refused(gone())),
            };
        }
        sqlx::query(
            r#"INSERT INTO "Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, $6)"#,
        )
        .bind(&id)
        .bind(&self.listing.id)
        .bind(self.me)
        .bind(&self.listing.seller_id)
        .bind(self.listing.owner)
        .bind(DbTime::now())
        .execute(self.db().one_write())
        .await?;
        Ok(id)
    }

    /// The caller's newest threads with this shop, without those about a teacher: one of these never becomes a chat about a thing.
    async fn with_shop(&self, most: i64) -> Result<Vec<Candidate>, DbError> {
        Ok(sqlx::query_as(
            r#"SELECT c.id, c."listingId" AS listing_id FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId"
               WHERE c."sellerId" = $1 AND c."buyerProfileId" = $2 AND (c."listingId" IS NULL OR l."listingType" <> $3)
               ORDER BY c."lastMessageAt" DESC, c.id DESC LIMIT $4"#,
        )
        .bind(&self.listing.seller_id)
        .bind(self.me)
        .bind(TEACHER_LISTING_TYPE)
        .bind(most)
        .fetch_all(self.db())
        .await?)
    }

    /// One buyer has one thread with a shop, and it follows the listing asked about. ⛔ But a trip or a visa stays what it is: eno's desk
    /// sells both from one shop.
    async fn same_shop(&self) -> Result<Option<Candidate>, DbError> {
        let threads = self.with_shop(20).await?;
        if threads.is_empty() {
            return Ok(None);
        }
        let kinds = thread_kind_resolver(self.db(), &self.cx.config).await;
        let wanted = kinds.kind(Some(&self.listing.id));
        let mut threads = threads.into_iter();
        Ok(threads.find(|thread| kinds.kind(thread.listing_id.as_deref()) == wanted))
    }

    /// Whose thread took the place of ours.
    async fn winner(&self) -> Result<Option<Candidate>, DbError> {
        if let Some((id, _)) = thread_on(self.db(), &self.listing.id, self.me).await? {
            let listing_id = Some(self.listing.id.clone());
            return Ok(Some(Candidate { id, listing_id }));
        }
        Ok(self.with_shop(1).await?.pop())
    }

    /// Points a thread at this listing and answers with the thread to write into.
    ///
    /// ⛔ One with an open or accepted offer, or a deal, stays where it is: these belong to its listing, and the seller would accept the
    /// price of a phone for a laptop.
    async fn move_here(&self, candidate: Candidate) -> Result<String, Unmade> {
        let db = self.db();
        if candidate.listing_id.as_deref() == Some(&*self.listing.id) {
            return Ok(candidate.id);
        }
        if self.session.is_some() {
            let moved = sqlx::query_scalar("SELECT public.move_thread($1, $2, $3, $4)")
                .bind(&candidate.id)
                .bind(self.me)
                .bind(self.session)
                .bind(&self.listing.id);
            let moved: Result<String, DbError> =
                moved.fetch_one(db.one_write()).await.map_err(Into::into);
            let moved = match moved.as_deref() {
                Ok("no_session") => return Err(Unmade::Refused(ApiError::auth_required())),
                Ok("not_found") => return Err(Unmade::Refused(gone())),
                Ok(answer) => Ok(answer == "moved"),
                Err(_) => moved.map(|_| false),
            };
            return self.moved(candidate, moved).await;
        }
        let offer: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND kind = 'offer' AND "offerStatus" IN ('pending', 'accepted'))"#,
        )
        .bind(&candidate.id)
        .fetch_one(db)
        .await?;
        // Not to move is always safe, so a look-up that fails counts as a deal.
        if offer || thread_holds_deal(db, &candidate.id).await.unwrap_or(true) {
            return self.own_thread().await;
        }
        let (id, listing_id) = (candidate.id.clone(), self.listing.id.clone());
        let moved = db.transaction::<bool, DbError, _>(move |tx| {
            Box::pin(async move {
                // ⛔ The seller's confirmation of a deal takes the same lock and reads the listing under it.
                sqlx::query(r#"SELECT 1 FROM "Conversation" WHERE id = $1 FOR UPDATE"#)
                    .bind(&id)
                    .execute(&mut **tx)
                    .await?;
                if thread_holds_deal_tx(tx, &id).await? {
                    return Ok(false);
                }
                let moved =
                    sqlx::query(r#"UPDATE "Conversation" SET "listingId" = $2 WHERE id = $1"#)
                        .bind(&id)
                        .bind(&listing_id)
                        .execute(&mut **tx)
                        .await?;
                if moved.rows_affected() == 0 {
                    return Err(sqlx::Error::RowNotFound.into());
                }
                Ok(true)
            })
        });
        let moved = moved.await;
        self.moved(candidate, moved).await
    }

    async fn moved(
        &self,
        candidate: Candidate,
        moved: Result<bool, DbError>,
    ) -> Result<String, Unmade> {
        match moved {
            Ok(true) => Ok(candidate.id),
            Ok(false) => self.own_thread().await,
            Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
                let winner = thread_on(self.db(), &self.listing.id, self.me).await?;
                Ok(winner.map_or_else(
                    || {
                        // Better under an old headline than not at all.
                        let (candidate, listing_id) = (&candidate.id, &self.listing.id);
                        tracing::error!(
                            candidate,
                            listing_id,
                            "[conversations] retarget collided but the winning thread was gone"
                        );
                        candidate.clone()
                    },
                    |(id, _)| id,
                ))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The thread about this listing, made if it is not there.
    async fn own_thread(&self) -> Result<String, Unmade> {
        match thread_on(self.db(), &self.listing.id, self.me).await? {
            Some((id, _)) => Ok(id),
            None => self.create().await,
        }
    }

    /// Tells the seller, once, that somebody asks about the listing for the first time.
    fn first_lead(&self, id: &str) {
        let Some(seller) = self.listing.owner else {
            return;
        };
        if by_next(&self.cx.config) {
            return tell_next_of_first_lead(self.cx, id.to_owned());
        }
        let (cx, id) = (self.cx.clone(), id.to_owned());
        let listing = self.listing.id.clone();
        let title = cut_text(&self.listing.title, MAX_TITLE);
        self.db()
            .spawn_tracked("conversations.first lead", AFTER, async move {
                if let Err(error) = tell_first_lead(&cx, seller, &id, &listing, &title).await {
                    tracing::error!(%error, "[conversations] first-lead milestone");
                }
            });
    }
}

fn opened(id: String, created: bool, message: Option<SerializedMessage>) -> Opened {
    Opened {
        id,
        created,
        message,
        held: None,
    }
}

/// Next tells the seller, once for a thread.
fn tell_next_of_first_lead(cx: &Cx, thread: String) {
    let bridge = cx.bridge.clone();
    follow_up(cx, move || {
        let (bridge, thread) = (bridge.clone(), thread.clone());
        async move { bridge.thread_begun(&thread).await }
    });
}

async fn tell_first_lead(
    cx: &Cx,
    seller: Uuid,
    id: &str,
    listing_id: &str,
    title: &str,
) -> Result<(), DbError> {
    let threads: Vec<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Conversation" WHERE "listingId" = $1 LIMIT 2"#)
            .bind(listing_id)
            .fetch_all(&cx.db)
            .await?;
    if threads.len() != 1 {
        return Ok(());
    }
    // The page turns the bell into the seller's language; the push is written in it.
    let head = "First interested buyer!";
    let body = format!("\"{title}\" just got its first message — reply quickly to keep them.");
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "conversationId", "listingId", read, "createdAt")
           VALUES ($1, $2, 'milestone', $3, $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(seller)
    .bind(head)
    .bind(&body)
    .bind(id)
    .bind(listing_id)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    let locale: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT locale FROM "Profile" WHERE id = $1"#)
            .bind(seller)
            .fetch_optional(&cx.db)
            .await?;
    let (head, body) = match pick_locale(locale.flatten().as_deref()) {
        Locale2::Vi => (
            "Người mua đầu tiên quan tâm!",
            format!("\"{title}\" vừa nhận tin nhắn đầu tiên — trả lời sớm để giữ khách."),
        ),
        Locale2::En => (head, body),
    };
    let push = PushInput {
        title: PushText::Plain(head.to_owned()),
        body: Some(PushText::Plain(body)),
        url: Some(format!("/messages/{id}")),
        tag: Some(format!("convo-{id}")),
        badge: None,
        silent: None,
        ring: None,
    };
    send_push_to_profile(cx, seller, push, &PushDelivery::default()).await?;
    Ok(())
}

// ---- GET.

/// A [`SellerFilter`] as the two lists a query binds.
struct Sellers {
    /// None: all.
    only: Option<Vec<String>>,
    never: Vec<String>,
}

impl From<Option<SellerFilter>> for Sellers {
    fn from(filter: Option<SellerFilter>) -> Self {
        let (only, never) = filter.map_or((None, None), |filter| (filter.r#in, filter.not_in));
        Self {
            only,
            never: never.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Inbox {
    pub conversations: Vec<InboxRow>,
}

/// Its keys in the order of the TypeScript.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxRow {
    pub id: String,
    /// None in a thread with a desk, which has no listing.
    pub listing_id: Option<String>,
    pub listing_title: Option<String>,
    /// The first of the stored pictures, whatever stands there.
    pub listing_image: Value,
    pub last_message_at: DbTime,
    pub last_message_text: Option<String>,
    pub last_offer: Option<LastOffer>,
    pub unread: i32,
    /// `visa`, `itinerary` or `listing`.
    pub kind: &'static str,
    pub counterpart: Counterpart,
}

/// Of the newest message, where that is an offer.
#[derive(Clone, Debug, Serialize)]
pub struct LastOffer {
    pub mine: bool,
    pub amount: Option<f64>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counterpart {
    pub name: String,
    pub avatar_color: String,
    pub avatar_url: Option<String>,
}

#[derive(FromRow)]
struct Row {
    id: String,
    last_message_at: DbTime,
    last_message_text: Option<String>,
    buyer: Uuid,
    buyer_unread: i32,
    seller_unread: i32,
    buyer_deleted_at: Option<DbTime>,
    seller_deleted_at: Option<DbTime>,
    listing_id: Option<String>,
    listing_title: Option<String>,
    images: Option<String>,
    shop_name: String,
    shop_color: String,
    shop_picture: Option<String>,
    owner_picture: Option<String>,
    owner_type: Option<String>,
    buyer_name: Option<String>,
    buyer_email: Option<String>,
    buyer_color: String,
    buyer_picture: Option<String>,
    sender: Option<Uuid>,
    message_kind: Option<String>,
    offer_status: Option<String>,
    offer_amount: Option<f64>,
}

impl Row {
    /// Hidden by this side, and nothing has come since.
    fn is_hidden_from(&self, me: Uuid) -> bool {
        let hidden = if self.buyer == me {
            self.buyer_deleted_at
        } else {
            self.seller_deleted_at
        };
        hidden.is_some_and(|at| self.last_message_at <= at)
    }

    fn shown_to(self, me: Uuid, kind: &'static str) -> InboxRow {
        // With oneself: the buyer's view.
        let buyer = self.buyer == me;
        let is_offer = self.message_kind.as_deref() == Some("offer");
        let counterpart = if buyer {
            let owner = (self.owner_picture.as_deref(), self.owner_type.as_deref());
            let picture = storefront_avatar_url(self.shop_picture.as_deref(), Some(owner));
            Counterpart {
                avatar_url: picture.map(str::to_owned),
                name: self.shop_name,
                avatar_color: self.shop_color,
            }
        } else {
            let name = self.buyer_name.filter(|name| !name.is_empty());
            Counterpart {
                name: name
                    .or_else(|| mask_email_handle(self.buyer_email.as_deref()))
                    .unwrap_or_else(|| "Buyer".to_owned()),
                avatar_color: self.buyer_color,
                avatar_url: self.buyer_picture,
            }
        };
        InboxRow {
            id: self.id,
            listing_id: self.listing_id,
            listing_title: self.listing_title,
            listing_image: self.images.as_deref().map_or(Value::Null, first_image),
            last_message_at: self.last_message_at,
            last_message_text: self.last_message_text,
            last_offer: is_offer.then(|| LastOffer {
                mine: self.sender == Some(me),
                amount: self.offer_amount.map(float15),
                status: self.offer_status,
            }),
            unread: if buyer {
                self.buyer_unread
            } else {
                self.seller_unread
            },
            kind,
            counterpart,
        }
    }
}

/// `JSON.parse(images || '[]')[0] ?? null`, and null where that throws.
fn first_image(images: &str) -> Value {
    let first = match json::parse(images) {
        Ok(Value::Array(images)) => images.into_iter().next(),
        Ok(Value::Object(mut images)) => images.remove("0"),
        Ok(Value::String(text)) if !text.is_empty() => Some(utf16_slice(&text, 0, Some(1)).into()),
        _ => None,
    };
    first.unwrap_or_default()
}

impl Conversations {
    /// The newest 100 threads of `me`, on either side; fewer when some of them are hidden. `session`: the person's, or None for an AI
    /// agent from the MCP server.
    ///
    /// ⛔ An admin also sees the support desk's threads, which belong to nobody. An agent acts for a person, never for the desk.
    ///
    /// # Errors
    /// Only [`Refusal::Failed`].
    pub async fn inbox(
        &self,
        cx: &Cx,
        me: Uuid,
        session: Option<&admin::Caller>,
    ) -> Result<Inbox, Refusal> {
        let memo = RequestMemo::new();
        let scope = self.scope(cx)?.seller_scope(Some(&memo)).await?;
        let Sellers { only, never } = scope.into();
        let operator = match session {
            // The token's own word costs nothing and says no for nearly everybody; a yes is confirmed by the auth server.
            Some(session) => session.admin_by_claims().await && session.admin().await.is_some(),
            None => false,
        };
        // In the query, so that a page stays a page.
        let blocked = blocked_conversation_ids(cx, me).await?;
        // The scope is not for the desk, which has no owner an allow-list could name. "Message support" opens a thread on the tap: until
        // something is written the desk does not see it.
        let rows: Vec<Row> = sqlx::query_as(
            r#"SELECT id, last_message_at, last_message_text, buyer, buyer_unread, seller_unread, buyer_deleted_at, seller_deleted_at, listing_id,
                      listing_title, images, shop_name, shop_color, shop_picture, owner_picture, owner_type, buyer_name, buyer_email, buyer_color,
                      buyer_picture, sender, message_kind, offer_status, offer_amount
               FROM public.own_inbox($1, $2, $3, $4, $5)"#,
        )
        .bind(me)
        .bind(never)
        .bind(only)
        .bind(operator)
        .bind(blocked)
        .fetch_all(&cx.db)
        .await?;
        let shown: Vec<Row> = rows.into_iter().filter(|c| !c.is_hidden_from(me)).collect();
        let kinds = if shown.iter().any(|c| c.listing_id.is_some()) {
            thread_kind_resolver(&cx.db, &cx.config).await
        } else {
            Default::default()
        };
        let conversations = shown.into_iter().map(|c| {
            let kind = kinds.kind(c.listing_id.as_deref()).as_str();
            c.shown_to(me, kind)
        });
        Ok(Inbox {
            conversations: conversations.collect(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_tests.rs"]
mod tests;
