//! `src/app/api/listings/[id]/sale-confirmation/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! The buyer's answer to "did you buy this?". ⛔ Only the buyer the sale names: everybody else gets the same 403 whatever the sale is, so
//! that nobody learns here whether a buyer was asked. The answer of before again is a 200 that writes nothing; the other one is a 409.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::trade_loop::{
    BuyerAnswer, BuyerResponsePatch, DenyReason, SALE_CONFIRM_NOTIFICATION, SaleFacts, SaleState,
    buyer_response_patch, can_respond_to_sale, confirm_prompt_price, sale_state,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{
    ApiError, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_trust::{trust::recompute_trust, user_blocks::is_blocked_between};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

use super::id_status::{Asked, Door, Failure, one_listing};
use crate::sale_loop::{SALE_FACTS_COLUMNS, SaleFactsRow, asks_buyer_about, push_facts_unchanged};

const ANSWERS: Limit = Limit {
    bucket: "sale-confirmation",
    max: 30,
    window_sec: 3600,
    strict: false,
};
/// How often the row is read again when it changed between the decision and the write.
const MAX_ATTEMPTS: usize = 3;
const TRUST_LIMIT: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let thrown = || ApiError::internal().into_response();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, thrown, |asked, request| async move {
            confirm(&asked, request).await
        })
        .await
    };
    let route = exports().post(post).done();
    Router::new().route("/api/listings/{id}/sale-confirmation", route)
}

/// The id of the caller's token, and one attempt counted: how `route()` begins with `auth: 'userId'` and a limit.
///
/// # Errors
/// 401 and 429.
pub async fn known_user(asked: &Asked, limit: &Limit) -> Result<String, Failure> {
    let user = asked.caller()?.profile_id().await;
    let user = user.filter(|id| !id.is_empty());
    let user = user.ok_or(ApiError::auth_required())?.to_owned();
    if asked.cx.config.get("NODE_ENV") != Some("development") {
        enforce(&asked.cx.db, limit, &user).await?;
    }
    Ok(user)
}

/// `price`: the number the buyer was shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Said {
    answer: BuyerAnswer,
    price: Option<f64>,
}

/// The schema of the route. Keys it does not name are left out.
fn parse(body: &Value) -> Option<Said> {
    let answer = match body.get("answer")?.as_str()? {
        "confirm" => BuyerAnswer::Yes,
        "decline" => BuyerAnswer::No,
        _ => return None,
    };
    let price = match body.get("price")? {
        Value::Null => None,
        price => Some(price.as_f64().filter(|p| p.is_finite() && *p >= 0.0)?),
    };
    Some(Said { answer, price })
}

struct Sale {
    facts: SaleFacts,
    seller_id: String,
    listing_type: String,
    category: String,
    owner: Option<Uuid>,
}

impl FromRow<'_, PgRow> for Sale {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            facts: SaleFactsRow::from_row(row)?.0,
            seller_id: row.try_get("sellerId")?,
            listing_type: row.try_get("listingType")?,
            category: row.try_get("slug")?,
            owner: row.try_get("ownerId")?,
        })
    }
}

/// One row by its id, answered only to the buyer it names: no scope of the edition.
async fn read(db: &Db, id: &str) -> Result<Option<Sale>, sqlx::Error> {
    QueryBuilder::<Postgres>::new("SELECT ")
        .push(SALE_FACTS_COLUMNS)
        .push(
            r#", l."sellerId", l."listingType", c.slug, s."ownerId" FROM "Listing" l
 JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = "#,
        )
        .push_bind(id)
        .build_query_as()
        .fetch_optional(db)
        .await
}

fn refuse(code: ErrorCode, status: StatusCode) -> Result<Response, Failure> {
    Err(ApiError::new(code, status).into())
}

async fn confirm(asked: &Asked, request: Request) -> Result<Response, Failure> {
    let user = known_user(asked, &ANSWERS).await?;
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(|fault| fault.or(code!("invalid_body")))?;
    let Some(said) = parse(&body) else {
        return refuse(code!("invalid_body"), StatusCode::BAD_REQUEST);
    };
    let (cx, id) = (&asked.cx, asked.id.as_str());
    let db = &cx.db;
    let forbidden = || refuse(code!("forbidden"), StatusCode::FORBIDDEN);
    let not_actionable = || refuse(code!("not_actionable"), StatusCode::CONFLICT);
    let (wanted, word) = match said.answer {
        BuyerAnswer::Yes => (SaleState::Confirmed, "confirmed"),
        BuyerAnswer::No => (SaleState::Declined, "declined"),
    };
    let done = || Ok(Json(json!({ "ok": true, "status": word })).into_response());
    for _ in 0..MAX_ATTEMPTS {
        let sale = read(db, id).await?.filter(|s| s.facts.status != "removed");
        let Some(sale) = sale else {
            return refuse(code!("not_found"), StatusCode::NOT_FOUND);
        };
        let facts = &sale.facts;
        // Who asks comes before what the answer would be.
        let buyer = facts.sold_to_profile_id.as_deref();
        let named = buyer.filter(|buyer| *buyer == user);
        let named = named.and_then(|buyer| Uuid::parse_str(buyer).ok());
        let from_eno = facts.status == "sold" && facts.sold_channel.as_deref() == Some("eno");
        let Some(me) = named.filter(|_| from_eno) else {
            return forbidden();
        };
        let (kind, slug) = (Some(&*sale.listing_type), Some(&*sale.category));
        if !asks_buyer_about(asked.scope()?, &sale.seller_id, kind, slug).await {
            return forbidden();
        }
        match sale_state(facts) {
            state if state == wanted => return done(),
            state @ (SaleState::Confirmed | SaleState::Declined) => {
                let body = json!({ "error": "already_resolved", "status": state });
                return Ok((StatusCode::CONFLICT, Json(body)).into_response());
            }
            _ => {}
        }
        // A "no" passes: somebody named falsely and then blocked must be able to say so.
        if said.answer == BuyerAnswer::Yes && is_blocked_between(cx, Some(me), sale.owner).await? {
            return forbidden();
        }
        let now = DbTime::now();
        let owner = sale.owner.map(|owner| owner.to_string());
        match can_respond_to_sale(Some(&user), owner.as_deref(), facts, now) {
            Ok(()) => {}
            Err(DenyReason::ListingUnavailable) => {
                return refuse(code!("listing_unavailable"), StatusCode::CONFLICT);
            }
            Err(DenyReason::NotTheBuyer | DenyReason::SellerCannotConfirm) => return forbidden(),
            Err(_) => return not_actionable(),
        }
        // Another number: the seller changed the question since.
        if confirm_prompt_price(facts) != said.price {
            return not_actionable();
        }
        let patch = buyer_response_patch(said.answer, now, facts);
        if !write(db, id, facts, patch, now).await? {
            continue;
        }
        answered(db, me, id).await;
        // A sale that was denied leaves the seller's trust now, not at the next event.
        if let (BuyerAnswer::No, Some(owner)) = (said.answer, sale.owner) {
            let own = db.clone();
            db.spawn_tracked(
                "sale-confirmation.recomputeTrust",
                TRUST_LIMIT,
                async move {
                    if let Err(error) = recompute_trust(&own, owner, false).await {
                        tracing::error!(%error, op = "sale-confirmation.recomputeTrust");
                    }
                },
            );
        }
        return done();
    }
    not_actionable()
}

/// False: the row is no longer what the decision read.
async fn write(
    db: &Db,
    id: &str,
    facts: &SaleFacts,
    patch: BuyerResponsePatch,
    now: DbTime,
) -> Result<bool, DbError> {
    // updatedAt: the fourth column.
    let mut q = QueryBuilder::<Postgres>::new(r#"UPDATE "Listing" l SET "saleConfirmedAt" = "#);
    q.push_bind(patch.sale_confirmed_at)
        .push(r#", "saleDeclinedAt" = "#)
        .push_bind(patch.sale_declined_at)
        .push(r#", "saleBuyerHistory" = "#)
        .push_bind(patch.sale_buyer_history)
        .push(r#", "updatedAt" = "#)
        .push_bind(now)
        .push(" WHERE l.id = ")
        .push_bind(id);
    push_facts_unchanged(&mut q, facts);
    let written = q.build().execute(db.one_write()).await?;
    Ok(written.rows_affected() > 0)
}

/// The question in the bell counts as read. A failure is only logged.
async fn answered(db: &Db, me: Uuid, id: &str) {
    let read = sqlx::query(
        r#"UPDATE "Notification" SET read = TRUE WHERE "recipientId" = $1 AND type = $2 AND "listingId" = $3 AND NOT read"#,
    )
    .bind(me)
    .bind(SALE_CONFIRM_NOTIFICATION)
    .bind(id)
    .execute(db.one_write());
    if let Err(error) = read.await {
        tracing::error!(%error, op = "sale-confirmation.markRead");
    }
}
