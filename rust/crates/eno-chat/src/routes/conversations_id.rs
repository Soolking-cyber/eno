//! `src/app/api/conversations/[id]/route.ts`; unit `shared:app/api/conversations/[id]#1`, note `shared-app_api_conversations_id_-1.md`.
//!
//! One thread: GET reads it, DELETE hides it from the caller's own inbox. The open page asks every 15 seconds, so each read below stands
//! behind the condition under which its answer is needed, and a poll with nothing unread writes nothing.
//!
//! ⛔ A message its sender took back, an account id, a phone number that is not the caller's own and the path of a private video never leave.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, header::USER_AGENT, request::Parts},
    response::{IntoResponse, Response},
};
use eno_base::{
    acting_account::acting_account_mismatch,
    app_review_gates::Gates,
    edition::EditionConfig,
    eno_run_partners::is_eno_run_partner,
    evisa_listing::is_evisa_product_listing,
    ios_hide_visa::ios_hide_visa_for,
    last_seen::day_coarse,
    rental_check_desk_ids::RENTAL_DESK_SELLER_IDS,
    service_deal::{
        DealKind, DealListing, DealRow, DealScope, DealState, confirms_left, deal_in_scope,
        deal_requested, deal_state, may_review_service_deal, withdraw_until,
    },
    storefront_avatar::storefront_avatar_url,
    support_thread::SUPPORT_SELLER_ID,
    taxonomy::takes_offers,
    teachers_constants::TEACHER_LISTING_TYPE,
    teachers_job_dms_constants::JOBS_DESK_SELLER_ID,
    trade_loop::{SaleFacts, may_review_deal},
    utils::mask_email_handle,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    storefront_gone::{is_public_listing, is_storefront_gone},
    supabase_server_fetch::SupabaseHttp,
    thread_kind::{ThreadKind, thread_kind},
};
use eno_db::{BoxFuture, Db, DbError, DbTime, float15};
use eno_guard::{ApiError, ClientIp, Json, code, exports};
use eno_listings::{
    partner_buy::partner_buy_url,
    sale_loop::{SALE_FACTS_COLUMNS, SaleFactsRow},
    service_deal_server::{
        ThreadListingBits, deal_listing_compliance, read_deal_confirmation_soft,
    },
};
use eno_messages::{
    chat_review::{ChatReviewContext, ReviewedListing, ReviewingBuyer, may_review_chat},
    chat_review_server::{ThreadRef, read_chat_review_facts},
    messages::{MessageRow, SerializedMessage, newest_messages, serialize_message},
    reaction_tally::TopReactions,
};
use eno_session::admin::{Caller, put_set_cookies};
use eno_teachers::{
    job_dms_consent::job_dm_consented,
    share::{VideoShare, teacher_video_state},
    writer_verified::{WriterVerified, writer_verified},
};
use eno_trust::{
    enforcement::messaging_gate,
    native_push::sync_badge_to_profile,
    teachers_identity_mark::{MarkInput, mark_shown_on_card},
    user_blocks::{BlockState, block_state_between},
};
use js_compat::{json, text::utf16_slice, url::Query};
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow};
use uuid::Uuid;

const PATH: &str = "/api/conversations/{id}";
/// The newest messages of a thread; older ones are not sent.
const MESSAGES: i64 = 200;
const NEW_ACCOUNT_MS: i64 = 30 * 86_400_000;
const PARTNER_WELCOME: &str = "partner_welcome";
const BADGE_LIMIT: Duration = Duration::from_secs(15);

/// The e-Visa part of a thread that is bound to a case: `visaThreadContext`. Chat does not know visa (decision 60), so Next gives it. It
/// holds public facts only, nothing of the applicant.
pub trait VisaThreads: Send + Sync {
    /// The value of `visa` in the answer, as it is.
    fn context(&self, application_id: Uuid) -> BoxFuture<'_, Result<Value, Error>>;
}

/// ⚠️ Without [`VisaThreads`] a thread with a visa case shows its cards as history, as TypeScript does when the look-up fails. Switch the
/// route over with [`routes_with`] only.
pub fn routes() -> Router<Cx> {
    routes_with(Threads::default())
}

pub fn routes_with(threads: Threads) -> Router<Cx> {
    mount(Arc::new(threads))
}

/// Only the DELETE.
pub fn deletes() -> Router<Cx> {
    let threads = Arc::new(Threads::default());
    let delete = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        delete(&threads, cx, id, request).await
    };
    Router::new().route(PATH, exports().delete(delete).done())
}

fn mount(threads: Arc<Threads>) -> Router<Cx> {
    let for_delete = threads.clone();
    let delete = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        delete(&for_delete, cx, id, request).await
    };
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        let query = Query::parse(request.uri.query().unwrap_or_default());
        let is_on = |name: &str| query.get(name) == Some("1");
        // A HEAD shows nobody anything.
        let peek = request.method == Method::HEAD || is_on("peek");
        let flags = ReadFlags::new(peek, is_on("opened"));
        let (reader, agent) = (threads.clone(), user_agent(&request.headers));
        let work = async move |cx: Cx, session: Arc<Caller>, me: Uuid| {
            let person = Reader::Person { me, session };
            let db = cx.db.clone();
            // It goes on if the visitor leaves: the unread count and the bell are cleared together.
            let read = db.run_to_end(async move {
                let read = reader.read(&cx, &person, &id, flags, agent.as_deref());
                read.await
            });
            read.await.map(|thread| Json(thread).into_response())
        };
        answer(&threads, &cx, &request, work).await
    };
    let route = exports().get(get).delete(delete).done();
    Router::new().route(PATH, route)
}

async fn delete(threads: &Threads, cx: Cx, id: String, request: Parts) -> Response {
    let headers = &request.headers;
    let work = async move |cx: Cx, session: Arc<Caller>, me: Uuid| {
        // ⛔ First: the tap waited five seconds for an undo, and the browser may have changed accounts by then.
        if acting_account_mismatch(headers, Some(me)) {
            return Err(Refusal::AccountChanged);
        }
        let db = cx.db.clone();
        let hidden = db.run_to_end(async move { hide(&cx, &session, me, &id).await });
        hidden
            .await
            .map(|()| StatusCode::NO_CONTENT.into_response())
    };
    answer(threads, &cx, &request, work).await
}

/// `auth: 'userId'`, then the work, then what a refusal says.
async fn answer(
    threads: &Threads,
    cx: &Cx,
    request: &Parts,
    work: impl AsyncFnOnce(Cx, Arc<Caller>, Uuid) -> Result<Response, Refusal>,
) -> Response {
    let Some(session) = threads.session(cx, request).map(Arc::new) else {
        return ApiError::auth_required().into_response();
    };
    let me = session.profile_id().await.filter(|id| !id.is_empty());
    let done = match me.map(Uuid::try_parse) {
        None => Err(Refusal::SignedOut),
        Some(Err(_)) => Err(Error::Other("the account is no uuid".to_owned()).into()),
        Some(Ok(me)) => work(cx.clone(), session.clone(), me).await,
    };
    let mut answer = done.unwrap_or_else(|refusal| {
        if let Refusal::Failed(error) = &refusal {
            let (path, method) = (request.uri.path(), request.method.as_str());
            tracing::error!(%error, op = "route.unhandled", path, method);
        }
        ApiError::from(refusal).into_response()
    });
    put_set_cookies(&session, answer.headers_mut());
    answer
}

/// JavaScript reads a header as Latin-1: each byte is one character.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(USER_AGENT)?.as_bytes();
    Some(value.iter().copied().map(char::from).collect())
}

/// Why there is no answer. Also the MCP tools read it.
#[derive(Debug)]
pub enum Refusal {
    SignedOut,
    /// The session is another account's by now.
    AccountChanged,
    /// No such thread, or one of the other site: the caller cannot tell which.
    NotFound,
    Forbidden,
    Failed(Error),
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

impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::SignedOut => Self::auth_required(),
            Refusal::AccountChanged => Self::new(code!("account_changed"), StatusCode::CONFLICT),
            Refusal::NotFound => Self::new(code!("not_found"), StatusCode::NOT_FOUND),
            Refusal::Forbidden => Self::new(code!("forbidden"), StatusCode::FORBIDDEN),
            Refusal::Failed(_) => Self::internal(),
        }
    }
}

/// Who reads.
#[derive(Debug)]
pub enum Reader {
    Person {
        me: Uuid,
        session: Arc<Caller>,
    },
    /// A person's AI agent, from the MCP server. ⛔ Never from anything in a request.
    Agent(Uuid),
}

impl Reader {
    fn me(&self) -> Uuid {
        match self {
            Self::Person { me, .. } | Self::Agent(me) => *me,
        }
    }

    /// Asks the auth server, and only for a person.
    async fn is_admin(&self) -> bool {
        match self {
            Self::Person { session, .. } => session.admin().await.is_some(),
            Self::Agent(_) => false,
        }
    }
}

/// `?peek=1` looks without marking anything read. `?opened=1` comes once, when the page opens: it clears the bell of this thread even with
/// nothing unread, and asks whether the buyer may rate the chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadFlags {
    peek: bool,
    opened: bool,
}

impl ReadFlags {
    /// A peek is never an open.
    #[must_use]
    pub fn new(peek: bool, opened: bool) -> Self {
        Self {
            peek,
            opened: opened && !peek,
        }
    }
}

/// The desks of "the eno team" without a listing. The support desk is none of them: it keeps its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Desk {
    Rental,
    Jobs,
}

#[must_use]
pub fn desk_of(seller_id: &str) -> Option<Desk> {
    if RENTAL_DESK_SELLER_IDS.contains(&seller_id) {
        return Some(Desk::Rental);
    }
    (seller_id == JOBS_DESK_SELLER_ID).then_some(Desk::Jobs)
}

/// The answer, its keys in the order of the TypeScript. What is left out where it says nothing has `skip_serializing_if`; the rest is there
/// also as null.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub me: Uuid,
    /// The caller's own number, for "Send my number" to a partner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub my_phone: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buy_url: Option<String>,
    pub kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desk: Option<Desk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_messages_on: Option<bool>,
    /// Only ever `true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub e_visa_product: Option<bool>,
    pub i_am_seller: bool,
    pub seller_is_partner: bool,
    pub teacher: Option<Teacher>,
    pub listing: Option<Listing>,
    pub counterpart_seen: bool,
    /// Before the first read: `counterpart_seen` speaks of the messages up to here.
    pub seen_as_of: DbTime,
    pub has_reviewed: bool,
    pub may_review_sale: bool,
    pub may_review_offer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub may_review_chat: Option<bool>,
    #[serde(flatten)]
    pub deal: DealKeys,
    pub counterpart: Counterpart,
    pub visa_application_id: Option<Uuid>,
    pub visa: Option<Value>,
    pub messages: Vec<Message>,
    pub top_reactions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<&'static str>,
    pub notifications_cleared: u64,
    pub open_cleared: bool,
}

/// The buyer's keys or the seller's, or none.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DealKeys {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub may_review_service: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deal_kind: Option<DealKind>,
    /// `pending`: the buyer has asked. `available`: the buyer may ask.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deal_request: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deal: Option<SellerDeal>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SellerDeal {
    pub kind: DealKind,
    pub state: DealState,
    pub confirms_left: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdraw_until: Option<DbTime>,
    /// Only ever `true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Teacher {
    pub shared: bool,
    pub live: bool,
    #[serde(flatten)]
    pub for_teacher: Option<ForTeacher>,
    /// For the school.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_identity_verified: Option<bool>,
    pub video: Option<Video>,
}

/// ⛔ The teacher's own facts, for the teacher alone.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForTeacher {
    /// Who is writing. None where it could not be read.
    pub writer_verified: Option<WriterVerified>,
    pub has_phone: bool,
    pub phone_shared: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub available: bool,
    pub share_on: bool,
    pub shared: bool,
    pub requested: bool,
    pub ask_again: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub id: String,
    pub title: String,
    /// The first of the stored pictures, whatever stands there.
    pub image: Value,
    pub price: f64,
    pub currency: String,
    pub price_unit: String,
    pub negotiable: bool,
    pub listing_type: String,
    pub availability_confirmed_at: Option<DbTime>,
    pub status: String,
    pub category_slug: String,
    pub subcategory_slug: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counterpart {
    pub name: String,
    pub avatar_color: String,
    pub avatar_url: Option<String>,
    pub seller_id: Option<String>,
    /// Whether the shop has a page to link.
    pub storefront: bool,
    pub trust: Option<Trust>,
    pub locale: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trust {
    pub trust_score: i32,
    pub trust_tier: String,
    pub member_since_year: i32,
    pub is_new: bool,
    /// ⛔ A day, never the moment.
    pub last_seen_day: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(flatten)]
    pub message: SerializedMessage,
    /// From the operator of the jobs desk. Only ever `true`, as the next.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_desk: Option<bool>,
    /// Written by eno itself: its links are drawn as links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_eno: Option<bool>,
}

fn only_true(yes: bool) -> Option<bool> {
    yes.then_some(true)
}

// ---- The rows.

#[derive(FromRow)]
struct Convo {
    id: String,
    buyer_id: Uuid,
    seller_profile_id: Option<Uuid>,
    buyer_unread: i32,
    seller_unread: i32,
    visa_application_id: Option<Uuid>,
    listing_id: Option<String>,
    contact_shared: bool,
    phone_shared: bool,
    requested_at: Option<DbTime>,
    shared_at: Option<DbTime>,
    revoked_at: Option<DbTime>,
    #[sqlx(flatten)]
    shop: Shop,
    owner_id: Option<Uuid>,
    shop_name: String,
    shop_color: String,
    shop_avatar: Option<String>,
    official_partner: bool,
    owner_seen: Option<DbTime>,
    owner_locale: Option<String>,
    owner_avatar: Option<String>,
    owner_type: Option<String>,
    owner_email: Option<String>,
    buyer_name: Option<String>,
    buyer_email: Option<String>,
    buyer_color: String,
    buyer_avatar: Option<String>,
    buyer_seen: Option<DbTime>,
    buyer_locale: Option<String>,
}

/// What a shop's trust line needs.
#[derive(Clone, FromRow)]
struct Shop {
    shop_id: String,
    trust_score: i32,
    trust_tier: String,
    member_since: DbTime,
    review_count: i32,
}

const CONVO: &str = r#"
SELECT c.id, c."buyerProfileId" AS buyer_id, c."sellerProfileId" AS seller_profile_id, c."buyerUnread" AS buyer_unread,
       c."sellerUnread" AS seller_unread, c."visaApplicationId" AS visa_application_id, c."listingId" AS listing_id,
       cs.id IS NOT NULL AND cs."revokedAt" IS NULL AS contact_shared,
       cs.id IS NOT NULL AND cs."revokedAt" IS NULL AND cs."phoneShared" AS phone_shared,
       vs."requestedAt" AS requested_at, vs."sharedAt" AS shared_at, vs."revokedAt" AS revoked_at,
       s.id AS shop_id, s."trustScore" AS trust_score, s."trustTier" AS trust_tier, s."memberSince" AS member_since,
       s."reviewCount" AS review_count, s."ownerId" AS owner_id, s.name AS shop_name, s."avatarColor" AS shop_color,
       s."avatarUrl" AS shop_avatar, s."officialPartner" AS official_partner,
       o."lastSeenAt" AS owner_seen, o.locale AS owner_locale, o."avatarUrl" AS owner_avatar, o."accountType" AS owner_type,
       o.email AS owner_email,
       b."displayName" AS buyer_name, b.email AS buyer_email, b."avatarColor" AS buyer_color, b."avatarUrl" AS buyer_avatar,
       b."lastSeenAt" AS buyer_seen, b.locale AS buyer_locale
  FROM "Conversation" c
  JOIN "Seller" s ON s.id = c."sellerId"
  JOIN "Profile" b ON b.id = c."buyerProfileId"
  LEFT JOIN "Profile" o ON o.id = s."ownerId"
  LEFT JOIN "TeacherContactShare" cs ON cs."conversationId" = c.id
  LEFT JOIN "TeacherVideoShare" vs ON vs."conversationId" = c.id
 WHERE c.id = $1"#;

#[derive(FromRow)]
struct Anchor {
    id: String,
    title: String,
    images: String,
    price: f64,
    currency: String,
    price_unit: String,
    negotiable: bool,
    listing_type: String,
    availability_confirmed_at: Option<DbTime>,
    verified: bool,
    affiliate_url: Option<String>,
    verification_notes: Option<String>,
    subcategory_slug: Option<String>,
    identity_mark_notice: Option<String>,
    category_slug: String,
    #[sqlx(flatten)]
    facts: SaleFactsRow,
    teacher_id: Option<Uuid>,
    teacher_name: Option<String>,
    teacher_status: Option<String>,
    video_on_request: Option<bool>,
    mark_on: Option<bool>,
    mark_withdrawn_at: Option<DbTime>,
    video_path: Option<String>,
    has_phone: bool,
}

async fn anchor_of(db: &Db, listing_id: &str) -> Result<Option<Anchor>, DbError> {
    let sql = format!(
        r#"SELECT l.id, l.title, l.images, l.price, l.currency, l."priceUnit" AS price_unit, l.negotiable, l."listingType" AS listing_type,
       l."availabilityConfirmedAt" AS availability_confirmed_at, l.verified, l."affiliateUrl" AS affiliate_url,
       l."verificationNotes" AS verification_notes, l."subcategorySlug" AS subcategory_slug,
       l."identityMarkNotice" AS identity_mark_notice, k.slug AS category_slug, {SALE_FACTS_COLUMNS},
       t."profileId" AS teacher_id, t."fullName" AS teacher_name, t.status AS teacher_status, t."videoOnRequest" AS video_on_request,
       t."identityMarkOn" AS mark_on, t."identityMarkWithdrawnAt" AS mark_withdrawn_at, p."videoPath" AS video_path,
       coalesce(p.phone, '') <> '' AS has_phone
  FROM "Listing" l
  JOIN "Category" k ON k.id = l."categoryId"
  LEFT JOIN "TeacherProfile" t ON t."listingId" = l.id
  LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id
 WHERE l.id = $1"#
    );
    // Only a constant of ours is put in.
    let query = sqlx::query_as(AssertSqlSafe(sql)).bind(listing_id);
    Ok(query.fetch_optional(db).await?)
}

/// The buyer's own shop.
async fn shop_of(db: &Db, owner: Uuid) -> Result<Option<Shop>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id AS shop_id, "trustScore" AS trust_score, "trustTier" AS trust_tier, "memberSince" AS member_since,
                  "reviewCount" AS review_count FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await?)
}

/// A read that fails counts as no review.
async fn has_review(db: &Db, id: &str) -> bool {
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Review" WHERE "conversationId" = $1)"#)
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap_or(false)
}

/// Whether the teacher's switch for job messages is on. ⚠️ A paused one is: the two quick replies under the pause note are the choice it asks
/// for. A read that fails costs the teacher only those two; "STOP" can still be typed.
async fn job_messages_on(db: &Db, teacher: Uuid) -> bool {
    let row: Result<Option<(bool, Option<String>)>, _> = sqlx::query_as(
        r#"SELECT "optIn", "noticeVersion" FROM "TeacherJobDmConsent" WHERE "profileId" = $1"#,
    )
    .bind(teacher)
    .fetch_optional(db)
    .await;
    match row {
        Ok(row) => {
            row.is_some_and(|(opt_in, notice)| job_dm_consented(opt_in, notice.as_deref(), false))
        }
        Err(error) => {
            let error = DbError::from(error);
            tracing::error!(%error, "[conversations] job-messages switch read failed");
            false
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

// ---- The thread.

/// What the thread route keeps while the server runs; one for the server.
#[derive(Default)]
pub struct Threads {
    visa: Option<Arc<dyn VisaThreads>>,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Result<EditionScope, String>>,
    top: TopReactions,
    #[cfg(test)]
    badges: std::sync::atomic::AtomicUsize,
}

impl fmt::Debug for Threads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Threads").finish_non_exhaustive()
    }
}

/// Who the reader is in this thread. Both the first two at once in a thread with oneself: then the buyer's side wins, but for `deal`.
#[derive(Clone, Copy)]
struct Side {
    buyer: bool,
    seller: bool,
}

/// What the steps of one read share.
struct Reading<'a> {
    cx: &'a Cx,
    scope: &'a EditionScope,
    me: Uuid,
    /// `me` as the rules compare it.
    viewer: String,
    side: Side,
    convo: &'a Convo,
    listing: Option<&'a Anchor>,
    kind: Option<ThreadKind>,
    desk: Option<Desk>,
    /// The shop belongs to an account of the visa and trip desk, which takes no deals.
    desk_storefront: bool,
    has_reviewed: bool,
    sale: Option<&'a SaleFacts>,
}

impl Threads {
    #[must_use]
    pub fn new(visa: Arc<dyn VisaThreads>) -> Self {
        Self {
            visa: Some(visa),
            ..Self::default()
        }
    }

    /// None without a sign-in service: then nobody is signed in, as `getCurrentProfileId()` never throws.
    fn session(&self, cx: &Cx, request: &Parts) -> Option<Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            let path = request.uri.path();
            tracing::error!(path, "no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions.get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, &request.headers, visitor))
    }

    fn scope(&self, cx: &Cx) -> Result<&EditionScope, Error> {
        let scope = self.scope.get_or_init(|| {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            Ok(EditionScope::new(cx.db.clone(), &edition))
        });
        scope.as_ref().map_err(|error| Error::Other(error.clone()))
    }

    /// GET. An agent's read is always a peek: it clears nothing, and does not tell the other side that the person has seen a message.
    ///
    /// # Errors
    /// See [`Refusal`]. When it failed the bell is as it was; the unread count may be cleared.
    pub async fn read(
        &self,
        cx: &Cx,
        reader: &Reader,
        id: &str,
        flags: ReadFlags,
        user_agent: Option<&str>,
    ) -> Result<Thread, Refusal> {
        let flags = match reader {
            Reader::Person { .. } => flags,
            Reader::Agent(_) => ReadFlags::new(true, false),
        };
        let mut cleared = false;
        let read = self.read_with(cx, reader, id, flags, user_agent, &mut cleared);
        let read = read.await;
        // Reading is one of the two ways the number on the app's icon goes down, and no push comes then. Last, because it counts the bell too.
        if cleared {
            #[cfg(test)]
            self.badges
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (own, me) = (cx.clone(), reader.me().to_string());
            cx.db
                .spawn_tracked("thread.badge", BADGE_LIMIT, async move {
                    sync_badge_to_profile(&own, &me).await;
                });
        }
        read
    }

    async fn read_with(
        &self,
        cx: &Cx,
        reader: &Reader,
        id: &str,
        flags: ReadFlags,
        user_agent: Option<&str>,
        cleared: &mut bool,
    ) -> Result<Thread, Refusal> {
        if no_id(id) {
            return Err(Refusal::NotFound);
        }
        let db = &cx.db;
        let me = reader.me();
        let seen_as_of = DbTime::now();
        let convo: Option<Convo> = sqlx::query_as(CONVO).bind(id).fetch_optional(db).await?;
        let convo = convo.ok_or(Refusal::NotFound)?;
        let shop_id = convo.shop.shop_id.as_str();
        let scope = self.scope(cx)?;
        // ⛔ By the seller, not by the listing: a support thread has none.
        let hidden = scope.is_seller_hidden_here(None, Some(shop_id)).await;
        if hidden.map_err(|error| Error::Other(error.to_string()))? {
            return Err(Refusal::NotFound);
        }
        let side = Side {
            buyer: convo.buyer_id == me,
            seller: convo.seller_profile_id == Some(me),
        };
        // Nobody owns the support desk, so its threads open to the admins. That gives no right to any other thread.
        let support =
            !side.buyer && !side.seller && shop_id == SUPPORT_SELLER_ID && reader.is_admin().await;
        if !side.buyer && !side.seller && !support {
            return Err(Refusal::Forbidden);
        }
        let anchor = async {
            match &convo.listing_id {
                Some(listing) => anchor_of(db, listing).await,
                None => Ok(None),
            }
        };
        let (listing, messages) =
            tokio::try_join!(anchor, newest_messages(db, &convo.id, MESSAGES))?;
        let listing = listing.as_ref();

        let (mine, theirs) = if side.buyer {
            (convo.buyer_unread, convo.seller_unread)
        } else {
            (convo.seller_unread, convo.buyer_unread)
        };
        let clears = mine > 0 && !flags.peek;
        if clears {
            mark_read(db, &convo.id, side.buyer).await?;
            *cleared = true;
        }

        let desk = desk_of(shop_id);
        let buyers_shop = if side.buyer || desk.is_some() {
            None
        } else {
            shop_of(db, convo.buyer_id).await?
        };
        // The team's desk has no page, and its operator does not trade with the person: no shop and no trust on either side.
        let trust_source = match desk {
            Some(_) => None,
            None if side.buyer => Some(&convo.shop),
            None => buyers_shop.as_ref(),
        };
        // Nobody links a shop that is gone. Its id stays, because the review of a past deal needs it.
        let public = listing.is_some_and(|l| is_public_listing(l.verified, &l.facts.0.status));
        let storefront = trust_source.is_some()
            && !(side.buyer
                && shop_id != SUPPORT_SELLER_ID
                && is_storefront_gone(db, shop_id, convo.owner_id, u64::from(public)).await?);
        let counterpart = convo.counterpart(side.buyer, trust_source, storefront);

        let has_reviewed = side.buyer && has_review(db, id).await;
        let sale = listing.filter(|_| side.buyer).map(|l| &l.facts.0);
        let viewer = me.to_string();
        let may_review = |by_offer| {
            sale.is_some_and(|facts| may_review_deal(facts, Some(viewer.as_str()), by_offer))
        };
        let (may_review_sale, may_review_offer) = (may_review(false), may_review(true));
        let visa = match convo.visa_application_id {
            Some(application) => self.visa(application).await,
            None => None,
        };
        let kind = match listing {
            Some(l) => Some(thread_kind(db, &cx.config, Some(&l.id)).await),
            None => None,
        };
        let owner_email = convo.owner_email.as_deref().unwrap_or_default();
        let owner_email = js_compat::text::to_lower_case(owner_email);
        let reading = Reading {
            cx,
            scope,
            me,
            viewer,
            side,
            convo: &convo,
            listing,
            kind,
            desk,
            desk_storefront: scope.hidden_desk_owner_emails().contains(&owner_email),
            has_reviewed,
            sale,
        };
        let (deal, saw_deal_row) = reading.deal().await;
        let block = if support {
            BlockState::None
        } else {
            let other = if side.buyer {
                convo.seller_profile_id
            } else {
                Some(convo.buyer_id)
            };
            block_state_between(cx, Some(me), other).await?
        };
        let open = block == BlockState::None;
        // ⛔ Where a deal stands, the chat alone may no longer be rated: a poll that sees one takes back what the open said.
        let may_review_chat = if flags.opened && open {
            reading.may_review_chat().await
        } else {
            None
        }
        .or(saw_deal_row.then_some(false));
        let job_messages_on = if desk == Some(Desk::Jobs) && side.buyer {
            Some(job_messages_on(db, convo.buyer_id).await)
        } else {
            None
        };
        let teacher = reading.teacher(open).await;
        let e_visa_product = only_true(reading.e_visa_product(user_agent));
        let my_phone = reading.my_phone(open, &messages).await;
        let buy_url = reading.buy_url(open).await;
        let messages = messages.iter().rev().map(|row| convo.message(row, me));
        let mut thread = Thread {
            messages: messages.collect(),
            id: convo.id.clone(),
            me,
            my_phone,
            buy_url,
            kind: kind.map(ThreadKind::as_str),
            desk,
            job_messages_on,
            e_visa_product,
            i_am_seller: side.seller,
            seller_is_partner: convo.official_partner,
            teacher,
            listing: listing.map(Anchor::shown),
            counterpart_seen: theirs == 0,
            seen_as_of,
            has_reviewed,
            may_review_sale,
            may_review_offer,
            may_review_chat,
            deal,
            counterpart,
            visa_application_id: convo.visa_application_id,
            visa,
            top_reactions: self.top.get(db).await,
            closed: match block {
                BlockState::None => None,
                BlockState::Mine => Some("you_blocked"),
                BlockState::Theirs => Some("blocked"),
            },
            notifications_cleared: 0,
            open_cleared: false,
        };

        // Last, so that whoever gets an error keeps the bell.
        if flags.opened || clears {
            match clear_bell(db, me, id, seen_as_of).await {
                Ok(rows) => {
                    thread.notifications_cleared = rows;
                    thread.open_cleared = flags.opened;
                    *cleared |= rows > 0;
                }
                Err(error) => {
                    tracing::error!(%error, "[conversations] notification clear failed");
                }
            }
        }
        Ok(thread)
    }

    /// ⛔ Never the end of a chat: without it the cards are history.
    async fn visa(&self, application: Uuid) -> Option<Value> {
        let context = match &self.visa {
            Some(visa) => visa.context(application).await,
            None => Err(Error::Other("nobody to ask for the visa part".to_owned())),
        };
        context
            .inspect_err(|error| {
                tracing::error!(%error, "[conversations] visa context failed");
            })
            .ok()
    }
}

/// The row is there, or the read had ended before: gone since then is an error, as in Prisma.
fn one_row(rows: u64) -> Result<(), Error> {
    if rows == 0 {
        return Err(Error::Other("the thread is gone".to_owned()));
    }
    Ok(())
}

async fn mark_read(db: &Db, id: &str, buyer: bool) -> Result<(), Error> {
    let sql = if buyer {
        r#"UPDATE "Conversation" SET "buyerUnread" = 0 WHERE id = $1"#
    } else {
        r#"UPDATE "Conversation" SET "sellerUnread" = 0 WHERE id = $1"#
    };
    let done = sqlx::query(sql).bind(id).execute(db.one_write()).await;
    one_row(done.map_err(DbError::from)?.rows_affected())
}

/// Every notice that leads to this thread, whatever its type, but none that came while the thread was being read.
async fn clear_bell(db: &Db, me: Uuid, id: &str, until: DbTime) -> Result<u64, DbError> {
    let done = sqlx::query(
        r#"UPDATE "Notification" SET read = true
            WHERE "recipientId" = $1 AND "conversationId" = $2 AND read = false AND "createdAt" <= $3"#,
    )
    .bind(me)
    .bind(id)
    .bind(until)
    .execute(db.one_write())
    .await?;
    Ok(done.rows_affected())
}

impl Convo {
    fn counterpart(
        &self,
        i_am_buyer: bool,
        trust_source: Option<&Shop>,
        storefront: bool,
    ) -> Counterpart {
        let seen = if i_am_buyer {
            self.owner_seen
        } else {
            self.buyer_seen
        };
        let trust = trust_source.map(|shop| Trust {
            trust_score: shop.trust_score,
            trust_tier: shop.trust_tier.clone(),
            member_since_year: shop.member_since.as_utc().year(),
            is_new: DbTime::now().millis() - shop.member_since.millis() < NEW_ACCOUNT_MS
                && shop.review_count == 0,
            last_seen_day: seen.and_then(|seen| day_coarse(Some(seen.millis() as f64))),
        });
        let seller_id = trust_source.map(|shop| shop.shop_id.clone());
        if i_am_buyer {
            let owner = (self.owner_avatar.as_deref(), self.owner_type.as_deref());
            let owner = self.owner_id.map(|_| owner);
            let avatar = storefront_avatar_url(self.shop_avatar.as_deref(), owner);
            return Counterpart {
                name: self.shop_name.clone(),
                avatar_color: self.shop_color.clone(),
                avatar_url: avatar.map(str::to_owned),
                seller_id,
                storefront,
                trust,
                locale: self.owner_locale.clone(),
            };
        }
        let name = self.buyer_name.clone().filter(|name| !name.is_empty());
        Counterpart {
            name: name
                .or_else(|| mask_email_handle(self.buyer_email.as_deref()))
                .unwrap_or_else(|| "Buyer".to_owned()),
            avatar_color: self.buyer_color.clone(),
            avatar_url: self.buyer_avatar.clone(),
            seller_id,
            storefront,
            trust,
            locale: self.buyer_locale.clone(),
        }
    }

    fn message(&self, row: &MessageRow, me: Uuid) -> Message {
        let desk = desk_of(&self.shop.shop_id);
        let by_desk = desk.is_some() && self.seller_profile_id == Some(row.sender_profile_id);
        let by_support =
            self.shop.shop_id == SUPPORT_SELLER_ID && row.sender_profile_id != self.buyer_id;
        Message {
            message: serialize_message(row, me),
            from_desk: only_true(desk == Some(Desk::Jobs) && by_desk),
            from_eno: only_true(by_desk || by_support),
        }
    }
}

impl Anchor {
    fn is_teacher(&self) -> bool {
        self.listing_type == TEACHER_LISTING_TYPE
    }

    fn shown(&self) -> Listing {
        Listing {
            id: self.id.clone(),
            title: self.title.clone(),
            image: first_image(&self.images),
            price: float15(self.price),
            currency: self.currency.clone(),
            price_unit: self.price_unit.clone(),
            negotiable: takes_offers(self.negotiable, Some(&self.listing_type)),
            listing_type: self.listing_type.clone(),
            availability_confirmed_at: self.availability_confirmed_at,
            status: self.facts.0.status.clone(),
            category_slug: self.category_slug.clone(),
            subcategory_slug: self.subcategory_slug.clone(),
        }
    }
}

impl Reading<'_> {
    /// The listing of an ordinary thread between two people.
    fn ordinary(&self) -> Option<&Anchor> {
        let ordinary = self.kind == Some(ThreadKind::Listing) && self.desk.is_none();
        self.listing.filter(|_| ordinary)
    }

    /// The keys, and whether the buyer's read saw a deal.
    async fn deal(&self) -> (DealKeys, bool) {
        let none = (DealKeys::default(), false);
        let Some(listing) = self
            .ordinary()
            .filter(|_| self.side.buyer || self.side.seller)
        else {
            return none;
        };
        let scope = deal_in_scope(&DealScope {
            listing: Some(DealListing {
                listing_type: Some(&listing.listing_type),
                category_slug: Some(&listing.category_slug),
                compliance_status: listing.facts.0.compliance_status.as_deref(),
                verified: Some(listing.verified),
                verification_notes: listing.verification_notes.as_deref(),
                affiliate_url: listing.affiliate_url.as_deref(),
            }),
            thread_kind: self.kind.map(ThreadKind::as_str),
            eno_desk: false,
        });
        // A purchase is only ever the buyer's to begin.
        let kind_here = scope.filter(|kind| *kind != DealKind::Purchase);
        if self.side.seller {
            return (self.seller_deal(scope, kind_here).await, false);
        }
        if kind_here.is_none() && self.has_reviewed {
            return none;
        }
        let row = read_deal_confirmation_soft(&self.cx.db, &self.convo.id).await;
        let keys = self.buyer_deal(listing, row.as_ref(), scope, kind_here);
        (keys.await, row.is_some())
    }

    /// ⛔ Once there is a deal its row decides, not what the listing is today: a seller cannot hide the buyer's card by changing the type.
    async fn buyer_deal(
        &self,
        listing: &Anchor,
        row: Option<&DealRow>,
        scope: Option<DealKind>,
        kind_here: Option<DealKind>,
    ) -> DealKeys {
        let row_kind = row.and_then(|row| DealKind::parse(&row.kind));
        let purchase = scope.filter(|_| !self.has_reviewed);
        let Some(shown) = row_kind.or(kind_here).or(purchase) else {
            return DealKeys::default();
        };
        let may_review = match row.filter(|_| row_kind.is_some() && !self.has_reviewed) {
            Some(row) => self.may_review_service(listing, row).await,
            None => false,
        };
        let shop_owner = self.convo.owner_id;
        let claimed = self.convo.seller_profile_id.is_some()
            && shop_owner == self.convo.seller_profile_id
            && !self.desk_storefront;
        let request = if self.has_reviewed {
            None
        } else if deal_requested(row) {
            Some("pending")
        } else {
            let may_ask = claimed
                && scope.is_some()
                && deal_state(row, false) == DealState::None
                && confirms_left(row) > 0;
            may_ask.then_some("available")
        };
        if row_kind.is_none() && shown == DealKind::Purchase && request.is_none() {
            return DealKeys::default();
        }
        DealKeys {
            may_review_service: Some(may_review),
            deal_kind: Some(shown),
            deal_request: request,
            deal: None,
        }
    }

    /// Only a take-down of the deal's own listing closes the card.
    async fn may_review_service(&self, listing: &Anchor, row: &DealRow) -> bool {
        let here = ThreadListingBits {
            id: listing.id.clone(),
            compliance_status: listing.facts.0.compliance_status.clone(),
            verified: Some(listing.verified),
            verification_notes: listing.verification_notes.clone(),
        };
        match deal_listing_compliance(&self.cx.db, &row.listing_id, Some(&here)).await {
            Ok(compliance) => may_review_service_deal(
                Some(row),
                Some(&self.viewer),
                &self.convo.shop.shop_id,
                compliance.as_deref(),
                DbTime::now(),
            )
            .is_ok(),
            Err(error) => {
                tracing::error!(%error, "[conversations] deal listing read failed");
                false
            }
        }
    }

    /// The seller's control: shown where a confirmation would be taken, or where the deal already has a state.
    async fn seller_deal(&self, scope: Option<DealKind>, kind_here: Option<DealKind>) -> DealKeys {
        let row = read_deal_confirmation_soft(&self.cx.db, &self.convo.id).await;
        let row = row.as_ref();
        let row_kind = row.and_then(|row| DealKind::parse(&row.kind));
        let Some(kind) = row_kind.or(kind_here) else {
            return DealKeys::default();
        };
        let reviewed = has_review(&self.cx.db, &self.convo.id).await;
        let state = deal_state(row, reviewed);
        let requested = deal_requested(row);
        // A purchase only at the buyer's word, and a request only as what the buyer asked for.
        let purchase_asked =
            scope == Some(DealKind::Purchase) && row_kind == Some(DealKind::Purchase);
        let as_asked = !requested || row_kind.is_some() && row_kind == scope;
        let confirmable = as_asked
            && (kind_here.is_some() || purchase_asked)
            && (row.is_some() || !self.desk_storefront);
        let shown = confirmable || state != DealState::None;
        DealKeys {
            deal: shown.then(|| SellerDeal {
                kind,
                state,
                confirms_left: confirms_left(row),
                withdraw_until: withdraw_until(row, reviewed, DbTime::now()),
                requested: only_true(state == DealState::None && requested),
            }),
            ..DealKeys::default()
        }
    }

    /// May the buyer rate the seller for this chat, without a sale? The question of the route that writes the review, over the same facts.
    /// None where it does not arise. ⛔ Only on the one-time open: it costs several reads.
    async fn may_review_chat(&self) -> Option<bool> {
        let listing = self.ordinary()?;
        let arises =
            self.side.buyer && !self.side.seller && !self.desk_storefront && !self.has_reviewed;
        if !arises {
            return None;
        }
        let answer = self.chat_reviewable(listing).await;
        Some(answer.unwrap_or_else(|error| {
            tracing::error!(%error, "[conversations] chat-review read failed");
            false
        }))
    }

    async fn chat_reviewable(&self, listing: &Anchor) -> Result<bool, DbError> {
        let convo = self.convo;
        let thread = ThreadRef {
            conversation_id: &convo.id,
            buyer_profile_id: self.me,
            seller_profile_id: convo.seller_profile_id,
            seller_id: &convo.shop.shop_id,
            listing_id: Some(&listing.id),
        };
        let facts = read_chat_review_facts(self.cx, self.scope, &thread).await?;
        let Some(created_at) = facts.buyer_created_at else {
            return Ok(false);
        };
        let suspended = messaging_gate(&self.cx.db, self.me).await?.is_some();
        let context = ChatReviewContext {
            actor_profile_id: self.viewer.clone(),
            buyer_profile_id: Some(convo.buyer_id.to_string()),
            seller_profile_id: convo.seller_profile_id.map(|id| id.to_string()),
            thread_kind: ThreadKind::Listing.as_str().to_owned(),
            eno_desk: facts.eno_desk,
            listing: Some(ReviewedListing {
                compliance_status: listing.facts.0.compliance_status.clone(),
                verified: Some(listing.verified),
                verification_notes: listing.verification_notes.clone(),
            }),
            seller_first_reply_at: facts.seller_first_reply_at,
            buyer_messages: facts.buyer_messages,
            buyer: ReviewingBuyer {
                created_at,
                phone_verified: facts.phone_verified,
                suspended,
            },
            blocked: facts.blocked,
            thread_has_review: self.has_reviewed,
            has_deal_row: facts.has_deal_row,
            sale: self.sale.cloned(),
            accepted_offer: facts.accepted_offer,
            seller_chat_reviewed: facts.seller_chat_reviewed,
            now: DbTime::now(),
        };
        Ok(may_review_chat(&context).is_ok())
    }

    /// ⛔ In a thread closed by a block the school learns nothing the teacher shares. The teacher keeps both switches, so that a share made
    /// before can still be taken back.
    async fn teacher(&self, open: bool) -> Option<Teacher> {
        let listing = self.listing.filter(|l| l.is_teacher())?;
        let convo = self.convo;
        let for_teacher = if self.side.seller {
            let writer = writer_verified(&self.cx.db, &convo.buyer_id.to_string()).await;
            Some(ForTeacher {
                writer_verified: writer.ok(),
                has_phone: listing.has_phone,
                phone_shared: convo.phone_shared,
            })
        } else {
            None
        };
        let identity = if self.side.buyer {
            Some(open && self.identity_mark(listing).await)
        } else {
            None
        };
        let live = listing.facts.0.status == "active"
            && listing.verified
            && listing.teacher_status.as_deref() == Some("live");
        let closed_to_school = self.side.buyer && !open;
        let share = VideoShare {
            requested_at: convo.requested_at,
            shared_at: convo.shared_at,
            revoked_at: convo.revoked_at,
        };
        let video = (!closed_to_school).then(|| {
            let state = teacher_video_state(
                Some(&share),
                listing.video_on_request,
                listing
                    .video_path
                    .as_deref()
                    .is_some_and(|path| !path.is_empty()),
                live,
                DbTime::now().millis(),
            );
            Video {
                available: state.available,
                share_on: state.share_on,
                shared: state.shared,
                requested: state.requested,
                ask_again: state.ask_again,
            }
        });
        Some(Teacher {
            shared: !closed_to_school && convo.contact_shared,
            live,
            for_teacher,
            teacher_identity_verified: identity,
            video,
        })
    }

    /// "Identity verified" about the teacher. The value cached on the listing only saves the read. False when the read fails.
    async fn identity_mark(&self, listing: &Anchor) -> bool {
        let Some(profile_id) = listing.teacher_id else {
            return false;
        };
        let mark = MarkInput {
            profile_id,
            full_name: listing.teacher_name.clone(),
            identity_mark_on: listing.mark_on.unwrap_or_default(),
            identity_mark_withdrawn_at: listing.mark_withdrawn_at,
        };
        let card = listing.identity_mark_notice.as_deref();
        mark_shown_on_card(&self.cx.db, &mark, card, DbTime::now())
            .await
            .unwrap_or(false)
    }

    /// The App Store switch `ios-hide-visa`: in the iPhone app a chat about a partner's e-Visa is read-only for the applicant.
    fn e_visa_product(&self, user_agent: Option<&str>) -> bool {
        let gates = self.cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
        let gates = Gates::parse(gates.unwrap_or_default());
        self.side.buyer
            && self.kind == Some(ThreadKind::Listing)
            && ios_hide_visa_for(&gates, user_agent)
            && self.listing.is_some_and(|l| {
                is_evisa_product_listing(&l.category_slug, l.subcategory_slug.as_deref())
            })
    }

    /// ⛔ The caller's own number and nobody else's, for the customer of a partner.
    async fn my_phone(&self, open: bool, messages: &[MessageRow]) -> Option<Option<String>> {
        let customer = self.side.buyer && !self.side.seller && open;
        let partner =
            self.convo.official_partner || messages.iter().any(|m| m.kind == PARTNER_WELCOME);
        if !customer || !partner {
            return None;
        }
        let phone: Result<Option<Option<String>>, _> =
            sqlx::query_scalar(r#"SELECT phone FROM "Profile" WHERE id = $1"#)
                .bind(self.me)
                .fetch_optional(&self.cx.db)
                .await;
        Some(phone.map(Option::flatten).unwrap_or_else(|error| {
            let error = DbError::from(error);
            tracing::error!(%error, op = "thread.myPhone");
            None
        }))
    }

    /// The link behind "Buy now" in a thread with a shop eno runs itself.
    async fn buy_url(&self, open: bool) -> Option<String> {
        let convo = self.convo;
        let owner = convo.owner_id.map(|id| id.to_string());
        let listing = self.listing.filter(|_| {
            (self.side.buyer || self.side.seller)
                && open
                && self.kind == Some(ThreadKind::Listing)
                && is_eno_run_partner(
                    Some(&convo.shop.shop_id),
                    owner.as_deref(),
                    Some(convo.official_partner),
                )
        })?;
        let url = partner_buy_url(&self.cx.db, self.scope, Some(&listing.id)).await;
        url.unwrap_or_else(|error| {
            tracing::error!(%error, op = "thread.buyUrl");
            None
        })
        .filter(|url| !url.is_empty())
    }
}

/// Postgres refuses a text with U+0000, so no thread has such an id (decision 27).
fn no_id(id: &str) -> bool {
    id.contains('\0')
}

/// DELETE: hides the thread from the caller's inbox until the next message. The other side keeps it, and nobody's messages go.
///
/// Also a thread that [`Threads::read`] does not show here can be hidden: that reveals nothing.
async fn hide(cx: &Cx, session: &Caller, me: Uuid, id: &str) -> Result<(), Refusal> {
    if no_id(id) {
        return Err(Refusal::NotFound);
    }
    let convo: Option<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        r#"SELECT "buyerProfileId", "sellerProfileId", "sellerId" FROM "Conversation" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let (buyer, seller, shop) = convo.ok_or(Refusal::NotFound)?;
    // The admins share the desk's side of a support thread.
    let allowed = buyer == me
        || seller == Some(me)
        || shop == SUPPORT_SELLER_ID && session.admin().await.is_some();
    if !allowed {
        return Err(Refusal::Forbidden);
    }
    let sql = if buyer == me {
        r#"UPDATE "Conversation" SET "buyerDeletedAt" = $2, "buyerUnread" = 0 WHERE id = $1"#
    } else {
        r#"UPDATE "Conversation" SET "sellerDeletedAt" = $2, "sellerUnread" = 0 WHERE id = $1"#
    };
    let query = sqlx::query(sql).bind(id).bind(DbTime::now());
    let done = query.execute(cx.db.one_write()).await;
    Ok(one_row(done.map_err(DbError::from)?.rows_affected())?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_tests.rs"]
mod tests;
