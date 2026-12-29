//! `src/lib/service-deal-server.ts`; unit `shared:lib#51`, note `shared-lib-51.md`.
//!
//! The database side of "the seller confirms the deal in the chat". Where the table is missing, there is no deal.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::rental_check_desk_ids::RENTAL_DESK_SELLER_IDS;
use eno_base::service_deal::{DealKind, DealRow, MAX_CONFIRMS_PER_THREAD, is_missing_relation};
use eno_base::support_thread::SUPPORT_SELLER_ID;
use eno_base::teachers_job_dms_constants::JOBS_DESK_SELLER_ID;
use eno_core::cx::Cx;
use eno_core::edition_scope::EditionScope;
use eno_core::trips_dm_thread::{get_trip_assistance_listing_id, trip_desk_owner_emails};
use eno_core::visa_shop::visa_shop_listings;
use eno_db::{Db, DbError, DbTime, LockKey, Tx, TxOptions, cuid};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::licence_stamp::LICENCE_HELD_NOTE;
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::{Uuid, uuid};

/// Who acts in `DealConfirmationEvent` when eno's moderation does. Nobody's profile, and not the nil id, which stands for an erased person.
/// The admin's email is in the audit row.
pub const MODERATION_ACTOR_ID: Uuid = uuid!("00000000-0000-0000-0000-00000000a0d1");

/// Above the 5 s wait for the audit lock, so that the database answers a wait that is stuck.
const WITHDRAW_LIMIT: Duration = Duration::from_secs(15);

const TAKEN_DOWN: &str = "taken_down";

const DEAL: &str = r#"SELECT "listingId", "sellerId", "sellerProfileId"::text, "buyerProfileId"::text, kind, "confirmedAt", "revokedAt",
       "declinedAt", "confirmCount", "reviewId", "updatedAt"
  FROM "DealConfirmation" WHERE "conversationId" = $1"#;

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct StoredDeal {
    listing_id: String,
    seller_id: String,
    seller_profile_id: String,
    buyer_profile_id: String,
    kind: String,
    confirmed_at: Option<DbTime>,
    revoked_at: Option<DbTime>,
    declined_at: Option<DbTime>,
    confirm_count: i32,
    review_id: Option<String>,
    updated_at: DbTime,
}

impl From<StoredDeal> for DealRow {
    fn from(d: StoredDeal) -> Self {
        Self {
            listing_id: d.listing_id,
            seller_id: d.seller_id,
            seller_profile_id: d.seller_profile_id,
            buyer_profile_id: d.buyer_profile_id,
            kind: d.kind,
            confirmed_at: d.confirmed_at,
            revoked_at: d.revoked_at,
            declined_at: d.declined_at,
            confirm_count: d.confirm_count.into(),
            review_id: d.review_id,
            updated_at: Some(d.updated_at),
        }
    }
}

/// The thread's deal; `None` also without the table.
///
/// # Errors
/// When the query fails otherwise.
pub async fn read_deal_confirmation(db: &Db, convo: &str) -> Result<Option<DealRow>, DbError> {
    let deal = sqlx::query_as::<_, StoredDeal>(DEAL)
        .bind(convo)
        .fetch_optional(db)
        .await
        .map_err(DbError::from);
    match deal {
        Err(error) if is_missing_relation(&error) => Ok(None),
        deal => Ok(deal?.map(DealRow::from)),
    }
}

/// The same for the chat that is asked every few seconds: it must not fail because of a review button.
pub async fn read_deal_confirmation_soft(db: &Db, convo: &str) -> Option<DealRow> {
    read_deal_confirmation(db, convo)
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "[service-deal] deal read failed");
            None
        })
}

/// The deal of a thread, and what moderation says today of the listing it is about ([`deal_listing_compliance`]).
#[derive(sqlx::FromRow)]
struct StoredOwnDeal {
    #[sqlx(flatten)]
    deal: StoredDeal,
    compliance: Option<String>,
}

#[derive(Debug)]
pub struct OwnDeal {
    pub row: DealRow,
    pub compliance: Option<String>,
}

/// The same for one of the two of the thread, with a live session of that person.
///
/// # Errors
/// When the query fails, except for a missing table.
pub async fn read_own_deal(
    db: &Db,
    convo: &str,
    who: Uuid,
    session: Option<Uuid>,
) -> Result<Option<OwnDeal>, DbError> {
    let deal = sqlx::query_as::<_, StoredOwnDeal>(
        r#"SELECT "listingId", "sellerId", "sellerProfileId", "buyerProfileId", kind, "confirmedAt", "revokedAt", "declinedAt", "confirmCount",
                  "reviewId", "updatedAt", compliance FROM public.own_deal($1, $2, $3)"#,
    );
    let deal = deal.bind(convo).bind(who).bind(session).fetch_optional(db);
    match deal.await.map_err(DbError::from) {
        Err(error) if is_missing_relation(&error) => Ok(None),
        deal => Ok(deal?.map(|stored| OwnDeal {
            row: stored.deal.into(),
            compliance: stored.compliance,
        })),
    }
}

/// What a caller already knows of the thread's own listing.
#[derive(Clone, Debug)]
pub struct ThreadListingBits {
    pub id: String,
    pub compliance_status: Option<String>,
    /// `None` when it was not read, which closes nothing.
    pub verified: Option<bool>,
    pub verification_notes: Option<String>,
}

/// Moderation's word on the listing the deal is about, for the refusal to review it. A listing that is gone, unpublished or held by the
/// licence check counts as taken down. The type the listing has today does not matter: the deal's row decides.
///
/// # Errors
/// When the query fails.
pub async fn deal_listing_compliance(
    db: &Db,
    deal_listing_id: &str,
    thread: Option<&ThreadListingBits>,
) -> Result<Option<String>, DbError> {
    let (status, verified, notes) = match thread.filter(|l| l.id == deal_listing_id) {
        Some(l) => (
            l.compliance_status.clone(),
            l.verified,
            l.verification_notes.clone(),
        ),
        None => {
            let listing = sqlx::query_as(
                r#"SELECT "complianceStatus", verified, "verificationNotes" FROM "Listing" WHERE id = $1"#,
            );
            match listing.bind(deal_listing_id).fetch_optional(db).await? {
                Some(listing) => listing,
                None => return Ok(Some(TAKEN_DOWN.to_owned())),
            }
        }
    };
    let closed = verified == Some(false) || notes.as_deref() == Some(LICENCE_HELD_NOTE);
    Ok(if closed {
        Some(TAKEN_DOWN.to_owned())
    } else {
        status
    })
}

/// The database's clock now, not at the start of the transaction. Ask after [`lock_deal_row`], so that a deadline is judged after every
/// wait.
///
/// # Errors
/// When the query fails.
pub async fn db_now(tx: &mut Tx<'_>) -> Result<DbTime, DbError> {
    let now = sqlx::query_scalar::<_, OffsetDateTime>("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    Ok(now.into())
}

/// # Errors
/// When the query fails or the wait for the lock is too long.
pub async fn lock_deal_row(tx: &mut Tx<'_>, convo: &str) -> Result<(), DbError> {
    sqlx::query(r#"SELECT 1 FROM "DealConfirmation" WHERE "conversationId" = $1 FOR UPDATE"#)
        .bind(convo)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithdrawRefusal {
    NotConfirmed,
    AlreadyReviewed,
    DealDeclined,
    AlreadyResolved,
}

impl WithdrawRefusal {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotConfirmed => "not_confirmed",
            Self::AlreadyReviewed => "already_reviewed",
            Self::DealDeclined => "deal_declined",
            Self::AlreadyResolved => "already_resolved",
        }
    }
}

/// Why the transaction of [`admin_withdraw_deal`] was given up.
#[derive(Debug)]
enum GivenUp {
    /// A review of the thread exists.
    Reviewed,
    /// Another moderator decided the case first.
    Resolved,
    /// The confirmation is not the one the admin saw, or there is none.
    Lost,
    Db(DbError),
}

impl From<DbError> for GivenUp {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for GivenUp {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// eno's moderation takes back the seller's confirmation of `convo`. `seen` is the confirmation on the admin's screen: a newer one is not
/// touched. It also uses up the thread's confirmations, so the seller cannot confirm again. No line in the chat, no change of trust, and
/// the report stays open.
///
/// ⛔ The order of the locks is the design: the audit lock first, as account erasure takes it, for at most 5 s; then the rows, and never a
/// wait for one (NOWAIT), because a seller's own erasure holds them before it asks for the audit lock.
///
/// # Errors
/// When a query fails: also without the table, and with 55P03 when a lock was taken. Nothing is written then.
pub async fn admin_withdraw_deal(
    db: &Db,
    convo: &str,
    admin: &str,
    report_id: &str,
    seen: DbTime,
) -> Result<Result<(), WithdrawRefusal>, DbError> {
    let (thread, admin, report_id) = (convo.to_owned(), admin.to_owned(), report_id.to_owned());
    let done = db
        .transaction_with(TxOptions::limit(WITHDRAW_LIMIT), move |tx| {
            Box::pin(async move {
                let deal = withdraw(tx, &thread, &report_id, seen).await?;
                let detail = audit_detail(&deal, &thread, &report_id);
                append_audit(tx, audit_row(&deal, &admin, &detail)).await?;
                Ok(())
            })
        })
        .await;
    let refusal = match done {
        Ok(()) => return Ok(Ok(())),
        Err(GivenUp::Db(error)) => return Err(error),
        Err(GivenUp::Reviewed) => WithdrawRefusal::AlreadyReviewed,
        Err(GivenUp::Resolved) => WithdrawRefusal::AlreadyResolved,
        Err(GivenUp::Lost) => match read_deal_confirmation(db, convo).await? {
            Some(deal) if deal.review_id.as_deref().is_some_and(|id| !id.is_empty()) => {
                WithdrawRefusal::AlreadyReviewed
            }
            Some(deal) if deal.declined_at.is_some() => WithdrawRefusal::DealDeclined,
            _ => WithdrawRefusal::NotConfirmed,
        },
    };
    Ok(Err(refusal))
}

/// Everything but the audit row. Answers the deal as it was.
async fn withdraw(
    tx: &mut Tx<'_>,
    convo: &str,
    report_id: &str,
    seen: DbTime,
) -> Result<DealRow, GivenUp> {
    sqlx::query("SELECT set_config('lock_timeout', '5000ms', true)")
        .execute(&mut **tx)
        .await?;
    tx.lock(&LockKey::text("compliance_audit")).await?;
    // Read under its lock: whoever decided the case first is seen, whoever comes later waits for this.
    let report = sqlx::query_scalar::<_, String>(
        r#"SELECT status FROM "Report" WHERE id = $1 FOR UPDATE NOWAIT"#,
    );
    let status = report.bind(report_id).fetch_optional(&mut **tx).await?;
    if status.as_deref() != Some("open") {
        return Err(GivenUp::Resolved);
    }
    sqlx::query(
        r#"SELECT 1 FROM "DealConfirmation" WHERE "conversationId" = $1 FOR UPDATE NOWAIT"#,
    )
    .bind(convo)
    .execute(&mut **tx)
    .await?;
    let now = db_now(tx).await?;
    let conn: &mut PgConnection = tx;
    let review = sqlx::query(r#"SELECT id FROM "Review" WHERE "conversationId" = $1"#);
    if review
        .bind(convo)
        .fetch_optional(&mut *conn)
        .await?
        .is_some()
    {
        return Err(GivenUp::Reviewed);
    }
    let deal = sqlx::query_as::<_, StoredDeal>(DEAL)
        .bind(convo)
        .fetch_optional(&mut *conn)
        .await?;
    let taken_back = sqlx::query(
        r#"UPDATE "DealConfirmation" SET "confirmedAt" = NULL, "revokedAt" = $2, "confirmCount" = $3, "updatedAt" = $4
            WHERE "conversationId" = $1 AND "reviewId" IS NULL AND "revokedAt" IS NULL AND "declinedAt" IS NULL AND "confirmedAt" = $5"#,
    )
    .bind(convo)
    .bind(now)
    .bind(MAX_CONFIRMS_PER_THREAD)
    .bind(DbTime::now())
    .bind(seen)
    .execute(&mut *conn)
    .await?;
    let Some(deal) = deal.filter(|_| taken_back.rows_affected() == 1) else {
        return Err(GivenUp::Lost);
    };
    sqlx::query(
        r#"INSERT INTO "DealConfirmationEvent"
             (id, "conversationId", "listingId", "sellerId", "actorProfileId", "buyerProfileId", action, "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6::text::uuid, 'admin_withdraw', $7)"#,
    )
    .bind(cuid())
    .bind(convo)
    .bind(&deal.listing_id)
    .bind(&deal.seller_id)
    .bind(MODERATION_ACTOR_ID)
    .bind(&deal.buyer_profile_id)
    .bind(DbTime::now())
    .execute(conn)
    .await?;
    Ok(deal.into())
}

fn audit_detail(deal: &DealRow, convo: &str, report_id: &str) -> Value {
    json!({
        "conversationId": convo,
        "reportId": report_id,
        "listingId": deal.listing_id,
        "kind": deal.kind,
        "confirmedAt": deal.confirmed_at,
    })
}

fn audit_row<'a>(deal: &'a DealRow, admin: &'a str, detail: &'a Value) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(admin),
        actor_ip: None,
        action: "deal.confirmation.withdrawn",
        subject_type: SubjectType::Seller,
        subject_id: &deal.seller_id,
        detail,
        legal_basis: None,
    }
}

/// A confirmation that stands, as the moderation queue shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveDeal {
    pub kind: DealKind,
    pub confirmed_at: DbTime,
}

/// The threads among these with a confirmation that is neither taken back, declined nor reviewed. No deals when the database fails: the
/// moderation page must still open.
pub async fn live_deals_for(db: &Db, ids: &[String]) -> HashMap<String, LiveDeal> {
    match live_deals(db, ids).await {
        Ok(deals) => deals,
        Err(error) => {
            if !is_missing_relation(&error) {
                tracing::error!(op = "service-deal.liveDealsFor", %error);
            }
            HashMap::new()
        }
    }
}

async fn live_deals(db: &Db, ids: &[String]) -> Result<HashMap<String, LiveDeal>, DbError> {
    let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let ids: Vec<&str> = ids.into_iter().filter(|id| !id.is_empty()).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, (String, String, DbTime)>(
        r#"SELECT "conversationId", kind, "confirmedAt" FROM "DealConfirmation"
            WHERE "conversationId" = ANY($1) AND "confirmedAt" IS NOT NULL AND "revokedAt" IS NULL AND "declinedAt" IS NULL
              AND "reviewId" IS NULL"#,
    );
    let mut deals = HashMap::new();
    for (convo, kind, confirmed_at) in rows.bind(&ids).fetch_all(db).await? {
        if let Some(kind) = DealKind::parse(&kind) {
            deals.insert(convo, LiveDeal { kind, confirmed_at });
        }
    }
    if deals.is_empty() {
        return Ok(deals);
    }
    // A review that came by an offer is not linked to the deal.
    let found: Vec<&str> = deals.keys().map(String::as_str).collect();
    let reviewed = sqlx::query_scalar::<_, String>(
        r#"SELECT "conversationId" FROM "Review" WHERE "conversationId" = ANY($1)"#,
    );
    for convo in reviewed.bind(&found).fetch_all(db).await? {
        deals.remove(&convo);
    }
    Ok(deals)
}

const HOLDS_DEAL: &str = r#"SELECT id FROM "DealConfirmation" WHERE "conversationId" = $1"#;

/// Whether the thread has a deal in any state. Such a thread is never moved to another listing.
///
/// # Errors
/// When the query fails, except for a missing table, which holds nothing.
pub async fn thread_holds_deal(db: &Db, convo: &str) -> Result<bool, DbError> {
    let deal = sqlx::query(HOLDS_DEAL)
        .bind(convo)
        .fetch_optional(db)
        .await
        .map_err(DbError::from);
    match deal {
        Err(error) if is_missing_relation(&error) => Ok(false),
        deal => Ok(deal?.is_some()),
    }
}

/// The same inside a transaction. ⛔ It asks first whether the table is there: after an error, also a caught one, Postgres refuses the
/// rest of the transaction.
///
/// # Errors
/// When a query fails.
pub async fn thread_holds_deal_tx(tx: &mut Tx<'_>, convo: &str) -> Result<bool, DbError> {
    let present = sqlx::query_scalar::<_, bool>(
        r#"SELECT to_regclass('public."DealConfirmation"') IS NOT NULL"#,
    );
    if !present.fetch_one(&mut **tx).await? {
        return Ok(false);
    }
    let deal = sqlx::query(HOLDS_DEAL).bind(convo);
    Ok(deal.fetch_optional(&mut **tx).await?.is_some())
}

/// The desks of the eno team that have no listing: rentals, jobs and support.
#[must_use]
pub fn is_team_desk_seller(id: &str) -> bool {
    RENTAL_DESK_SELLER_IDS.contains(&id) || [JOBS_DESK_SELLER_ID, SUPPORT_SELLER_ID].contains(&id)
}

/// Whether the thread is with one of eno's own desks: a team desk, the shop of the visa and trip desk, or one of its listings. Asked by
/// seller and by listing, because the two desks share one shop. A failed look-up of the desks' sellers answers yes: a refused confirmation
/// can be repeated, a deal on a desk's listing would stay. ⚠️ A failed look-up of the desks' listings counts as no listing, as in the
/// TypeScript.
pub async fn is_eno_desk_thread(
    cx: &Cx,
    scope: &EditionScope,
    seller_id: &str,
    listing_id: Option<&str>,
) -> bool {
    let Some(listing_id) = listing_to_look_up(seller_id, listing_id) else {
        return true;
    };
    let trip_owners = trip_desk_owner_emails(cx.config.get("TRIP_DESK_OWNER_EMAIL"));
    let (desks, visa, trip) = tokio::join!(
        scope.desk_seller_ids(),
        visa_shop_listings(&cx.db, &cx.config),
        get_trip_assistance_listing_id(&cx.db, &trip_owners),
    );
    let listings = visa.iter().map(|l| l.id.as_str()).chain(trip.as_deref());
    on_a_desk(seller_id, listing_id, desks, listings)
}

/// The listing the database has to be asked about; `None` when the answer is yes without it.
fn listing_to_look_up<'a>(seller_id: &str, listing_id: Option<&'a str>) -> Option<&'a str> {
    listing_id.filter(|id| !id.is_empty() && !is_team_desk_seller(seller_id))
}

fn on_a_desk<'a>(
    seller_id: &str,
    listing_id: &str,
    desk_sellers: Result<Vec<String>, impl std::fmt::Debug>,
    mut desk_listings: impl Iterator<Item = &'a str>,
) -> bool {
    match desk_sellers {
        Ok(sellers) => {
            sellers.iter().any(|id| id == seller_id) || desk_listings.any(|id| id == listing_id)
        }
        Err(error) => {
            tracing::error!(
                ?error,
                "[service-deal] desk lookup failed — refusing (fail closed)"
            );
            true
        }
    }
}

#[cfg(test)]
#[path = "service_deal_server_tests.rs"]
mod tests;
