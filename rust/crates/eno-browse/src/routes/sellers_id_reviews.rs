//! `src/app/api/sellers/[id]/reviews/route.ts`; unit `area:sellers#1`, note `area-sellers-1.md`.
//!
//! `POST /api/sellers/{id}/reviews`: a buyer reviews a shop. The deal that lets them in is, in this order: the sale or an accepted offer
//! (a plain review), a deal the seller confirmed (`basis` = its kind), else a talk with the seller (`basis` = `chat`). One review for each
//! conversation, held by the unique index.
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
use eno_base::{
    app_review_gates::Gates,
    edition::EditionConfig,
    service_deal::{
        DealKind, DealRow, REVIEW_WINDOW_DAYS, ReviewBasis, ServiceDealDenyReason,
        is_missing_relation, may_review_service_deal, review_basis_for_deal, undo_cutoff,
    },
    trade_loop::{SaleFacts, may_review_deal},
    utils::mask_email_handle,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo},
    supabase_server_fetch::SupabaseHttp,
    thread_kind::thread_kind,
};
use eno_db::{BoxFuture, Db, DbError, DbErrorKind, DbTime, Tx, cuid};
use eno_guard::{
    ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_listings::{
    sale_loop::{SALE_FACTS_COLUMNS, SaleFactsRow},
    service_deal_server::{
        ThreadListingBits, db_now, deal_listing_compliance, lock_deal_row, read_deal_confirmation,
    },
};
use eno_messages::{
    chat_review::{
        ChatReviewContext, ReviewedListing, ReviewingBuyer, STAR_REVIEWS_SQL, may_review_chat,
        sale_closes_chat,
    },
    chat_review_server::{ThreadRef, read_chat_review_facts},
    reported_content::removed_review_conversation_needle,
};
use eno_session::admin::{Caller, PhoneCredit, Profile, put_set_cookies};
use eno_trust::{
    enforcement::messaging_gate,
    trust::{record_phone_verified, record_review},
    ugc_filter::{UgcSurface, refuse_objectionable},
};
use js_compat::{number, text, value::truthy};
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, Row};
use uuid::Uuid;

const PATH: &str = "/api/sellers/{id}/reviews";
const REVIEWS: Limit = Limit {
    bucket: "review-create",
    max: 10,
    window_sec: 3600,
    strict: false,
};
/// The longest review, in UTF-16 units.
const MAX_TEXT: usize = 600;
const AFTER_ANSWER: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Own {
    sign_in: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<EditionScope>,
}

pub fn routes() -> Router<Cx> {
    let own = Arc::new(Own::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        post_review(cx, own.clone(), id, request).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

/// What ends a request early.
#[derive(Debug)]
enum Failure {
    Refused(ApiError),
    /// The account is stopped: `messagingGate`'s own body.
    Gate(Response),
    /// What TypeScript throws: `route()` logs it and says `internal_error`.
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

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

fn other(error: impl std::fmt::Display) -> Failure {
    Failure::Broke(Error::Other(error.to_string()))
}

fn not_found() -> ApiError {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND)
}

fn forbidden() -> ApiError {
    ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN)
}

fn not_transacted() -> ApiError {
    ApiError::new(code!("not_transacted"), StatusCode::FORBIDDEN)
}

fn already_reviewed() -> ApiError {
    ApiError::new(code!("already_reviewed"), StatusCode::CONFLICT)
}

fn migration_pending() -> ApiError {
    ApiError::new(code!("migration_pending"), StatusCode::SERVICE_UNAVAILABLE)
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// None without a sign-in service, where TypeScript throws.
fn caller(cx: &Cx, own: &Own, request: &Request) -> Option<Caller> {
    let sign_in = own.sign_in.get_or_init(|| SupabaseHttp::new(&cx.config));
    let Ok(Some(http)) = sign_in else {
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let credit = Arc::new(Credit(cx.db.clone()));
    Some(Caller::new(cx, http, request.headers(), visitor).with_credit(credit))
}

async fn post_review(cx: Cx, own: Arc<Own>, id: String, request: Request) -> Response {
    let asked = request.uri().path().to_owned();
    let caller = caller(&cx, &own, &request);
    let done = async {
        let caller = caller
            .as_ref()
            .ok_or_else(|| other("no sign-in with these settings"))?;
        let me = caller.profile().await?.ok_or(ApiError::auth_required())?;
        if cx.config.get("NODE_ENV") != Some("development") {
            enforce(&cx.db, &REVIEWS, &me.id.to_string()).await?;
        }
        if let Some(gate) = messaging_gate(&cx.db, me.id).await? {
            return Err(Failure::Gate(
                (StatusCode::FORBIDDEN, Json(gate)).into_response(),
            ));
        }
        let body = read_json_within(request, JSON_BODY_CAP)
            .await
            .map_err(|fault| fault.or(code!("bad_request")))?;
        let db = cx.db.clone();
        // The write and what follows it go on if the visitor leaves.
        let (cx, own) = (cx.clone(), own.clone());
        db.run_to_end(async move { Ok::<_, DbError>(review(&cx, &own, &id, &me, &body).await) })
            .await?
    };
    let mut answer = match done.await {
        Ok(review) => (
            StatusCode::CREATED,
            Json(Created {
                ok: true,
                id: review,
            }),
        )
            .into_response(),
        Err(Failure::Refused(refusal)) => refusal.into_response(),
        Err(Failure::Gate(answer)) => answer,
        Err(Failure::Broke(error)) => {
            tracing::error!(%error, op = "route.unhandled", path = asked, method = "POST");
            ApiError::internal().into_response()
        }
    };
    if let Some(caller) = &caller {
        put_set_cookies(caller, answer.headers_mut());
    }
    answer
}

#[derive(Serialize)]
struct Created {
    ok: bool,
    id: String,
}

/// The three fields of the body, as TypeScript coerces them.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    conversation_id: String,
    rating: i32,
    text: String,
}

#[derive(Debug, PartialEq, Eq)]
enum BodyRefusal {
    Bad,
    /// A `TypeError` in TypeScript.
    Thrown,
}

/// Whether `String(value)` throws: an object with its own `toString`, which JSON cannot make callable, also inside an array.
fn unprintable(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.contains_key("toString"),
        Value::Array(items) => items.iter().any(unprintable),
        _ => false,
    }
}

fn read_body(body: &Value) -> Result<Asked, BodyRefusal> {
    if body.is_null() {
        return Err(BodyRefusal::Thrown);
    }
    let conversation_id = match body.get("conversationId") {
        Some(value) if truthy(Some(value)) => {
            if unprintable(value) {
                return Err(BodyRefusal::Thrown);
            }
            js_compat::value::to_text(Some(value))
        }
        _ => String::new(),
    };
    let rating = body.get("rating");
    if rating.is_some_and(unprintable) {
        return Err(BodyRefusal::Thrown);
    }
    let rating = js_compat::value::to_number(rating);
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .map_or("", text::trim);
    let whole = rating.fract() == 0.0 && (1.0..=5.0).contains(&rating);
    if conversation_id.is_empty() || !whole || text::utf16_len(text) > MAX_TEXT {
        return Err(BodyRefusal::Bad);
    }
    // One of 1 to 5.
    let rating = number::to_string(rating)
        .parse()
        .map_err(|_| BodyRefusal::Bad)?;
    Ok(Asked {
        conversation_id,
        rating,
        text: text.to_owned(),
    })
}

/// The thread and its listing.
struct Thread {
    buyer: String,
    seller_profile: Option<Uuid>,
    listing: Option<ThreadListing>,
}

struct ThreadListing {
    id: String,
    seller_id: String,
    verified: bool,
    verification_notes: Option<String>,
    facts: SaleFacts,
}

async fn read_thread(db: &Db, conversation_id: &str) -> Result<Option<Thread>, Failure> {
    let sql = format!(
        r#"SELECT c."buyerProfileId"::text AS "buyer", c."sellerProfileId" AS "sellerProfile", l.id AS "listingId",
 l."sellerId" AS "listingSeller", l.verified, l."verificationNotes", {SALE_FACTS_COLUMNS}
 FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#
    );
    let row = sqlx::query(AssertSqlSafe(sql))
        .bind(conversation_id)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let listing = match row.try_get::<Option<String>, _>("listingId")? {
        Some(id) => Some(ThreadListing {
            id,
            seller_id: row.try_get("listingSeller")?,
            verified: row.try_get("verified")?,
            verification_notes: row.try_get("verificationNotes")?,
            facts: SaleFactsRow::from_row(&row)?.0,
        }),
        None => None,
    };
    Ok(Some(Thread {
        buyer: row.try_get("buyer")?,
        seller_profile: row.try_get("sellerProfile")?,
        listing,
    }))
}

const ACCEPTED_OFFERS: &str = r#"SELECT count(*) FROM "Message" WHERE "conversationId" = $1 AND kind = 'offer' AND "offerStatus" = 'accepted'"#;

/// The review that is written, and what it is written on.
struct Writing {
    seller_id: String,
    author: String,
    rating: i32,
    text: String,
    author_profile_id: Uuid,
    conversation_id: String,
}

/// How the caller got in.
enum Way {
    /// The sale or an accepted offer; a deal row of the thread is linked to it.
    Plain {
        linked: bool,
    },
    Deal {
        kind: DealKind,
        deal: Box<DealRow>,
    },
    Chat,
}

fn edition_of<'a>(cx: &Cx, own: &'a Own) -> Result<(&'a EditionScope, EditionConfig), Failure> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(|error| Failure::Broke(Error::Other(error)))?;
    let scope = own
        .scope
        .get_or_init(|| EditionScope::new(cx.db.clone(), &edition));
    Ok((scope, edition))
}

/// Everything after the body was read. Returns the new review's id.
async fn review(
    cx: &Cx,
    own: &Own,
    id: &str,
    me: &Profile,
    body: &Value,
) -> Result<String, Failure> {
    let asked = read_body(body).map_err(|refusal| match refusal {
        BodyRefusal::Bad => Failure::from(ApiError::bad_request()),
        BodyRefusal::Thrown => other("the body cannot be read as JavaScript reads it"),
    })?;
    let conversation_id = asked.conversation_id.as_str();
    let (scope, edition) = edition_of(cx, own)?;
    let memo = RequestMemo::new();
    if scope
        .is_seller_hidden_here(Some(&memo), Some(id))
        .await
        .map_err(other)?
    {
        return Err(not_found().into());
    }

    let thread = read_thread(&cx.db, conversation_id)
        .await?
        .ok_or_else(not_found)?;
    let mine = me.id.to_string();
    if thread.buyer != mine {
        return Err(forbidden().into());
    }
    // A support thread has no listing and is not reviewable.
    let listing = thread.listing.as_ref().ok_or_else(forbidden)?;
    if listing.seller_id != id {
        return Err(forbidden().into());
    }

    let transacted = may_review_deal(&listing.facts, Some(&mine), false)
        || (may_review_deal(&listing.facts, Some(&mine), true)
            && sqlx::query_scalar::<_, i64>(ACCEPTED_OFFERS)
                .bind(conversation_id)
                .fetch_one(&cx.db)
                .await?
                > 0);
    let now = DbTime::now();
    let deal = read_deal_confirmation(&cx.db, conversation_id).await;
    let path = if transacted {
        // A deal that could not be read never costs a plain review.
        Way::Plain {
            linked: matches!(deal, Ok(Some(_))),
        }
    } else if let Some(deal) = deal? {
        let kind = DealKind::parse(&deal.kind).ok_or_else(not_transacted)?;
        let bits = ThreadListingBits {
            id: listing.id.clone(),
            compliance_status: listing.facts.compliance_status.clone(),
            verified: Some(listing.verified),
            verification_notes: listing.verification_notes.clone(),
        };
        let compliance = deal_listing_compliance(&cx.db, &deal.listing_id, Some(&bits)).await?;
        may_review_service_deal(Some(&deal), Some(&mine), id, compliance.as_deref(), now)
            .map_err(refuse_deal)?;
        Way::Deal {
            kind,
            deal: Box::new(deal),
        }
    } else {
        let thread_ref = ThreadRef {
            conversation_id,
            buyer_profile_id: me.id,
            seller_profile_id: thread.seller_profile,
            seller_id: id,
            listing_id: Some(&listing.id),
        };
        let facts = read_chat_review_facts(cx, scope, &thread_ref).await?;
        let kind = thread_kind(&cx.db, &cx.config, Some(&listing.id)).await;
        may_review_chat(&ChatReviewContext {
            actor_profile_id: mine.clone(),
            buyer_profile_id: Some(thread.buyer.clone()),
            seller_profile_id: thread.seller_profile.map(|id| id.to_string()),
            thread_kind: kind.as_str().to_owned(),
            eno_desk: facts.eno_desk,
            listing: Some(ReviewedListing {
                compliance_status: listing.facts.compliance_status.clone(),
                verified: Some(listing.verified),
                verification_notes: listing.verification_notes.clone(),
            }),
            seller_first_reply_at: facts.seller_first_reply_at,
            buyer_messages: facts.buyer_messages,
            // `messaging_gate` has refused a suspended account.
            buyer: ReviewingBuyer {
                created_at: me.created_at,
                phone_verified: facts.phone_verified,
                suspended: false,
            },
            blocked: facts.blocked,
            thread_has_review: false,
            has_deal_row: facts.has_deal_row,
            sale: Some(listing.facts.clone()),
            accepted_offer: facts.accepted_offer,
            seller_chat_reviewed: facts.seller_chat_reviewed,
            now,
        })
        .map_err(|_| not_transacted())?;
        Way::Chat
    };

    // A review a moderator removed does not come straight back. The pattern is the one of Prisma's `contains`.
    let needle = removed_review_conversation_needle(conversation_id);
    let removed = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "ForumModerationAction" WHERE "targetProfileId" = $1 AND action = 'remove' AND reason = 'review'
 AND note LIKE $2 LIMIT 1"#,
    )
    .bind(me.id)
    .bind(format!("%{needle}%"))
    .fetch_optional(&cx.db)
    .await?;
    if removed.is_some() {
        return Err(already_reviewed().into());
    }
    if !asked.text.is_empty() {
        let gates = Gates::parse(
            cx.config
                .get("NEXT_PUBLIC_APP_REVIEW_GATES")
                .unwrap_or_default(),
        );
        let texts = [Some(asked.text.as_str())];
        if refuse_objectionable(&cx.db, &gates, edition.edition, UgcSurface::Review, &texts).await {
            return Err(
                ApiError::new(code!("objectionable_content"), StatusCode::BAD_REQUEST).into(),
            );
        }
    }

    // Never the local part of the address on a public page: it is often a full name.
    let author = me
        .display_name
        .clone()
        .filter(|name| !name.is_empty())
        .or_else(|| mask_email_handle(me.email.as_deref()))
        .unwrap_or_else(|| "Buyer".to_owned());
    let writing = Writing {
        seller_id: id.to_owned(),
        author,
        rating: asked.rating,
        text: asked.text.clone(),
        author_profile_id: me.id,
        conversation_id: conversation_id.to_owned(),
    };
    let after = match path {
        Way::Plain { linked } => {
            let review_id = write_plain(&cx.db, writing, listing.id.clone(), linked).await?;
            After::new(review_id, None, None)
        }
        Way::Deal { kind, deal } => {
            let basis = review_basis_for_deal(kind).map(basis_word);
            let event_listing = deal.listing_id.clone();
            let review_id = write_deal(&cx.db, writing, deal.listing_id, basis, now).await?;
            After::new(review_id, basis, Some(event_listing))
        }
        Way::Chat => {
            let review_id = write_chat(&cx.db, writing, listing.id.clone()).await?;
            After::new(review_id, Some("chat"), None)
        }
    };
    // ⛔ A chat review moves neither the stars nor the count nor trust.
    if after.basis != Some("chat") {
        let task = AfterReview {
            db: cx.db.clone(),
            seller_id: id.to_owned(),
            rating: asked.rating,
            basis: after.basis,
            deal_listing: after.deal_listing,
            conversation_id: conversation_id.to_owned(),
            me: me.id,
        };
        cx.db
            .spawn_tracked("reviews.postCreate", AFTER_ANSWER, task.run());
    }
    Ok(after.review_id)
}

struct After {
    review_id: String,
    basis: Option<&'static str>,
    /// Set where the review came through the deal row: the listing of its `reviewed` event.
    deal_listing: Option<String>,
}

impl After {
    fn new(review_id: String, basis: Option<&'static str>, deal_listing: Option<String>) -> Self {
        Self {
            review_id,
            basis,
            deal_listing,
        }
    }
}

fn basis_word(basis: ReviewBasis) -> &'static str {
    match basis {
        ReviewBasis::Rental => "rental",
        ReviewBasis::Lesson => "lesson",
        ReviewBasis::Service => "service",
        ReviewBasis::Chat => "chat",
    }
}

/// The service branch's refusals on the wire; any other reason is the goods answer.
fn refuse_deal(reason: ServiceDealDenyReason) -> ApiError {
    let code = match reason {
        ServiceDealDenyReason::DealWithdrawn => code!("deal_withdrawn"),
        ServiceDealDenyReason::DealDeclined => code!("deal_declined"),
        ServiceDealDenyReason::ReviewNotOpen => code!("review_not_open"),
        ServiceDealDenyReason::ReviewWindowClosed => code!("review_window_closed"),
        _ => return not_transacted(),
    };
    ApiError::new(code, StatusCode::FORBIDDEN)
}

/// Why the lock matched no row, read off the row as it stands after the rollback.
fn lost_lock_reason(row: Option<&DealRow>, now: DbTime) -> ServiceDealDenyReason {
    use ServiceDealDenyReason::{DealDeclined, DealWithdrawn, ReviewNotOpen, ReviewWindowClosed};
    let Some((row, confirmed)) = row
        .filter(|row| row.revoked_at.is_none())
        .and_then(|row| Some((row, row.confirmed_at?)))
    else {
        return DealWithdrawn;
    };
    if row.declined_at.is_some() {
        DealDeclined
    } else if confirmed > undo_cutoff(now) {
        ReviewNotOpen
    } else if now.millis() - confirmed.millis() > REVIEW_WINDOW_DAYS * 86_400_000 {
        ReviewWindowClosed
    } else {
        DealWithdrawn
    }
}

/// Why a transaction was rolled back.
#[derive(Debug)]
enum TxFail {
    /// The deal's listing was taken down, held or unpublished, or the chat path closed.
    Closed,
    LockLost,
    Reviewed,
    Db(DbError),
}

impl From<DbError> for TxFail {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for TxFail {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

fn taken(error: &DbError) -> bool {
    matches!(error.kind(), DbErrorKind::UniqueViolation)
}

/// `basis`: `None` leaves the column out, so that the plain path works before its migration.
async fn insert<'e>(
    db: impl sqlx::PgExecutor<'e>,
    w: &Writing,
    listing_id: &str,
    basis: Option<Option<&str>>,
) -> Result<String, sqlx::Error> {
    let sql = if basis.is_some() {
        r#"INSERT INTO "Review" (id, "sellerId", author, rating, text, "authorProfileId", "listingId", "conversationId", "createdAt", basis)
 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id"#
    } else {
        r#"INSERT INTO "Review" (id, "sellerId", author, rating, text, "authorProfileId", "listingId", "conversationId", "createdAt")
 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id"#
    };
    let mut query = sqlx::query_scalar::<_, String>(sql)
        .bind(cuid())
        .bind(&w.seller_id)
        .bind(&w.author)
        .bind(w.rating)
        .bind(&w.text)
        .bind(w.author_profile_id)
        .bind(listing_id)
        .bind(&w.conversation_id)
        .bind(DbTime::now());
    if let Some(basis) = basis {
        query = query.bind(basis);
    }
    query.fetch_one(db).await
}

/// The plain review, and under the deal row's lock its link to a deal the thread also holds.
async fn write_plain(
    db: &Db,
    writing: Writing,
    listing_id: String,
    linked: bool,
) -> Result<String, Failure> {
    let written: Result<String, DbError> = if linked {
        db.transaction(move |tx: &mut Tx<'_>| {
            Box::pin(async move {
                lock_deal_row(tx, &writing.conversation_id).await?;
                let id = insert(&mut **tx, &writing, &listing_id, None).await?;
                sqlx::query(
                    r#"UPDATE "DealConfirmation" SET "reviewId" = $1, "updatedAt" = $2 WHERE "conversationId" = $3 AND "reviewId" IS NULL"#,
                )
                .bind(&id)
                .bind(DbTime::now())
                .bind(&writing.conversation_id)
                .execute(&mut **tx)
                .await?;
                Ok::<_, DbError>(id)
            })
        })
        .await
    } else {
        insert(db.one_write(), &writing, &listing_id, None)
            .await
            .map_err(DbError::from)
    };
    written.map_err(|error| {
        if taken(&error) {
            already_reviewed().into()
        } else if error.sqlstate().as_deref() == Some("42703") {
            migration_pending().into()
        } else {
            error.into()
        }
    })
}

/// The deal review and the conditional lock of the deal row, in one transaction.
async fn write_deal(
    db: &Db,
    writing: Writing,
    listing_id: String,
    basis: Option<&'static str>,
    now: DbTime,
) -> Result<String, Failure> {
    let conversation_id = writing.conversation_id.clone();
    let written = db
        .transaction(move |tx: &mut Tx<'_>| {
            Box::pin(async move {
                lock_deal_row(tx, &writing.conversation_id).await?;
                // Judged on the database's clock at the write, which the confirm and the undo use too. To the millisecond, as a `Date` is.
                let tx_now = DbTime::from_millis(db_now(tx).await?.millis())
                    .ok_or(TxFail::LockLost)?;
                // Read again under the lock: a takedown, a licence hold or an unpublish since the rule read it closes the card.
                let held = sqlx::query_as::<_, (Option<String>, bool, Option<String>)>(
                    r#"SELECT "complianceStatus", verified, "verificationNotes" FROM "Listing" WHERE id = $1"#,
                )
                .bind(&listing_id)
                .fetch_optional(&mut **tx)
                .await?;
                let open = held.is_some_and(|(status, verified, notes)| {
                    status.as_deref() != Some("taken_down")
                        && verified
                        && notes.as_deref() != Some("licence:held")
                });
                if !open {
                    return Err(TxFail::Closed);
                }
                let id = insert(&mut **tx, &writing, &listing_id, Some(basis)).await?;
                let since = DbTime::from_millis(tx_now.millis() - REVIEW_WINDOW_DAYS * 86_400_000)
                    .ok_or(TxFail::LockLost)?;
                let locked = sqlx::query(
                    r#"UPDATE "DealConfirmation" SET "reviewId" = $1, "updatedAt" = $2 WHERE "conversationId" = $3
 AND "buyerProfileId" = $4 AND "reviewId" IS NULL AND "revokedAt" IS NULL AND "declinedAt" IS NULL AND "confirmedAt" IS NOT NULL
 AND "confirmedAt" <= $5 AND "confirmedAt" >= $6"#,
                )
                .bind(&id)
                .bind(DbTime::now())
                .bind(&writing.conversation_id)
                .bind(writing.author_profile_id)
                .bind(undo_cutoff(tx_now))
                .bind(since)
                .execute(&mut **tx)
                .await?;
                if locked.rows_affected() != 1 {
                    return Err(TxFail::LockLost);
                }
                Ok(id)
            })
        })
        .await;
    match written {
        Ok(id) => Ok(id),
        Err(TxFail::LockLost) => {
            let row = read_deal_confirmation(db, &conversation_id)
                .await
                .ok()
                .flatten();
            Err(refuse_deal(lost_lock_reason(row.as_ref(), now)).into())
        }
        Err(TxFail::Closed) => Err(not_transacted().into()),
        Err(TxFail::Reviewed) => Err(already_reviewed().into()),
        Err(TxFail::Db(error)) if is_missing_relation(&error) => Err(migration_pending().into()),
        Err(TxFail::Db(error)) if taken(&error) => Err(already_reviewed().into()),
        Err(TxFail::Db(error)) => Err(error.into()),
    }
}

/// The chat review, under the lock the deal route takes and the lock of this buyer and seller.
async fn write_chat(db: &Db, writing: Writing, listing_id: String) -> Result<String, Failure> {
    let written = db
        .transaction(move |tx: &mut Tx<'_>| {
            Box::pin(async move {
                sqlx::query(r#"SELECT 1 FROM "Conversation" WHERE "id" = $1 FOR UPDATE"#)
                    .bind(&writing.conversation_id)
                    .execute(&mut **tx)
                    .await?;
                // ⛔ The same words as TypeScript's: it serialises against that server too.
                let pair = format!(
                    "eno-chat-review:{}:{}",
                    writing.author_profile_id, writing.seller_id
                );
                sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                    .bind(pair)
                    .execute(&mut **tx)
                    .await?;
                let row = sqlx::query(
                    r#"SELECT "conversationId" FROM "DealConfirmation" WHERE "conversationId" = $1"#,
                )
                .bind(&writing.conversation_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(DbError::from);
                match row {
                    Ok(Some(_)) => return Err(TxFail::Closed),
                    Ok(None) => {}
                    // As in TypeScript.
                    Err(error) if is_missing_relation(&error) => {}
                    Err(error) => return Err(error.into()),
                }
                let sql = format!(
                    r#"SELECT l.verified, l."verificationNotes", {SALE_FACTS_COLUMNS} FROM "Listing" l WHERE l.id = $1"#
                );
                let held = sqlx::query(AssertSqlSafe(sql))
                    .bind(&listing_id)
                    .fetch_optional(&mut **tx)
                    .await?;
                let Some(held) = held else {
                    return Err(TxFail::Closed);
                };
                let facts = SaleFactsRow::from_row(&held)?.0;
                let verified: bool = held.try_get("verified")?;
                let notes: Option<String> = held.try_get("verificationNotes")?;
                let buyer = writing.author_profile_id.to_string();
                if facts.compliance_status.as_deref() == Some("taken_down")
                    || !verified
                    || notes.as_deref() == Some("licence:held")
                    || sale_closes_chat(Some(&facts), &buyer)
                {
                    return Err(TxFail::Closed);
                }
                let offers: i64 = sqlx::query_scalar(ACCEPTED_OFFERS)
                    .bind(&writing.conversation_id)
                    .fetch_one(&mut **tx)
                    .await?;
                if offers > 0 {
                    return Err(TxFail::Closed);
                }
                let before = sqlx::query(
                    r#"SELECT id FROM "Review" WHERE "sellerId" = $1 AND "authorProfileId" = $2 AND basis = 'chat' LIMIT 1"#,
                )
                .bind(&writing.seller_id)
                .bind(writing.author_profile_id)
                .fetch_optional(&mut **tx)
                .await?;
                if before.is_some() {
                    return Err(TxFail::Reviewed);
                }
                Ok(insert(&mut **tx, &writing, &listing_id, Some(Some("chat"))).await?)
            })
        })
        .await;
    written.map_err(|failed| match failed {
        TxFail::Closed | TxFail::LockLost => not_transacted().into(),
        TxFail::Reviewed => already_reviewed().into(),
        TxFail::Db(error) if taken(&error) => already_reviewed().into(),
        TxFail::Db(error) if is_missing_relation(&error) => migration_pending().into(),
        TxFail::Db(error) => error.into(),
    })
}

/// What runs after the answer: the shop's shown rating and count, the owner's trust, the deal's audit line. A failure is logged alone.
struct AfterReview {
    db: Db,
    seller_id: String,
    rating: i32,
    basis: Option<&'static str>,
    deal_listing: Option<String>,
    conversation_id: String,
    me: Uuid,
}

impl AfterReview {
    async fn run(self) {
        if let Err(error) = self.recount().await {
            tracing::error!(%error, "[reviews] post-create denorm/trust failed");
        }
        if let Some(listing_id) = &self.deal_listing {
            let event = sqlx::query(
                r#"INSERT INTO "DealConfirmationEvent" (id, "conversationId", "listingId", "sellerId", "actorProfileId", "buyerProfileId", action, "createdAt")
 VALUES ($1, $2, $3, $4, $5, $5, 'reviewed', $6)"#,
            )
            .bind(cuid())
            .bind(&self.conversation_id)
            .bind(listing_id)
            .bind(&self.seller_id)
            .bind(self.me)
            .bind(DbTime::now())
            .execute(self.db.one_write())
            .await
            .map_err(DbError::from);
            if let Err(error) = event {
                tracing::error!(%error, "[reviews] deal event failed");
            }
        }
    }

    async fn recount(&self) -> Result<(), Error> {
        let owner = sqlx::query_scalar::<_, Option<Uuid>>(
            r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#,
        )
        .bind(&self.seller_id)
        .fetch_optional(&self.db);
        let sql = format!(
            r#"SELECT avg(rating)::float8, count(*) FROM "Review" WHERE "sellerId" = $1 AND {STAR_REVIEWS_SQL}"#
        );
        let counted = sqlx::query_as::<_, (Option<f64>, i64)>(AssertSqlSafe(sql))
            .bind(&self.seller_id)
            .fetch_one(&self.db);
        let (owner, counted) = tokio::join!(owner, counted);
        let owner = owner.map_err(DbError::from)?;
        let (average, count) = counted.map_err(DbError::from)?;
        let count =
            i32::try_from(count).map_err(|_| Error::Other("too many reviews".to_owned()))?;
        let updated =
            sqlx::query(r#"UPDATE "Seller" SET rating = $1, "reviewCount" = $2 WHERE id = $3"#)
                .bind(average.unwrap_or_else(|| f64::from(self.rating)))
                .bind(count)
                .bind(&self.seller_id)
                .execute(self.db.one_write())
                .await
                .map_err(DbError::from)?;
        if updated.rows_affected() == 0 {
            return Err(Error::Other("no such seller".to_owned()));
        }
        // ⛔ A review with a basis is no trust input.
        if let (Some(Some(owner)), None) = (owner, self.basis) {
            record_review(&self.db, owner).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sellers_id_reviews_tests.rs"]
mod tests;
