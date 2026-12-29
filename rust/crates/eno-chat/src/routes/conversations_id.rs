//! `src/app/api/conversations/[id]/route.ts`; unit `shared:app/api/conversations/[id]#1`, note `shared-app_api_conversations_id_-1.md`.
//!
//! One thread: GET reads it, DELETE hides it from the caller's own inbox. The open page asks every 15 seconds, so each read below stands
//! behind the condition under which its answer is needed, and a poll with nothing unread writes nothing.
//!
//! Handed on to Next, before anything is written: a thread with a teacher, one with a visa case, one with the jobs desk, and a support thread
//! that staff open. What these show the login of this service may not read. Everything else of a thread comes from functions that want a live
//! session of the reader (`scripts/rust-login-threads.sql`).
//!
//! ⛔ A message its sender took back, an account id and a phone number that is not the caller's own never leave.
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
        DealKind, DealListing, DealScope, DealState, LICENCE_HELD_NOTE, confirms_left,
        deal_in_scope, deal_requested, deal_state, may_review_service_deal, withdraw_until,
    },
    storefront_avatar::storefront_avatar_url,
    support_thread::SUPPORT_SELLER_ID,
    taxonomy::takes_offers,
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
use eno_db::{Db, DbError, DbTime, float15};
use eno_guard::{ApiError, ClientIp, Json, code, exports};
use eno_listings::{
    partner_buy::partner_buy_url_from,
    service_deal_server::{OwnDeal, read_own_deal},
};
use eno_messages::{
    chat_review::{ChatReviewContext, ReviewedListing, ReviewingBuyer, may_review_chat},
    chat_review_server::{ThreadRef, read_own_chat_review_facts},
    messages::{MessageRow, SerializedMessage, own_messages, serialize_message},
    reaction_tally::TopReactions,
};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::{
    enforcement::messaging_gate,
    native_push::sync_badge_to_profile,
    user_blocks::{BlockState, block_state_between},
};
use js_compat::{json, text::utf16_slice, url::Query};
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

const PATH: &str = "/api/conversations/{id}";
/// The newest messages of a thread; older ones are not sent.
const MESSAGES: i32 = 200;
const NEW_ACCOUNT_MS: i64 = 30 * 86_400_000;
const PARTNER_WELCOME: &str = "partner_welcome";
const BADGE_LIMIT: Duration = Duration::from_secs(15);

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    mount(Arc::default(), to_next)
}

fn mount(threads: Arc<Threads>, to_next: fn() -> Response) -> Router<Cx> {
    let for_delete = threads.clone();
    let delete = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        delete(&for_delete, cx, id, request, to_next).await
    };
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        let caller = threads.session(&cx, &request);
        if caller.is_some_and(|caller| caller.needs_a_refresh()) {
            return to_next();
        }
        let query = Query::parse(request.uri.query().unwrap_or_default());
        let is_on = |name: &str| query.get(name) == Some("1");
        // A HEAD shows nobody anything.
        let peek = request.method == Method::HEAD || is_on("peek");
        let flags = ReadFlags::new(peek, is_on("opened"));
        let (reader, agent) = (threads.clone(), user_agent(&request.headers));
        let work = async move |cx: Cx, session: Arc<Caller>, me: Uuid| {
            let person = Reader {
                me,
                session: session.session_id().await,
                staff: session.admin_by_claims().await,
            };
            let db = cx.db.clone();
            // It goes on if the visitor leaves: the unread count and the bell are cleared together.
            let read = db.run_to_end(async move {
                let read = reader.read(&cx, &person, &id, flags, agent.as_deref());
                read.await
            });
            read.await.map(|thread| Json(thread).into_response())
        };
        answer(&threads, &cx, &request, to_next, work).await
    };
    let route = exports().get(get).delete(delete).done();
    Router::new().route(PATH, route)
}

async fn delete(
    threads: &Threads,
    cx: Cx,
    id: String,
    request: Parts,
    to_next: fn() -> Response,
) -> Response {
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
    answer(threads, &cx, &request, to_next, work).await
}

/// `auth: 'userId'`, then the work, then what a refusal says.
async fn answer(
    threads: &Threads,
    cx: &Cx,
    request: &Parts,
    to_next: fn() -> Response,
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
    // Nothing else is in that answer, for nginx would keep it beside that of Next.
    if matches!(done, Err(Refusal::ByNext)) {
        return to_next();
    }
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
    /// Next answers it.
    ByNext,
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
            Refusal::ByNext | Refusal::Failed(_) => Self::internal(),
        }
    }
}

/// Who reads.
#[derive(Clone, Copy, Debug)]
pub struct Reader {
    pub me: Uuid,
    /// The database compares it with those the auth server still has.
    pub session: Option<Uuid>,
    /// By the address in the token: enough to hand something on, never to show it.
    pub staff: bool,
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
enum Desk {
    Rental,
    Jobs,
}

fn desk_of(seller_id: &str) -> Option<Desk> {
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
    id: String,
    me: Uuid,
    /// The caller's own number, for "Send my number" to a partner.
    #[serde(skip_serializing_if = "Option::is_none")]
    my_phone: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    buy_url: Option<String>,
    kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    desk: Option<Desk>,
    /// Only ever `true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    e_visa_product: Option<bool>,
    i_am_seller: bool,
    seller_is_partner: bool,
    /// These three only a thread has that Next answers.
    teacher: (),
    listing: Option<Listing>,
    counterpart_seen: bool,
    /// Before the first read: `counterpart_seen` speaks of the messages up to here.
    seen_as_of: DbTime,
    has_reviewed: bool,
    may_review_sale: bool,
    may_review_offer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    may_review_chat: Option<bool>,
    #[serde(flatten)]
    deal: DealKeys,
    counterpart: Counterpart,
    visa_application_id: (),
    visa: (),
    messages: Vec<Message>,
    top_reactions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    closed: Option<&'static str>,
    notifications_cleared: i64,
    open_cleared: bool,
}

/// The buyer's keys or the seller's, or none.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct DealKeys {
    #[serde(skip_serializing_if = "Option::is_none")]
    may_review_service: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deal_kind: Option<DealKind>,
    /// `pending`: the buyer has asked. `available`: the buyer may ask.
    #[serde(skip_serializing_if = "Option::is_none")]
    deal_request: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deal: Option<SellerDeal>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SellerDeal {
    kind: DealKind,
    state: DealState,
    confirms_left: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    withdraw_until: Option<DbTime>,
    /// Only ever `true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    requested: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    id: String,
    title: String,
    /// The first of the stored pictures, whatever stands there.
    image: Value,
    price: f64,
    currency: String,
    price_unit: String,
    negotiable: bool,
    listing_type: String,
    availability_confirmed_at: Option<DbTime>,
    status: String,
    category_slug: String,
    subcategory_slug: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counterpart {
    name: String,
    avatar_color: String,
    avatar_url: Option<String>,
    seller_id: Option<String>,
    /// Whether the shop has a page to link.
    storefront: bool,
    trust: Option<Trust>,
    locale: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Trust {
    trust_score: i32,
    trust_tier: String,
    member_since_year: i32,
    is_new: bool,
    /// ⛔ A day, never the moment.
    last_seen_day: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    #[serde(flatten)]
    message: SerializedMessage,
    /// Written by eno itself: its links are drawn as links. Only ever `true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    from_eno: Option<bool>,
}

fn only_true(yes: bool) -> Option<bool> {
    yes.then_some(true)
}

// ---- The rows.

/// What the login reads itself: who is in the thread, and the shop's public part.
#[derive(FromRow)]
struct Convo {
    id: String,
    buyer_id: Uuid,
    seller_profile_id: Option<Uuid>,
    listing_id: Option<String>,
    about_teacher: bool,
    has_visa_case: bool,
    #[sqlx(flatten)]
    shop: Shop,
    owner_id: Option<Uuid>,
    shop_name: String,
    shop_color: String,
    shop_avatar: Option<String>,
    official_partner: bool,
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
SELECT c.id, c."buyerProfileId" AS buyer_id, c."sellerProfileId" AS seller_profile_id, c."listingId" AS listing_id,
       coalesce(l."listingType" = 'teacher', false) AS about_teacher, public.has_visa_case(c.id) AS has_visa_case,
       s.id AS shop_id, s."trustScore" AS trust_score, s."trustTier" AS trust_tier, s."memberSince" AS member_since,
       s."reviewCount" AS review_count, s."ownerId" AS owner_id, s.name AS shop_name, s."avatarColor" AS shop_color,
       s."avatarUrl" AS shop_avatar, s."officialPartner" AS official_partner
  FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#;

/// What only the two of a thread get, and of the listing what is not public.
#[derive(FromRow)]
struct Own {
    buyer_unread: i32,
    seller_unread: i32,
    owner_seen: Option<DbTime>,
    owner_locale: Option<String>,
    owner_avatar: Option<String>,
    owner_type: Option<String>,
    /// The shop belongs to an account of the visa and trip desk, which takes no deals.
    owner_is_desk: bool,
    buyer_name: Option<String>,
    buyer_email: Option<String>,
    buyer_color: String,
    buyer_avatar: Option<String>,
    buyer_seen: Option<DbTime>,
    buyer_locale: Option<String>,
    compliance: Option<String>,
    licence_held: bool,
    sold_channel: Option<String>,
    sold_to: Option<String>,
    sale_confirmed_at: Option<DbTime>,
    sale_declined_at: Option<DbTime>,
    sale_history: Option<String>,
    purchase_url: Option<String>,
}

const OWN: &str = r#"
SELECT buyer_unread, seller_unread, owner_seen, owner_locale, owner_avatar, owner_type, owner_is_desk, buyer_name, buyer_email, buyer_color, buyer_avatar,
       buyer_seen, buyer_locale, compliance, licence_held, sold_channel, sold_to, sale_confirmed_at, sale_declined_at, sale_history, purchase_url
  FROM public.own_thread($1, $2, $3, $4)"#;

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
    status: String,
    affiliate_url: Option<String>,
    subcategory_slug: Option<String>,
    category_slug: String,
}

async fn anchor_of(db: &Db, listing_id: &str) -> Result<Option<Anchor>, DbError> {
    let query = sqlx::query_as(
        r#"SELECT l.id, l.title, l.images, l.price, l.currency, l."priceUnit" AS price_unit, l.negotiable, l."listingType" AS listing_type,
       l."availabilityConfirmedAt" AS availability_confirmed_at, l.verified, l.status, l."affiliateUrl" AS affiliate_url,
       l."subcategorySlug" AS subcategory_slug, k.slug AS category_slug
  FROM "Listing" l JOIN "Category" k ON k.id = l."categoryId" WHERE l.id = $1"#,
    );
    Ok(query.bind(listing_id).fetch_optional(db).await?)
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
async fn has_review(db: &Db, id: &str, reader: &Reader) -> bool {
    sqlx::query_scalar("SELECT public.own_thread_reviewed($1, $2, $3)")
        .bind(id)
        .bind(reader.me)
        .bind(reader.session)
        .fetch_one(db)
        .await
        .unwrap_or(false)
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
    reader: &'a Reader,
    /// The reader as the rules compare people.
    viewer: String,
    side: Side,
    convo: &'a Convo,
    own: &'a Own,
    listing: Option<&'a Anchor>,
    kind: Option<ThreadKind>,
    desk: Option<Desk>,
    has_reviewed: bool,
    sale: Option<&'a SaleFacts>,
}

impl Threads {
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

    /// GET.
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
        let mut cleared = false;
        let read = self.read_with(cx, reader, id, flags, user_agent, &mut cleared);
        let read = read.await;
        // Reading is one of the two ways the number on the app's icon goes down, and no push comes then. Last, because it counts the bell too.
        if cleared {
            #[cfg(test)]
            self.badges
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (own, me) = (cx.clone(), reader.me.to_string());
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
        let me = reader.me;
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
        let desk = desk_of(shop_id);
        if !side.buyer && !side.seller {
            // Nobody owns the support desk: staff open its threads, and Next asks whether they are staff.
            let desks = shop_id == SUPPORT_SELLER_ID && reader.staff;
            return Err(if desks {
                Refusal::ByNext
            } else {
                Refusal::Forbidden
            });
        }
        if convo.about_teacher || convo.has_visa_case || desk == Some(Desk::Jobs) {
            return Err(Refusal::ByNext);
        }
        let own = async {
            let own = sqlx::query_as(OWN).bind(id).bind(me).bind(reader.session);
            let own = own.bind(scope.hidden_desk_owner_emails());
            Ok::<Option<Own>, DbError>(own.fetch_optional(db).await?)
        };
        let anchor = async {
            match &convo.listing_id {
                Some(listing) => anchor_of(db, listing).await,
                None => Ok(None),
            }
        };
        let (own, listing) = tokio::try_join!(own, anchor)?;
        // The session ended since its token was made.
        let own = own.ok_or(Refusal::SignedOut)?;
        // ⛔ After the unread count: a message that comes in between is shown, not marked as read unseen.
        let messages = own_messages(db, &convo.id, me, reader.session, MESSAGES).await?;
        let listing = listing.as_ref();

        let (mine, theirs) = if side.buyer {
            (own.buyer_unread, own.seller_unread)
        } else {
            (own.seller_unread, own.buyer_unread)
        };
        let clears = mine > 0 && !flags.peek;
        if clears {
            mark_read(db, &convo.id, side.buyer).await?;
            *cleared = true;
        }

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
        let public = listing.is_some_and(|l| is_public_listing(l.verified, &l.status));
        let storefront = trust_source.is_some()
            && !(side.buyer
                && shop_id != SUPPORT_SELLER_ID
                && is_storefront_gone(db, shop_id, convo.owner_id, u64::from(public)).await?);
        let counterpart = convo.counterpart(&own, side.buyer, trust_source, storefront);

        let has_reviewed = side.buyer && has_review(db, id, reader).await;
        let sale = listing.filter(|_| side.buyer).map(|l| own.sale(l));
        let sale = sale.as_ref();
        let viewer = me.to_string();
        let may_review = |by_offer| {
            sale.is_some_and(|facts| may_review_deal(facts, Some(viewer.as_str()), by_offer))
        };
        let (may_review_sale, may_review_offer) = (may_review(false), may_review(true));
        let kind = match listing {
            Some(l) => Some(thread_kind(db, &cx.config, Some(&l.id)).await),
            None => None,
        };
        let reading = Reading {
            cx,
            scope,
            reader,
            viewer,
            side,
            convo: &convo,
            own: &own,
            listing,
            kind,
            desk,
            has_reviewed,
            sale,
        };
        let (deal, saw_deal_row) = reading.deal().await;
        let other = if side.buyer {
            convo.seller_profile_id
        } else {
            Some(convo.buyer_id)
        };
        let block = block_state_between(cx, Some(me), other).await?;
        let open = block == BlockState::None;
        // ⛔ Where a deal stands, the chat alone may no longer be rated: a poll that sees one takes back what the open said.
        let may_review_chat = if flags.opened && open {
            reading.may_review_chat().await
        } else {
            None
        }
        .or(saw_deal_row.then_some(false));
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
            e_visa_product,
            i_am_seller: side.seller,
            seller_is_partner: convo.official_partner,
            teacher: (),
            listing: listing.map(Anchor::shown),
            counterpart_seen: theirs == 0,
            seen_as_of,
            has_reviewed,
            may_review_sale,
            may_review_offer,
            may_review_chat,
            deal,
            counterpart,
            visa_application_id: (),
            visa: (),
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
            match clear_bell(db, reader, id, seen_as_of).await {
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
async fn clear_bell(db: &Db, reader: &Reader, id: &str, until: DbTime) -> Result<i64, DbError> {
    let read = sqlx::query_scalar("SELECT public.read_thread_notices($1, $2, $3, $4)")
        .bind(id)
        .bind(reader.me)
        .bind(reader.session)
        .bind(until);
    Ok(read.fetch_one(db.one_write()).await?)
}

impl Own {
    /// `saleFacts(row)`, of which a buyer's rules look at no more than this. Whoever else bought it is somebody without a name.
    fn sale(&self, listing: &Anchor) -> SaleFacts {
        SaleFacts {
            status: listing.status.clone(),
            compliance_status: self.compliance.clone(),
            sold_channel: self.sold_channel.clone(),
            sold_to_profile_id: self.sold_to.clone(),
            sold_at: None,
            sale_price: None,
            sale_confirmed_at: self.sale_confirmed_at,
            sale_declined_at: self.sale_declined_at,
            sale_buyer_history: self.sale_history.clone(),
            sale_confirm_prompted_at: None,
        }
    }

    fn notes(&self) -> Option<&'static str> {
        self.licence_held.then_some(LICENCE_HELD_NOTE)
    }
}

impl Convo {
    fn counterpart(
        &self,
        own: &Own,
        i_am_buyer: bool,
        trust_source: Option<&Shop>,
        storefront: bool,
    ) -> Counterpart {
        let seen = if i_am_buyer {
            own.owner_seen
        } else {
            own.buyer_seen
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
            let owner = (own.owner_avatar.as_deref(), own.owner_type.as_deref());
            let owner = self.owner_id.map(|_| owner);
            let avatar = storefront_avatar_url(self.shop_avatar.as_deref(), owner);
            return Counterpart {
                name: self.shop_name.clone(),
                avatar_color: self.shop_color.clone(),
                avatar_url: avatar.map(str::to_owned),
                seller_id,
                storefront,
                trust,
                locale: own.owner_locale.clone(),
            };
        }
        let name = own.buyer_name.clone().filter(|name| !name.is_empty());
        Counterpart {
            name: name
                .or_else(|| mask_email_handle(own.buyer_email.as_deref()))
                .unwrap_or_else(|| "Buyer".to_owned()),
            avatar_color: own.buyer_color.clone(),
            avatar_url: own.buyer_avatar.clone(),
            seller_id,
            storefront,
            trust,
            locale: own.buyer_locale.clone(),
        }
    }

    fn message(&self, row: &MessageRow, me: Uuid) -> Message {
        let by_desk = desk_of(&self.shop.shop_id).is_some()
            && self.seller_profile_id == Some(row.sender_profile_id);
        let by_support =
            self.shop.shop_id == SUPPORT_SELLER_ID && row.sender_profile_id != self.buyer_id;
        Message {
            message: serialize_message(row, me),
            from_eno: only_true(by_desk || by_support),
        }
    }
}

impl Anchor {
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
            status: self.status.clone(),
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
                compliance_status: self.own.compliance.as_deref(),
                verified: Some(listing.verified),
                verification_notes: self.own.notes(),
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
        let deal = self.own_deal().await;
        let keys = self.buyer_deal(deal.as_ref(), scope, kind_here);
        (keys, deal.is_some())
    }

    /// The chat is asked every few seconds: it must not fail because of a review button.
    async fn own_deal(&self) -> Option<OwnDeal> {
        let (db, reader) = (&self.cx.db, self.reader);
        let deal = read_own_deal(db, &self.convo.id, reader.me, reader.session).await;
        deal.unwrap_or_else(|error| {
            tracing::error!(%error, "[service-deal] deal read failed");
            None
        })
    }

    /// ⛔ Once there is a deal its row decides, not what the listing is today: a seller cannot hide the buyer's card by changing the type.
    fn buyer_deal(
        &self,
        deal: Option<&OwnDeal>,
        scope: Option<DealKind>,
        kind_here: Option<DealKind>,
    ) -> DealKeys {
        let row = deal.map(|deal| &deal.row);
        let row_kind = row.and_then(|row| DealKind::parse(&row.kind));
        let purchase = scope.filter(|_| !self.has_reviewed);
        let Some(shown) = row_kind.or(kind_here).or(purchase) else {
            return DealKeys::default();
        };
        let reviewable = deal.filter(|_| row_kind.is_some() && !self.has_reviewed);
        // Only a take-down of the deal's own listing closes the card.
        let may_review = reviewable.is_some_and(|deal| {
            may_review_service_deal(
                Some(&deal.row),
                Some(&self.viewer),
                &self.convo.shop.shop_id,
                deal.compliance.as_deref(),
                DbTime::now(),
            )
            .is_ok()
        });
        let shop_owner = self.convo.owner_id;
        let claimed = self.convo.seller_profile_id.is_some()
            && shop_owner == self.convo.seller_profile_id
            && !self.own.owner_is_desk;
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

    /// The seller's control: shown where a confirmation would be taken, or where the deal already has a state.
    async fn seller_deal(&self, scope: Option<DealKind>, kind_here: Option<DealKind>) -> DealKeys {
        let deal = self.own_deal().await;
        let row = deal.as_ref().map(|deal| &deal.row);
        let row_kind = row.and_then(|row| DealKind::parse(&row.kind));
        let Some(kind) = row_kind.or(kind_here) else {
            return DealKeys::default();
        };
        let reviewed = has_review(&self.cx.db, &self.convo.id, self.reader).await;
        let state = deal_state(row, reviewed);
        let requested = deal_requested(row);
        // A purchase only at the buyer's word, and a request only as what the buyer asked for.
        let purchase_asked =
            scope == Some(DealKind::Purchase) && row_kind == Some(DealKind::Purchase);
        let as_asked = !requested || row_kind.is_some() && row_kind == scope;
        let confirmable = as_asked
            && (kind_here.is_some() || purchase_asked)
            && (row.is_some() || !self.own.owner_is_desk);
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
            self.side.buyer && !self.side.seller && !self.own.owner_is_desk && !self.has_reviewed;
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
            buyer_profile_id: self.reader.me,
            seller_profile_id: convo.seller_profile_id,
            seller_id: &convo.shop.shop_id,
            listing_id: Some(&listing.id),
        };
        let facts =
            read_own_chat_review_facts(self.cx, self.scope, &thread, self.reader.session).await?;
        let Some(created_at) = facts.buyer_created_at else {
            return Ok(false);
        };
        let suspended = messaging_gate(&self.cx.db, self.reader.me).await?.is_some();
        let context = ChatReviewContext {
            actor_profile_id: self.viewer.clone(),
            buyer_profile_id: Some(convo.buyer_id.to_string()),
            seller_profile_id: convo.seller_profile_id.map(|id| id.to_string()),
            thread_kind: ThreadKind::Listing.as_str().to_owned(),
            eno_desk: facts.eno_desk,
            listing: Some(ReviewedListing {
                compliance_status: self.own.compliance.clone(),
                verified: Some(listing.verified),
                verification_notes: self.own.notes().map(str::to_owned),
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
            sqlx::query_scalar("SELECT phone FROM public.own_account($1, $2)")
                .bind(self.reader.me)
                .bind(self.reader.session)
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
        let url = partner_buy_url_from(
            &self.cx.db,
            self.scope,
            &listing.id,
            self.own.purchase_url.clone(),
        )
        .await;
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
