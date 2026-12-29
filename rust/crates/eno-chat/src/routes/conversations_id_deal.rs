//! `src/app/api/conversations/[id]/deal/route.ts`; unit `area:conversations#1`, note `area-conversations-1.md`.
//!
//! The one place that writes a deal: the seller confirms in the chat that the rental, lesson, service or purchase happened, or undoes it
//! within ten minutes; the buyer asks for the confirmation, or says "No, this didn't happen" once the undo has closed. The rules are in
//! `eno_base::service_deal`.
//!
//! ⛔ Who asks is judged before what state the deal is in: a stranger learns nothing about the thread.
//! ⛔ A confirmation changes nothing public and gives no trust.
//!
//! The locks are taken in one order, shared with the TypeScript that moves a thread to another listing and that writes reviews: the
//! seller's advisory lock, the thread's row, the deal's row. What was read before a lock is asked again behind it.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    enforcement_machine::FlagReason,
    service_deal::{
        BuyerAccount, ConfirmContext, DAILY_CONFIRMS_PER_SELLER, DEAL_WITHDRAWN_LINE,
        DECLINE_FLAG_WINDOW_DAYS, DealKind, DealListing, DealRow, DealScope, DealState,
        MAX_CONFIRMS_PER_THREAD, MessageCounts, Noop, REVIEW_WINDOW_DAYS, RequestContext,
        ServiceDealDenyReason as Deny, WithdrawContext, can_confirm_deal, can_request_deal,
        can_withdraw_deal, confirms_left, deal_confirmed_line, deal_in_scope, deal_requested,
        deal_requested_line, deal_state, declines_warrant_flag, is_missing_relation,
        may_review_service_deal, undo_cutoff, withdraw_until,
    },
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    thread_kind::{ThreadKind, thread_kind},
};
use eno_db::{
    BoxFuture, Db, DbError, DbErrorKind, DbTime, LockKey, Tx, cuid,
    sqlx::{self, Executor, Postgres},
};
use eno_guard::{ApiError, Json, Limit, code, enforce, exports, read_json_within};
use eno_listings::service_deal_server::{
    ThreadListingBits, db_now, deal_listing_compliance, is_eno_desk_thread, lock_deal_row,
    read_deal_confirmation,
};
use eno_messages::{
    deal_request_reminders::{DealRequestNotice, Push, notify_deal_request},
    messages::{ConvoForSend, PlainKind, SendOpts, insert_message},
};
use eno_session::admin::{PhoneCredit, put_set_cookies};
use eno_trust::{
    enforcement::{flag_for_review, messaging_gate},
    push::{PushDelivery, PushInput, PushPayload, PushText},
    trust::record_phone_verified,
    user_blocks::is_blocked_between,
};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[cfg(not(test))]
use eno_trust::push::send_push_to_profile;
// A test's push stays on the computer.
#[cfg(test)]
use tests::stand_in::send_push_to_profile;

use super::{
    conversations_id_buy_now::{Scope, no},
    conversations_id_messages_mid::{Auth, Refusal, caller, unhandled},
};

/// All four actions share it.
const LIMIT: Limit = Limit {
    bucket: "deal-confirm",
    max: 40,
    window_sec: 86_400,
    strict: false,
};
/// As much as Next hands over.
const BODY_CAP: usize = 10 << 20;
const DAY_MS: i64 = 86_400_000;
/// For the work after an answer.
const AFTER: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let (auth, scope) = (Auth::default(), Scope::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let (parts, body) = request.into_parts();
        let Some(caller) = caller(&cx, &auth, &parts) else {
            return ApiError::auth_required().into_response();
        };
        let caller = caller.with_credit(Arc::new(Credit(cx.db.clone())));
        let request = Request::from_parts(parts.clone(), body);
        let done = async {
            let me = caller.profile().await.map_err(Refusal::failed)?;
            let me = me.ok_or(Refusal::Said(ApiError::auth_required()))?;
            let me = Person {
                id: me.id,
                email: me.email,
            };
            answer(&cx, &scope, me, id, request).await
        };
        let mut answer = done.await.unwrap_or_else(|refusal| match refusal {
            Refusal::Said(refusal) => refusal.into_response(),
            Refusal::Failed(error) => {
                unhandled(&error, &parts);
                ApiError::internal().into_response()
            }
        });
        put_set_cookies(&caller, answer.headers_mut());
        answer
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/deal", route)
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

struct Person {
    id: Uuid,
    email: Option<String>,
}

/// The body. `listing_id` is the listing the dialog showed: a thread can be moved to another one while the dialog is open.
enum Action {
    Confirm { listing_id: String },
    Withdraw,
    Decline,
    Request { listing_id: String },
}

impl Action {
    fn read(body: &Value) -> Option<Self> {
        let listing_id = body.get("listingId").and_then(Value::as_str);
        let listing_id = listing_id.filter(|id| !id.is_empty()).map(str::to_owned);
        match body.get("action")?.as_str()? {
            "confirm" => listing_id.map(|listing_id| Self::Confirm { listing_id }),
            "request" => listing_id.map(|listing_id| Self::Request { listing_id }),
            "withdraw" => Some(Self::Withdraw),
            "decline" => Some(Self::Decline),
            _ => None,
        }
    }
}

/// ⚠️ A suspended account that sends a broken body reads 403, not 400.
async fn answer(
    cx: &Cx,
    scope: &Scope,
    me: Person,
    id: String,
    request: Request,
) -> Result<Response, Refusal> {
    let limited = enforce(&cx.db, &LIMIT, &me.id.to_string()).await;
    limited.map_err(Refusal::Said)?;
    if messaging_gate(&cx.db, me.id).await?.is_some() {
        return Err(no(code!("account_suspended"), StatusCode::FORBIDDEN));
    }
    let bad_request = || Refusal::Said(ApiError::bad_request());
    let body = read_json_within(request, BODY_CAP).await;
    let action = Action::read(&body.map_err(|_| bad_request())?).ok_or_else(bad_request)?;
    let (own, scope) = (cx.clone(), scope.of(cx)?);
    // To its end, also when the visitor leaves: a saved deal must get its line in the chat, and a request its notice.
    let work = async move { act(&own, &scope, &me, &id, action).await };
    Ok(Json(cx.db.run_to_end(work).await?).into_response())
}

#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    Declined { ok: bool, state: DealState },
    Asked { request: Asked },
    Deal { deal: Deal },
}

const DECLINED: Reply = Reply::Declined {
    ok: true,
    state: DealState::Declined,
};

#[derive(Serialize)]
struct Asked {
    kind: DealKind,
    state: &'static str,
}

const fn pending(kind: DealKind) -> Reply {
    Reply::Asked {
        request: Asked {
            kind,
            state: "pending",
        },
    }
}

/// The deal as the seller's chat shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Deal {
    kind: DealKind,
    state: DealState,
    confirms_left: i64,
    /// Only where the buyer waits for an answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    requested: Option<bool>,
    /// Only while the undo is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    withdraw_until: Option<DbTime>,
}

fn standing(kind: DealKind, row: Option<&DealRow>, reviewed: bool) -> Reply {
    Reply::Deal {
        deal: Deal {
            kind,
            state: deal_state(row, reviewed),
            confirms_left: confirms_left(row),
            requested: deal_requested(row).then_some(true),
            withdraw_until: withdraw_until(row, reviewed, DbTime::now()),
        },
    }
}

/// The rules' word as the client reads it. Who may not ask at all reads `forbidden`, whatever the state.
const fn denied(reason: Deny) -> ApiError {
    const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;
    const CONFLICT: StatusCode = StatusCode::CONFLICT;
    let (code, status) = match reason {
        Deny::NotSeller | Deny::NotTheBuyer => (code!("forbidden"), FORBIDDEN),
        Deny::BuyerIsSeller => (code!("buyer_is_seller"), FORBIDDEN),
        Deny::NotReviewable | Deny::ListingUnavailable => (code!("not_reviewable"), FORBIDDEN),
        Deny::Blocked => (code!("blocked"), FORBIDDEN),
        Deny::AlreadyReviewed => (code!("already_reviewed"), CONFLICT),
        Deny::DealDeclined => (code!("deal_declined"), CONFLICT),
        Deny::ConfirmBudgetSpent => (code!("confirm_budget_spent"), CONFLICT),
        Deny::TooFewMessages => (code!("too_few_messages"), FORBIDDEN),
        Deny::NotYetConfirmable => (code!("not_yet_confirmable"), FORBIDDEN),
        Deny::ConfirmCap => (code!("confirm_cap"), StatusCode::TOO_MANY_REQUESTS),
        Deny::NotConfirmed | Deny::DealWithdrawn => (code!("not_confirmed"), CONFLICT),
        Deny::WithdrawWindowClosed => (code!("withdraw_window_closed"), CONFLICT),
        Deny::ReviewNotOpen => (code!("review_not_open"), FORBIDDEN),
        Deny::ReviewWindowClosed => (code!("review_window_closed"), CONFLICT),
        Deny::AlreadyConfirmed => (code!("already_confirmed"), CONFLICT),
    };
    ApiError::new(code, status)
}

const fn deny(reason: Deny) -> Refusal {
    Refusal::Said(denied(reason))
}

const LISTING_CHANGED: ApiError = ApiError::new(code!("listing_changed"), StatusCode::CONFLICT);

/// Why a transaction was given up. As an error, so that it rolls back.
enum Stop {
    /// The answer.
    Said(ApiError),
    /// The row is no longer as it was read: another tap, or the other side, was first.
    Lost,
    Db(DbError),
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<Deny> for Stop {
    fn from(reason: Deny) -> Self {
        Self::Said(denied(reason))
    }
}

/// `Ok(false)`: the write was lost to another, and the caller looks at what stands now. A second new row for the thread is lost too.
fn written(done: Result<(), Stop>) -> Result<bool, Refusal> {
    match done {
        Ok(()) => Ok(true),
        Err(Stop::Said(refusal)) => Err(Refusal::Said(refusal)),
        Err(Stop::Lost) => Ok(false),
        Err(Stop::Db(error)) => Err(unwritten(error)),
    }
}

/// Before the tables are there a write answers 503.
fn unwritten(error: DbError) -> Refusal {
    if is_missing_relation(&error) {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        no(code!("migration_pending"), status)
    } else {
        error.into()
    }
}

fn twice(done: Result<(), Stop>) -> Result<(), Stop> {
    done.map_err(|stop| match stop {
        Stop::Db(error) if error.kind() == DbErrorKind::UniqueViolation => Stop::Lost,
        stop => stop,
    })
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    listing_id: Option<String>,
    buyer_profile_id: Uuid,
    seller_profile_id: Option<Uuid>,
    seller_id: String,
    owner_id: Option<Uuid>,
    /// Of the buyer's account.
    created_at: DbTime,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Listing {
    id: String,
    listing_type: String,
    compliance_status: String,
    verified: bool,
    verification_notes: Option<String>,
    affiliate_url: Option<String>,
    slug: Option<String>,
}

async fn read_listing<'e>(
    on: impl Executor<'e, Database = Postgres>,
    id: &str,
) -> Result<Option<Listing>, DbError> {
    let listing = sqlx::query_as(
        r#"SELECT l.id, l."listingType", l."complianceStatus", l.verified, l."verificationNotes", l."affiliateUrl", c.slug
           FROM "Listing" l LEFT JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = $1"#,
    );
    Ok(listing.bind(id).fetch_optional(on).await?)
}

/// What a listing is asked with to learn the kind of its deal. Neither changes behind a lock.
#[derive(Clone, Copy)]
struct Setting {
    thread: ThreadKind,
    desk: bool,
}

impl Listing {
    /// ⛔ The same question as the chat's page asks, and here also whether the listing is a desk's.
    fn deal_kind(&self, setting: Setting) -> Option<DealKind> {
        deal_in_scope(&DealScope {
            listing: Some(DealListing {
                listing_type: Some(&self.listing_type),
                category_slug: self.slug.as_deref(),
                compliance_status: Some(&self.compliance_status),
                verified: Some(self.verified),
                verification_notes: self.verification_notes.as_deref(),
                affiliate_url: self.affiliate_url.as_deref(),
            }),
            thread_kind: Some(setting.thread.as_str()),
            eno_desk: setting.desk,
        })
    }
}

struct Thread {
    id: String,
    row: Row,
    listing: Option<Listing>,
    /// The time of the request. The transactions ask the database for theirs.
    now: DbTime,
}

/// What a deal is about, as its rows keep it.
#[derive(Clone)]
struct Terms {
    thread: String,
    listing_id: String,
    shop: String,
    seller: Uuid,
    buyer: Uuid,
    kind: DealKind,
}

async fn act(
    cx: &Cx,
    scope: &EditionScope,
    me: &Person,
    id: &str,
    action: Action,
) -> Result<Reply, Refusal> {
    // PostgreSQL takes no NUL in a text, so no row has one.
    if id.contains('\0') {
        return Err(Refusal::not_found());
    }
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT c."listingId", c."buyerProfileId", c."sellerProfileId", c."sellerId", s."ownerId", b."createdAt"
           FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" JOIN "Profile" b ON b.id = c."buyerProfileId"
           WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let row = row.ok_or(Refusal::not_found())?;
    let hidden = scope
        .is_seller_hidden_here(None, Some(&row.seller_id))
        .await;
    if hidden.map_err(Refusal::failed)? {
        return Err(Refusal::not_found());
    }
    let listing = match &row.listing_id {
        Some(id) => read_listing(&cx.db, id).await?,
        None => None,
    };
    let thread = Thread {
        id: id.to_owned(),
        row,
        listing,
        now: DbTime::now(),
    };
    match action {
        Action::Decline => thread.decline(cx, me).await,
        Action::Request { listing_id } => thread.request(cx, scope, me, &listing_id).await,
        Action::Confirm { listing_id } => {
            let deal = thread.seller_side(cx, scope, me, Some(&listing_id)).await?;
            thread.confirm(cx, me, deal).await
        }
        Action::Withdraw => {
            let deal = thread.seller_side(cx, scope, me, None).await?;
            thread.withdraw(cx, me, deal).await
        }
    }
}

async fn reviewed<'e>(
    on: impl Executor<'e, Database = Postgres>,
    thread: &str,
) -> Result<bool, DbError> {
    let review = sqlx::query(r#"SELECT id FROM "Review" WHERE "conversationId" = $1"#);
    Ok(review.bind(thread).fetch_optional(on).await?.is_some())
}

/// ⛔ The phone eno itself confirmed, not the number in the profile, which anybody can type there.
async fn phone_verified(db: &Db, person: Uuid) -> Result<bool, DbError> {
    let event = sqlx::query(
        r#"SELECT id FROM "TrustEvent" WHERE "subjectProfileId" = $1 AND reason = 'phone_verified' LIMIT 1"#,
    );
    Ok(event.bind(person).fetch_optional(db).await?.is_some())
}

/// The confirmations of this seller since `since`, in all threads.
async fn confirmed_since<'e>(
    on: impl Executor<'e, Database = Postgres>,
    seller: Uuid,
    since: DbTime,
) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(
        r#"SELECT count(*) FROM "DealConfirmationEvent" WHERE "actorProfileId" = $1 AND action = 'confirm' AND "createdAt" >= $2"#,
    );
    Ok(count.bind(seller).bind(since).fetch_one(on).await?)
}

/// Adds a line to the record of who did what. It outlives the thread, and the limits count it.
async fn record(tx: &mut Tx<'_>, terms: &Terms, actor: Uuid, action: &str) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "DealConfirmationEvent"
             (id, "conversationId", "listingId", "sellerId", "actorProfileId", "buyerProfileId", action, "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
    )
    .bind(cuid())
    .bind(&terms.thread)
    .bind(&terms.listing_id)
    .bind(&terms.shop)
    .bind(actor)
    .bind(terms.buyer)
    .bind(action)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Locks the thread's row and reads the listing again behind it: the listing may have been taken down, hidden or changed its kind since.
async fn hold(tx: &mut Tx<'_>, terms: &Terms, setting: Setting) -> Result<(), Stop> {
    let locked: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "listingId" FROM "Conversation" WHERE id = $1 FOR UPDATE"#)
            .bind(&terms.thread)
            .fetch_optional(&mut **tx)
            .await?;
    if locked.flatten().as_ref() != Some(&terms.listing_id) {
        return Err(Stop::Said(LISTING_CHANGED));
    }
    let listing = read_listing(&mut **tx, &terms.listing_id).await?;
    if listing.and_then(|listing| listing.deal_kind(setting)) != Some(terms.kind) {
        return Err(Deny::NotReviewable.into());
    }
    if reviewed(&mut **tx, &terms.thread).await? {
        return Err(Deny::AlreadyReviewed.into());
    }
    Ok(())
}

/// The thread's deal with these terms: a new row, or the one that is there if nothing stands on it and a confirmation is left.
/// `confirmed_at`: confirmed by the seller at this time; `None`: asked for by the buyer.
async fn save(tx: &mut Tx<'_>, terms: &Terms, confirmed_at: Option<DbTime>) -> Result<(), Stop> {
    let there = sqlx::query(r#"SELECT id FROM "DealConfirmation" WHERE "conversationId" = $1"#)
        .bind(&terms.thread)
        .fetch_optional(&mut **tx)
        .await?
        .is_some();
    let write = if there {
        sqlx::query(
            r#"UPDATE "DealConfirmation"
                  SET "listingId" = $2, "sellerId" = $3, "sellerProfileId" = $4, "buyerProfileId" = $5, kind = $6, "confirmedAt" = $7,
                      "confirmCount" = "confirmCount" + $8, "updatedAt" = $9, "revokedAt" = NULL
                WHERE "conversationId" = $1 AND "confirmedAt" IS NULL AND "reviewId" IS NULL AND "declinedAt" IS NULL
                  AND "confirmCount" < $10"#,
        )
    } else {
        sqlx::query(
            r#"INSERT INTO "DealConfirmation"
                 ("conversationId", "listingId", "sellerId", "sellerProfileId", "buyerProfileId", kind, "confirmedAt", "confirmCount",
                  "updatedAt", id, "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $9)"#,
        )
    };
    let write = write
        .bind(&terms.thread)
        .bind(&terms.listing_id)
        .bind(&terms.shop)
        .bind(terms.seller)
        .bind(terms.buyer)
        .bind(terms.kind.as_str())
        .bind(confirmed_at)
        .bind(i32::from(confirmed_at.is_some()))
        .bind(DbTime::now());
    let write = if there {
        write.bind(MAX_CONFIRMS_PER_THREAD)
    } else {
        write.bind(cuid())
    };
    one(write.execute(&mut **tx).await?.rows_affected())
}

const fn one(changed: u64) -> Result<(), Stop> {
    if changed == 1 {
        Ok(())
    } else {
        Err(Stop::Lost)
    }
}

/// The millisecond `days` before `now`.
fn ago(now: DbTime, days: i64) -> DbTime {
    DbTime::from_millis(now.millis() - days * DAY_MS).unwrap_or(now)
}

/// What the seller's two actions both read.
struct SellerSide {
    listing_id: String,
    kind: DealKind,
    setting: Setting,
    deal: Option<DealRow>,
    reviewed: bool,
    blocked: bool,
}

impl Thread {
    async fn setting(&self, cx: &Cx, scope: &EditionScope, listing: &Listing) -> Setting {
        let (thread, desk) = tokio::join!(
            thread_kind(&cx.db, &cx.config, Some(&listing.id)),
            is_eno_desk_thread(cx, scope, &self.row.seller_id, Some(&listing.id)),
        );
        Setting { thread, desk }
    }

    /// The text messages and offers of both sides that were not taken back. Calls and the deal's own lines do not count.
    async fn messages(&self, db: &Db) -> Result<MessageCounts, DbError> {
        let counts: (i64, i64) = sqlx::query_as(
            r#"SELECT count(*) FILTER (WHERE "senderProfileId" = $2), count(*) FILTER (WHERE "senderProfileId" = $3)
               FROM "Message"
               WHERE "conversationId" = $1 AND "deletedAt" IS NULL AND kind IN ('text', 'offer') AND "senderProfileId" IN ($2, $3)"#,
        )
        .bind(&self.id)
        .bind(self.row.buyer_profile_id)
        .bind(self.row.seller_profile_id)
        .fetch_one(db)
        .await?;
        let (buyer, seller) = counts;
        Ok(MessageCounts { buyer, seller })
    }

    async fn reviewed(&self, db: &Db) -> Result<bool, DbError> {
        reviewed(db, &self.id).await
    }

    /// Puts the line of a saved step into the chat. The step stands without it.
    async fn say(&self, cx: &Cx, me: Uuid, kind: PlainKind, line: &str) {
        let thread = ConvoForSend {
            id: self.id.clone(),
            buyer_profile_id: self.row.buyer_profile_id,
            seller_profile_id: self.row.seller_profile_id,
            listing_id: self.row.listing_id.clone(),
            visa_application_id: None,
        };
        let opts = SendOpts {
            kind,
            ..SendOpts::default()
        };
        if let Err(error) = insert_message(cx, &thread, me, line, opts).await {
            let step = match kind {
                PlainKind::DealConfirmed => "confirm",
                PlainKind::DealWithdrawn => "withdraw",
                _ => "request",
            };
            tracing::error!(%error, thread = self.id, "[deal] {step} line failed");
        }
    }

    /// The buyer's "No, I didn't". ⛔ The deal's row decides, not what the listing is today: a seller who changed its type afterwards does
    /// not take this answer away.
    async fn decline(self, cx: &Cx, me: &Person) -> Result<Reply, Refusal> {
        if self.row.buyer_profile_id != me.id {
            return Err(Refusal::forbidden());
        }
        let Some(deal) = read_deal_confirmation(&cx.db, &self.id).await? else {
            return Err(deny(Deny::NotTheBuyer));
        };
        let listing = self.listing.as_ref().map(|listing| ThreadListingBits {
            id: listing.id.clone(),
            compliance_status: Some(listing.compliance_status.clone()),
            verified: Some(listing.verified),
            verification_notes: listing.verification_notes.clone(),
        });
        let compliance =
            deal_listing_compliance(&cx.db, &deal.listing_id, listing.as_ref()).await?;
        let viewer = me.id.to_string();
        match may_review_service_deal(
            Some(&deal),
            Some(&viewer),
            &self.row.seller_id,
            compliance.as_deref(),
            self.now,
        ) {
            Ok(()) => {}
            Err(Deny::DealDeclined) => return Ok(DECLINED),
            Err(reason) => return Err(deny(reason)),
        }
        if self.reviewed(&cx.db).await? {
            return Err(deny(Deny::AlreadyReviewed));
        }
        // ⛔ A "No" to a deal this buyer asked for is not held against the seller: three accounts could otherwise flag anybody. Only the
        // confirmation that stands counts: a request from before an undo does not.
        let (asked, undone): (Option<DbTime>, Option<DbTime>) = sqlx::query_as(
            r#"SELECT max("createdAt") FILTER (WHERE action = 'request' AND "actorProfileId" = $2),
                      max("createdAt") FILTER (WHERE action IN ('withdraw', 'admin_withdraw'))
               FROM "DealConfirmationEvent" WHERE "conversationId" = $1"#,
        )
        .bind(&self.id)
        .bind(me.id)
        .fetch_one(&cx.db)
        .await?;
        let asked = asked.is_some_and(|asked| undone.is_none_or(|undone| asked > undone));
        let seller = Uuid::try_parse(&deal.seller_profile_id).map_err(Refusal::failed)?;
        let terms = Terms {
            thread: self.id.clone(),
            listing_id: deal.listing_id,
            shop: deal.seller_id,
            seller,
            buyer: me.id,
            // Not written.
            kind: DealKind::Purchase,
        };
        let shop = terms.shop.clone();
        let done = cx
            .db
            .transaction(move |tx| Box::pin(async move { say_no(tx, &terms, asked).await }))
            .await;
        if !written(done)? {
            // The seller's undo or the buyer's own review was first.
            let deal = read_deal_confirmation(&cx.db, &self.id).await?;
            let deal = deal.ok_or(deny(Deny::NotConfirmed))?;
            if deal.declined_at.is_some() {
                return Ok(DECLINED);
            }
            let cutoff = undo_cutoff(self.now);
            return Err(deny(if has_review(&deal) {
                Deny::AlreadyReviewed
            } else if deal.revoked_at.is_none() && deal.confirmed_at.is_some_and(|at| at > cutoff) {
                Deny::ReviewNotOpen
            } else {
                Deny::NotConfirmed
            }));
        }
        if !asked {
            let (db, since) = (cx.db.clone(), ago(self.now, DECLINE_FLAG_WINDOW_DAYS));
            cx.db.spawn_tracked("deal.declineFlag", AFTER, async move {
                if let Err(error) = flag_declines(&db, &shop, seller, since).await {
                    tracing::error!(%error, "[deal] decline flag failed");
                }
            });
        }
        Ok(DECLINED)
    }

    /// The buyer's "I bought this, please confirm".
    async fn request(
        self,
        cx: &Cx,
        scope: &EditionScope,
        me: &Person,
        snapshot: &str,
    ) -> Result<Reply, Refusal> {
        let row = &self.row;
        if row.buyer_profile_id != me.id {
            return Err(Refusal::forbidden());
        }
        // A review seat writes no line into a teacher's thread.
        if seat_meets_teacher(cx, me, row.seller_profile_id).await? {
            return Err(Refusal::forbidden());
        }
        if row.listing_id.as_deref() != Some(snapshot) {
            return Err(Refusal::Said(LISTING_CHANGED));
        }
        let listing = self.listing.as_ref().ok_or(deny(Deny::NotReviewable))?;
        let setting = self.setting(cx, scope, listing).await;
        let kind = listing.deal_kind(setting);
        let kind = kind.ok_or(deny(Deny::NotReviewable))?;
        let (deal, reviewed, blocked, messages) = tokio::try_join!(
            read_deal_confirmation(&cx.db, &self.id),
            self.reviewed(&cx.db),
            is_blocked_between(cx, Some(me.id), row.seller_profile_id),
            self.messages(&cx.db),
        )?;
        let id = me.id.to_string();
        let seller_id = row.seller_profile_id.map(|id| id.to_string());
        let owner_id = row.owner_id.map(|id| id.to_string());
        let decision = can_request_deal(&RequestContext {
            actor_profile_id: Some(&id),
            buyer_profile_id: &id,
            thread_seller_profile_id: seller_id.as_deref(),
            seller_owner_id: owner_id.as_deref(),
            kind: Some(kind),
            blocked,
            deal: deal.as_ref(),
            thread_has_review: reviewed,
            messages,
            buyer: BuyerAccount {
                created_at: row.created_at,
                phone_verified: phone_verified(&cx.db, me.id).await?,
                // Asked before the body was read.
                suspended: false,
            },
            now: self.now,
        });
        let seller = match (decision, row.seller_profile_id) {
            (Ok(Noop(true)), _) => return Ok(pending(kind)),
            (Ok(Noop(false)), Some(seller)) => seller,
            (Err(Deny::NotYetConfirmable), _) => {
                return Err(no(code!("not_yet_requestable"), StatusCode::FORBIDDEN));
            }
            (Err(reason), _) => return Err(deny(reason)),
            (Ok(_), None) => return Err(deny(Deny::NotReviewable)),
        };
        let terms = Terms {
            thread: self.id.clone(),
            listing_id: listing.id.clone(),
            shop: row.seller_id.clone(),
            seller,
            buyer: me.id,
            kind,
        };
        let own = terms.clone();
        let done = cx
            .db
            .transaction(move |tx| {
                Box::pin(async move {
                    hold(tx, &own, setting).await?;
                    save(tx, &own, None).await?;
                    Ok(record(tx, &own, own.buyer, "request").await?)
                })
            })
            .await;
        if !written(twice(done))? {
            let deal = read_deal_confirmation(&cx.db, &self.id).await?;
            // Another tap was first.
            if deal_requested(deal.as_ref()) {
                return Ok(pending(kind));
            }
            return Err(deny(match deal {
                Some(deal) if has_review(&deal) => Deny::AlreadyReviewed,
                Some(deal) if deal.declined_at.is_some() => Deny::DealDeclined,
                Some(deal) if deal.confirmed_at.is_some() => Deny::AlreadyConfirmed,
                _ => Deny::ConfirmBudgetSpent,
            }));
        }
        let line = deal_requested_line(kind);
        self.say(cx, me.id, PlainKind::DealRequested, line).await;
        // The line alone only moves the number on the inbox.
        let own = cx.clone();
        cx.db
            .spawn_tracked("deal.requestNotice", AFTER, async move {
                let notice = DealRequestNotice {
                    seller_profile_id: seller,
                    conversation_id: &terms.thread,
                    listing_id: &terms.listing_id,
                    kind: kind.as_str(),
                };
                let told = notify_deal_request(&own.db, &Devices(own.clone()), notice, false).await;
                if let Err(error) = told {
                    tracing::error!(%error, "[deal] request notify failed");
                }
            });
        Ok(pending(kind))
    }

    /// `snapshot`: the listing of the dialog for a confirmation, `None` for the undo.
    async fn seller_side(
        &self,
        cx: &Cx,
        scope: &EditionScope,
        me: &Person,
        snapshot: Option<&str>,
    ) -> Result<SellerSide, Refusal> {
        let row = &self.row;
        // ⛔ Both the thread's seller and the owner of the shop. A shop without an owner has nobody who could confirm.
        if row.seller_profile_id != Some(me.id) || row.owner_id != Some(me.id) {
            return Err(Refusal::forbidden());
        }
        if seat_meets_teacher(cx, me, Some(row.buyer_profile_id)).await? {
            return Err(Refusal::forbidden());
        }
        if snapshot.is_some() && snapshot != row.listing_id.as_deref() {
            return Err(Refusal::Said(LISTING_CHANGED));
        }
        let listing = self.listing.as_ref().ok_or(deny(Deny::NotReviewable))?;
        let setting = self.setting(cx, scope, listing).await;
        let mut kind = listing.deal_kind(setting);
        // ⛔ The undo follows the stored deal: a seller who changed the listing's type within the ten minutes keeps it, under the kind that
        // was confirmed. A confirmation is a new act and needs a listing that carries a deal now.
        if snapshot.is_none() && !setting.desk && setting.thread == ThreadKind::Listing {
            let stored = read_deal_confirmation(&cx.db, &self.id).await?;
            let stored = stored.and_then(|deal| DealKind::parse(&deal.kind));
            kind = stored.or(kind);
        }
        let kind = kind.ok_or(deny(Deny::NotReviewable))?;
        let (deal, reviewed, blocked) = tokio::try_join!(
            read_deal_confirmation(&cx.db, &self.id),
            self.reviewed(&cx.db),
            is_blocked_between(cx, Some(me.id), Some(row.buyer_profile_id)),
        )?;
        Ok(SellerSide {
            listing_id: listing.id.clone(),
            kind,
            setting,
            deal,
            reviewed,
            blocked,
        })
    }

    async fn confirm(self, cx: &Cx, me: &Person, side: SellerSide) -> Result<Reply, Refusal> {
        let (kind, setting, deal) = (side.kind, side.setting, side.deal.as_ref());
        let of_this_kind = deal.is_some_and(|deal| deal.kind == kind.as_str());
        // ⛔ A purchase only after the buyer has said so; a seller of goods who acts first names the buyer elsewhere. And what the buyer
        // said is what is confirmed: a listing that was a rental then and is goods now cannot be.
        if !of_this_kind && (kind == DealKind::Purchase || deal_requested(deal)) {
            return Err(deny(Deny::NotReviewable));
        }
        let (since, buyer) = (ago(self.now, 1), self.row.buyer_profile_id);
        // ⛔ Without the record of confirmations there is no limit, so nothing is confirmed.
        let confirms = confirmed_since(&cx.db, me.id, since).await;
        let confirms = confirms.map_err(unwritten)?;
        let (messages, gate, phone_verified) = tokio::try_join!(
            self.messages(&cx.db),
            messaging_gate(&cx.db, buyer),
            phone_verified(&cx.db, buyer),
        )?;
        let (id, buyer_id) = (me.id.to_string(), buyer.to_string());
        let decision = can_confirm_deal(&ConfirmContext {
            actor_profile_id: Some(&id),
            thread_seller_profile_id: Some(&id),
            buyer_profile_id: &buyer_id,
            seller_owner_id: Some(&id),
            kind: Some(kind),
            blocked: side.blocked,
            deal,
            thread_has_review: side.reviewed,
            messages,
            buyer: BuyerAccount {
                created_at: self.row.created_at,
                phone_verified,
                suspended: gate.is_some(),
            },
            confirms_last_24h: confirms,
            now: self.now,
        });
        // It stands already: no second row and no second line.
        if decision.map_err(deny)? == Noop(true) {
            return Ok(standing(kind, deal, side.reviewed));
        }
        let terms = Terms {
            thread: self.id.clone(),
            listing_id: side.listing_id,
            shop: self.row.seller_id.clone(),
            seller: me.id,
            buyer,
            kind,
        };
        let own = terms.clone();
        let done = cx
            .db
            .transaction(move |tx| Box::pin(async move { say_yes(tx, &own, setting, since).await }))
            .await;
        if !written(twice(done))? {
            let again = read_deal_confirmation(&cx.db, &self.id).await?;
            // Another tap was first.
            if deal_state(again.as_ref(), false) == DealState::Confirmed {
                return Ok(standing(kind, again.as_ref(), side.reviewed));
            }
            return Err(deny(match again {
                Some(deal) if has_review(&deal) => Deny::AlreadyReviewed,
                Some(deal) if deal.declined_at.is_some() => Deny::DealDeclined,
                _ => Deny::ConfirmBudgetSpent,
            }));
        }
        let line = deal_confirmed_line(kind);
        self.say(cx, me.id, PlainKind::DealConfirmed, line).await;
        let saved = read_deal_confirmation(&cx.db, &self.id).await;
        let saved = saved.ok().flatten().unwrap_or_else(|| DealRow {
            listing_id: terms.listing_id,
            seller_id: terms.shop,
            seller_profile_id: id,
            buyer_profile_id: buyer_id,
            kind: kind.as_str().to_owned(),
            confirmed_at: Some(self.now),
            revoked_at: None,
            declined_at: None,
            confirm_count: deal.map_or(0, |deal| deal.confirm_count) + 1,
            review_id: None,
            updated_at: None,
        });
        Ok(standing(kind, Some(&saved), side.reviewed))
    }

    async fn withdraw(self, cx: &Cx, me: &Person, side: SellerSide) -> Result<Reply, Refusal> {
        let id = me.id.to_string();
        let decision = can_withdraw_deal(&WithdrawContext {
            actor_profile_id: Some(&id),
            thread_seller_profile_id: Some(&id),
            seller_owner_id: Some(&id),
            blocked: side.blocked,
            deal: side.deal.as_ref(),
            thread_has_review: side.reviewed,
            now: self.now,
        });
        decision.map_err(deny)?;
        let deal = side.deal.ok_or(deny(Deny::NotConfirmed))?;
        let (terms, seen) = (
            Terms {
                thread: self.id.clone(),
                listing_id: deal.listing_id.clone(),
                shop: self.row.seller_id.clone(),
                seller: me.id,
                buyer: self.row.buyer_profile_id,
                kind: side.kind,
            },
            deal.confirmed_at,
        );
        let done = cx
            .db
            .transaction(move |tx| Box::pin(async move { undo(tx, &terms, seen).await }))
            .await;
        if !written(done)? {
            let again = read_deal_confirmation(&cx.db, &self.id).await?;
            return Err(deny(match again {
                Some(deal) if has_review(&deal) => Deny::AlreadyReviewed,
                Some(deal) if deal.declined_at.is_some() => Deny::DealDeclined,
                Some(deal) if deal.confirmed_at.is_some() => Deny::WithdrawWindowClosed,
                _ => Deny::NotConfirmed,
            }));
        }
        let line = DEAL_WITHDRAWN_LINE;
        self.say(cx, me.id, PlainKind::DealWithdrawn, line).await;
        let deal = DealRow {
            confirmed_at: None,
            revoked_at: Some(self.now),
            ..deal
        };
        Ok(standing(side.kind, Some(&deal), side.reviewed))
    }
}

fn has_review(deal: &DealRow) -> bool {
    deal.review_id.as_deref().is_some_and(|id| !id.is_empty())
}

async fn seat_meets_teacher(cx: &Cx, me: &Person, other: Option<Uuid>) -> Result<bool, DbError> {
    let seat = SeatOpts {
        actor_email: Some(me.email.as_deref()),
        ..SeatOpts::default()
    };
    review_seat_meets_teacher(&cx.db, me.id, other, seat).await
}

async fn say_yes(
    tx: &mut Tx<'_>,
    terms: &Terms,
    setting: Setting,
    since: DbTime,
) -> Result<(), Stop> {
    // ⛔ One confirmation of this seller at a time, and the day's count again behind the lock: many at once in many threads would all pass
    // the first count.
    let one_at_a_time = LockKey::text(format!("deal-confirm:{}", terms.seller));
    tx.lock(&one_at_a_time).await?;
    hold(tx, terms, setting).await?;
    // The undo, the "No" and the review are judged by the database's clock, so the confirmation is stamped with it.
    let at = db_now(tx).await?;
    if confirmed_since(&mut **tx, terms.seller, since).await? >= DAILY_CONFIRMS_PER_SELLER {
        return Err(Deny::ConfirmCap.into());
    }
    save(tx, terms, Some(at)).await?;
    Ok(record(tx, terms, terms.seller, "confirm").await?)
}

/// `seen`: the confirmation that was read; a newer one stays.
async fn undo(tx: &mut Tx<'_>, terms: &Terms, seen: Option<DbTime>) -> Result<(), Stop> {
    lock_deal_row(tx, &terms.thread).await?;
    let now = db_now(tx).await?;
    let undone = sqlx::query(
        r#"UPDATE "DealConfirmation" SET "confirmedAt" = NULL, "revokedAt" = $2, "updatedAt" = $3
            WHERE "conversationId" = $1 AND "confirmedAt" = $4 AND "confirmedAt" > $5
              AND "revokedAt" IS NULL AND "reviewId" IS NULL AND "declinedAt" IS NULL"#,
    )
    .bind(&terms.thread)
    .bind(now)
    .bind(DbTime::now())
    .bind(seen)
    .bind(undo_cutoff(now))
    .execute(&mut **tx)
    .await?;
    one(undone.rows_affected())?;
    Ok(record(tx, terms, terms.seller, "withdraw").await?)
}

/// `asked`: the buyer had asked for the confirmation, so the "No" does not count against the seller.
async fn say_no(tx: &mut Tx<'_>, terms: &Terms, asked: bool) -> Result<(), Stop> {
    lock_deal_row(tx, &terms.thread).await?;
    let now = db_now(tx).await?;
    if reviewed(&mut **tx, &terms.thread).await? {
        return Err(Deny::AlreadyReviewed.into());
    }
    let declined = sqlx::query(
        r#"UPDATE "DealConfirmation" SET "declinedAt" = $2, "updatedAt" = $3
            WHERE "conversationId" = $1 AND "buyerProfileId" = $4 AND "reviewId" IS NULL AND "declinedAt" IS NULL AND "revokedAt" IS NULL
              AND "confirmedAt" <= $5 AND "confirmedAt" >= $6"#,
    )
    .bind(&terms.thread)
    .bind(now)
    .bind(DbTime::now())
    .bind(terms.buyer)
    .bind(undo_cutoff(now))
    .bind(ago(now, REVIEW_WINDOW_DAYS))
    .execute(&mut **tx)
    .await?;
    one(declined.rows_affected())?;
    let action = if asked {
        "declined_own_request"
    } else {
        "declined"
    };
    Ok(record(tx, terms, terms.buyer, action).await?)
}

/// ⛔ Counted from the record, never from the deals: a buyer who erases the account takes the deals along. Only the admins see the flag.
async fn flag_declines(db: &Db, shop: &str, seller: Uuid, since: DbTime) -> Result<(), DbError> {
    let declines = sqlx::query_scalar(
        r#"SELECT count(*) FROM "DealConfirmationEvent" WHERE "sellerId" = $1 AND action = 'declined' AND "createdAt" >= $2"#,
    )
    .bind(shop)
    .bind(since)
    .fetch_one(db)
    .await?;
    if declines_warrant_flag(declines) {
        flag_for_review(db, seller, FlagReason::DealDeclines, false).await;
    }
    Ok(())
}

/// `sendPushToProfile` for [`notify_deal_request`].
struct Devices(Cx);

impl Push for Devices {
    fn send_to_profile(
        &self,
        profile: Uuid,
        payload: PushPayload,
    ) -> BoxFuture<'_, Result<u32, Error>> {
        let input = PushInput {
            title: PushText::Plain(payload.title),
            body: payload.body.map(PushText::Plain),
            url: payload.url,
            tag: payload.tag,
            badge: payload.badge,
            silent: payload.silent,
            ring: payload.ring,
        };
        Box::pin(async move {
            Ok(send_push_to_profile(&self.0, profile, input, &PushDelivery::default()).await?)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_deal_tests.rs"]
mod tests;
