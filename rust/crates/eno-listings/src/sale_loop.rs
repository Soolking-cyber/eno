//! `src/lib/core/sale-loop.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
//!
//! What `trade_loop` decides is read and written here: who may be named as the buyer, the "did you buy this?" in the buyer's bell, and which
//! questions are open. A listing asks a buyer only when it is a sale of goods and not one of the services desk; a desk that cannot be resolved
//! counts as the desk.
//!
//! A row's facts are read with [`SALE_FACTS_COLUMNS`] into [`SaleFactsRow`]; a write that was decided on them carries [`push_facts_unchanged`].
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashSet, fmt, future::Future, time::Duration};

pub use eno_base::trade_loop::SALE_CONFIRM_NOTIFICATION;
use eno_base::trade_loop::{
    SaleFacts, SaleState, can_respond_to_sale, confirm_prompt_price, confirm_window_anchor,
    is_goods_sale, parse_buyer_history, sale_state,
};
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_core::cx::Error;
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, DbError, DbTime, Window, cuid, float15};
use eno_session::admin::Own;
use eno_trust::push::PushPayload;
use js_compat::text::utf16_truncate;
use serde::Serialize;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::c_category_category_data::push_scope;

/// How often one buyer is told about one listing in [`SALE_ASK_WINDOW`], whatever the seller does.
pub const SALE_ASK_LIMIT: i32 = 3;
pub const SALE_ASK_WINDOW: Window = Window::days(1);

const PUSH_LIMIT: Duration = Duration::from_secs(15);

/// `SALE_FACTS_SELECT`: what [`SaleFactsRow`] reads, from `"Listing" l`.
pub const SALE_FACTS_COLUMNS: &str = r#"l.status, l."complianceStatus", l."soldChannel", l."soldToProfileId"::text AS "soldToProfileId", l."soldAt",
 l."salePrice", l."saleConfirmedAt", l."saleDeclinedAt", l."saleBuyerHistory", l."saleConfirmPromptedAt""#;

/// `saleFacts(row)`
#[derive(Clone, Debug)]
pub struct SaleFactsRow(pub SaleFacts);

impl FromRow<'_, PgRow> for SaleFactsRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self(SaleFacts {
            status: row.try_get("status")?,
            compliance_status: row.try_get("complianceStatus")?,
            sold_channel: row.try_get("soldChannel")?,
            sold_to_profile_id: row.try_get("soldToProfileId")?,
            sold_at: row.try_get("soldAt")?,
            sale_price: row.try_get::<Option<f64>, _>("salePrice")?.map(float15),
            sale_confirmed_at: row.try_get("saleConfirmedAt")?,
            sale_declined_at: row.try_get("saleDeclinedAt")?,
            sale_buyer_history: row.try_get("saleBuyerHistory")?,
            sale_confirm_prompted_at: row.try_get("saleConfirmPromptedAt")?,
        }))
    }
}

/// `factsUnchanged`: ` AND` every column the decision read is as it was read, for a query whose `Listing` is `l`. Without `soldAt`, as in
/// TypeScript.
pub fn push_facts_unchanged(q: &mut QueryBuilder<Postgres>, f: &SaleFacts) {
    q.push(" AND l.status = ").push_bind(f.status.clone());
    if let Some(status) = &f.compliance_status {
        q.push(r#" AND l."complianceStatus" = "#)
            .push_bind(status.clone());
    }
    q.push(r#" AND l."soldChannel" IS NOT DISTINCT FROM "#)
        .push_bind(f.sold_channel.clone());
    q.push(r#" AND l."soldToProfileId" IS NOT DISTINCT FROM "#)
        .push_bind(f.sold_to_profile_id.clone())
        .push("::uuid");
    q.push(r#" AND l."salePrice" IS NOT DISTINCT FROM "#)
        .push_bind(f.sale_price);
    q.push(r#" AND l."saleConfirmedAt" IS NOT DISTINCT FROM "#)
        .push_bind(f.sale_confirmed_at);
    q.push(r#" AND l."saleDeclinedAt" IS NOT DISTINCT FROM "#)
        .push_bind(f.sale_declined_at);
    q.push(r#" AND l."saleConfirmPromptedAt" IS NOT DISTINCT FROM "#)
        .push_bind(f.sale_confirm_prompted_at);
    q.push(r#" AND l."saleBuyerHistory" IS NOT DISTINCT FROM "#)
        .push_bind(f.sale_buyer_history.clone());
}

/// Whether a buyer is asked about this listing at all.
pub async fn asks_buyer_about(
    scope: &EditionScope,
    seller_id: &str,
    listing_type: Option<&str>,
    category_slug: Option<&str>,
) -> bool {
    is_goods_sale(listing_type, category_slug) && !is_desk_seller(scope, seller_id).await
}

/// Also true when it cannot be told.
async fn is_desk_seller(scope: &EditionScope, seller_id: &str) -> bool {
    match scope.is_services_desk_listing(Some(seller_id)).await {
        Ok(desk) => desk,
        Err(error) => {
            tracing::error!(%error, op = "sale-loop.isDeskSeller");
            true
        }
    }
}

/// The threads that once carried an offer about this listing, newest first. The seller's `offer` notification is the only record of what a
/// thread was about before it moved on to another listing.
///
/// # Errors
/// Those of the database.
pub async fn offer_thread_ids_for(
    db: &Db,
    seller_profile_id: Uuid,
    listing_id: &str,
) -> Result<Vec<String>, DbError> {
    let mut ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT "conversationId" FROM "Notification"
           WHERE "recipientId" = $1 AND type = 'offer' AND "listingId" = $2 AND "conversationId" IS NOT NULL
           ORDER BY "createdAt" DESC, id LIMIT 200"#,
    )
    .bind(seller_profile_id)
    .bind(listing_id)
    .fetch_all(db)
    .await?;
    let mut seen = HashSet::new();
    ids.retain(|id| !id.is_empty() && seen.insert(id.clone()));
    Ok(ids)
}

/// `listingThreadsWhere`: who messaged about this listing, for a query whose `Conversation` is `c`. The list of buyers and the check of the
/// buyer named both use it, so that neither knows a person the other does not.
pub fn push_listing_threads(
    q: &mut QueryBuilder<Postgres>,
    seller_id: &str,
    listing_id: &str,
    offer_thread_ids: &[String],
) {
    q.push(r#"c."sellerId" = "#)
        .push_bind(seller_id.to_owned())
        .push(r#" AND (c."listingId" = "#)
        .push_bind(listing_id.to_owned());
    if !offer_thread_ids.is_empty() {
        q.push(" OR c.id = ANY(")
            .push_bind(offer_thread_ids.to_vec())
            .push(")");
    }
    q.push(")");
}

/// The buyer's thread with this seller about this listing: the one that is about it now, else the latest that once was. `None`: this person
/// cannot be named as the buyer.
///
/// # Errors
/// Those of the database.
pub async fn buyer_thread_for(
    db: &Db,
    seller_id: &str,
    seller_profile_id: Uuid,
    listing_id: &str,
    buyer_profile_id: Uuid,
) -> Result<Option<String>, DbError> {
    let offers = offer_thread_ids_for(db, seller_profile_id, listing_id).await?;
    let mut q = QueryBuilder::new(r#"SELECT c.id, c."listingId" FROM "Conversation" c WHERE "#);
    push_listing_threads(&mut q, seller_id, listing_id, &offers);
    q.push(r#" AND c."buyerProfileId" = "#)
        .push_bind(buyer_profile_id)
        // A thread about the listing behind five later ones is missed, as in TypeScript.
        .push(r#" ORDER BY c."lastMessageAt" DESC, c.id LIMIT 5"#);
    let mut threads: Vec<(String, Option<String>)> = q.build_query_as().fetch_all(db).await?;
    let about = |(_, about): &(String, Option<String>)| about.as_deref() == Some(listing_id);
    let best = threads.iter().position(about).unwrap_or(0);
    Ok((best < threads.len()).then(|| threads.swap_remove(best).0))
}

/// Everyone who said "I did not buy it": they cannot be named again.
#[must_use]
pub fn declined_buyer_ids(f: &SaleFacts) -> HashSet<String> {
    let history = parse_buyer_history(f.sale_buyer_history.as_deref());
    let declined = history
        .into_iter()
        .filter(|entry| entry.declined_at.is_some())
        .map(|entry| entry.id);
    let now = f
        .sold_to_profile_id
        .clone()
        .filter(|id| f.sale_declined_at.is_some() && !id.is_empty());
    declined.chain(now).collect()
}

/// Whether it is certain that nobody wrote about a listing made at `created`: no thread of the seller was active since. A thread may have
/// been about it and moved on, so any active one means "not certain".
///
/// # Errors
/// Those of the database.
pub async fn nobody_ever_messaged(
    db: &Db,
    seller_id: &str,
    created: DbTime,
) -> Result<bool, DbError> {
    let any: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Conversation" WHERE "sellerId" = $1 AND "lastMessageAt" >= $2)"#,
    )
    .bind(seller_id)
    .bind(created)
    .fetch_one(db)
    .await?;
    Ok(!any)
}

/// The question to one buyer.
#[derive(Clone)]
pub struct SaleAsk {
    pub buyer_profile_id: Uuid,
    pub listing_id: String,
    pub conversation_id: String,
    pub seller_name: String,
    pub listing_title: String,
    pub price: Option<f64>,
    pub currency: String,
}

/// It names people.
impl fmt::Debug for SaleAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaleAsk").finish_non_exhaustive()
    }
}

/// Puts the question in the buyer's bell and on their phone. True when the row stands and a push is on its way. One row for each buyer and
/// listing, always about the question of now: the old row goes first, whatever comes next, and a new one that is out of date by the time it is
/// written goes again. Never fails the sale.
///
/// `push`: `send_push_to_profile`, after the answer. It logs its own failures.
pub async fn notify_sale_question<P, F>(db: &Db, push: P, ask: SaleAsk) -> bool
where
    P: FnOnce(Uuid, PushPayload) -> F,
    F: Future<Output = ()> + Send + 'static,
{
    match put_question(db, &ask).await {
        Ok(Some(payload)) => {
            db.spawn_tracked(
                "sale-confirm push",
                PUSH_LIMIT,
                push(ask.buyer_profile_id, payload),
            );
            true
        }
        Ok(None) => false,
        Err(error) => {
            tracing::error!(%error, op = "sale-loop.notifySaleQuestion");
            false
        }
    }
}

async fn put_question(db: &Db, ask: &SaleAsk) -> Result<Option<PushPayload>, DbError> {
    let (buyer, listing_id) = (ask.buyer_profile_id, ask.listing_id.as_str());
    delete_question(db, buyer, listing_id).await?;
    let key = format!("{buyer}:{listing_id}");
    let limit = db.rate_limit("sale-confirm-ask", &key, SALE_ASK_LIMIT, SALE_ASK_WINDOW);
    if !limit.await.success {
        return Ok(None);
    }
    // Stored for every language, so Vietnamese and English in one.
    let title = "Xác nhận đã mua · Confirm your purchase";
    let mut body = format!("{}: {}", ask.seller_name, ask.listing_title);
    if let Some(price) = ask.price.filter(|price| *price > 0.0) {
        let money = format_money_full(price, currency_or_dong(&ask.currency), MoneyLocale::Vi);
        body.push_str(" · ");
        body.push_str(&money);
    }
    let body = utf16_truncate(&body, 140);
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", "conversationId", "listingId", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
    )
    .bind(&id)
    .bind(buyer)
    .bind(SALE_CONFIRM_NOTIFICATION)
    .bind(title)
    .bind(&body)
    .bind(&ask.seller_name)
    .bind(&ask.conversation_id)
    .bind(listing_id)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    // Read after the row exists: a change from before it is seen here, and one from after it finds the row and takes it away.
    if !still_asking(db, listing_id, buyer, ask.price).await? {
        sqlx::query(r#"DELETE FROM "Notification" WHERE id = $1"#)
            .bind(&id)
            .execute(db.one_write())
            .await?;
        return Ok(None);
    }
    Ok(Some(PushPayload {
        title: title.to_owned(),
        body: Some(body),
        url: Some(format!("/messages/{}", ask.conversation_id)),
        // A corrected price takes the place of the earlier push.
        tag: Some(format!("sale-confirm-{listing_id}")),
        badge: None,
        silent: None,
        ring: None,
    }))
}

fn currency_or_dong(currency: &str) -> &str {
    if currency.is_empty() { "₫" } else { currency }
}

/// Sold to this buyer, not answered yet, and at this price.
async fn still_asking(
    db: &Db,
    listing_id: &str,
    buyer: Uuid,
    price: Option<f64>,
) -> Result<bool, DbError> {
    let row: Option<SaleFactsRow> = QueryBuilder::<Postgres>::new("SELECT ")
        .push(SALE_FACTS_COLUMNS)
        .push(r#" FROM "Listing" l WHERE l.id = "#)
        .push_bind(listing_id)
        .build_query_as()
        .fetch_optional(db)
        .await?;
    Ok(row.is_some_and(|SaleFactsRow(facts)| {
        sale_state(&facts) == SaleState::AwaitingBuyer
            && facts.sold_to_profile_id == Some(buyer.to_string())
            && confirm_prompt_price(&facts) == price
    }))
}

async fn delete_question(db: &Db, buyer: Uuid, listing_id: &str) -> Result<(), DbError> {
    sqlx::query(
        r#"DELETE FROM "Notification" WHERE "recipientId" = $1 AND type = $2 AND "listingId" = $3"#,
    )
    .bind(buyer)
    .bind(SALE_CONFIRM_NOTIFICATION)
    .bind(listing_id)
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// Takes the question out of the buyer's bell. A failure is only logged.
pub async fn withdraw_sale_question(db: &Db, buyer: Uuid, listing_id: &str) {
    if let Err(error) = delete_question(db, buyer, listing_id).await {
        tracing::error!(%error, op = "sale-loop.withdrawSaleQuestion");
    }
}

/// One open question, as the buyer's thread shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleQuestion {
    /// The listing and the moment this buyer was first asked: a relist sold to the same person is a new sale.
    pub sale_id: String,
    pub listing_id: String,
    pub title: String,
    /// The price the buyer was asked about; null when the seller named none.
    pub price: Option<f64>,
    pub currency: String,
}

/// The questions of this seller to this buyer that the answer route would accept now, the latest sale first; none without a live session.
/// `owner`: who has the shop.
///
/// # Errors
/// The scope of the edition could not be resolved, or the read failed.
pub async fn open_sale_questions(
    db: &Db,
    scope: &EditionScope,
    buyer: Own,
    seller_id: &str,
    owner: Option<Uuid>,
    now: DbTime,
) -> Result<Vec<SaleQuestion>, Error> {
    let Some(owner) = owner else {
        return Ok(Vec::new());
    };
    if is_desk_seller(scope, seller_id).await {
        return Ok(Vec::new());
    }
    let scope = scope
        .scoped_listing(None, false)
        .await
        .map_err(|error| match error {
            ScopeError::Desk(error) => Error::Other(error.to_string()),
            ScopeError::Db(error) => Error::Other(error.to_string()),
        })?;
    // What the function says of itself: a sale on eno to this person, without an answer.
    let mut q = QueryBuilder::new(
        r#"SELECT l.status, q.compliance AS "complianceStatus", 'eno' AS "soldChannel", "#,
    );
    q.push_bind(buyer.id)
        .push(
            r#"::text AS "soldToProfileId", q.sold_at AS "soldAt", q.sale_price AS "salePrice",
 NULL::timestamp(3) AS "saleConfirmedAt", NULL::timestamp(3) AS "saleDeclinedAt", q.history AS "saleBuyerHistory", q.prompted_at AS "saleConfirmPromptedAt",
 l.id, l.title, l.currency, l."listingType", c.slug
 FROM public.own_sale_questions("#,
        )
        .push_bind(buyer.id)
        .push(", ")
        .push_bind(buyer.session)
        .push(", ")
        .push_bind(seller_id)
        .push(r#") q JOIN "Listing" l ON l.id = q.listing JOIN "Category" c ON c.id = l."categoryId" WHERE l.status = 'sold'"#);
    push_scope(&mut q, &scope);
    q.push(r#" ORDER BY q.sold_at DESC, l.id LIMIT 10"#);
    let rows = q.build().fetch_all(db).await.map_err(DbError::from)?;
    let (buyer, owner) = (buyer.id.to_string(), owner.to_string());
    let question = |row: &PgRow| -> sqlx::Result<Option<SaleQuestion>> {
        let (listing_type, category): (Option<String>, String) =
            (row.try_get("listingType")?, row.try_get("slug")?);
        let SaleFactsRow(facts) = SaleFactsRow::from_row(row)?;
        if !is_goods_sale(listing_type.as_deref(), Some(&category))
            || can_respond_to_sale(Some(&buyer), Some(&owner), &facts, now).is_err()
        {
            return Ok(None);
        }
        let id: String = row.try_get("id")?;
        let currency: String = row.try_get("currency")?;
        Ok(Some(SaleQuestion {
            sale_id: format!(
                "{id}:{}",
                confirm_window_anchor(&facts).map_or(0, DbTime::millis)
            ),
            listing_id: id,
            title: row.try_get("title")?,
            price: confirm_prompt_price(&facts),
            currency: currency_or_dong(&currency).to_owned(),
        }))
    };
    let questions: sqlx::Result<Vec<_>> = rows
        .iter()
        .filter_map(|row| question(row).transpose())
        .collect();
    Ok(questions.map_err(DbError::from)?)
}

#[cfg(test)]
#[path = "sale_loop_tests.rs"]
mod tests;
