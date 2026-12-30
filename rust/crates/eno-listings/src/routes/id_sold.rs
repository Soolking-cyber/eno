//! `src/app/api/listings/[id]/sold/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! Marks an own listing sold and says to whom: a buyer on eno, who is then asked "did you buy this?", another marketplace, or nobody. No
//! body at all is a plain sale.
//!
//! ⚠️ One UPDATE that lands only on the facts the decision read: a double tap asks the buyer once, and a sale marked again never takes away
//! the buyer's own "yes".
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::trade_loop::{
    DenyReason, MarkSoldContext, MarkSoldInput, PriceInput, SaleFacts, mark_sold_asks,
    normalize_sale_price, validate_mark_sold,
};
use eno_core::{
    cx::Cx,
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
};
use eno_db::{Db, DbTime, float15};
use eno_guard::{Json, bare_500, error_text, exports, read_json_within};
use eno_trust::{
    push::{PushDelivery, PushInput, PushPayload, PushText, send_push_to_profile},
    user_blocks::is_blocked_between,
};
use js_compat::text::{trim, utf16_truncate};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

use super::id_status::{Asked, BODY_CAP, Door, Failure, one_listing, or_nothing, status_of};
use crate::{
    listings::{SalePatch, SoldMeta, set_status},
    sale_loop::{
        SALE_FACTS_COLUMNS, SaleAsk, SaleFactsRow, asks_buyer_about, buyer_thread_for,
        notify_sale_question, withdraw_sale_question,
    },
};

/// How often the row is read again when it changed between the decision and the write.
const MAX_ATTEMPTS: usize = 3;
pub(super) const MAX_PLATFORM_LEN: usize = 60;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            sold(&asked, request).await
        })
        .await
    };
    Router::new().route("/api/listings/{id}/sold", exports().post(post).done())
}

/// The buyer, and the thread the question goes to.
struct Named {
    id: Uuid,
    thread: String,
}

struct Selling {
    facts: SaleFacts,
    price: f64,
    currency: String,
    title: String,
    listing_type: String,
    seller_id: String,
    category: String,
    owner: Option<Uuid>,
    seller_name: String,
}

impl FromRow<'_, PgRow> for Selling {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            facts: SaleFactsRow::from_row(row)?.0,
            price: float15(row.try_get("price")?),
            currency: row.try_get("currency")?,
            title: row.try_get("title")?,
            listing_type: row.try_get("listingType")?,
            seller_id: row.try_get("sellerId")?,
            category: row.try_get("slug")?,
            owner: row.try_get("ownerId")?,
            seller_name: row.try_get("name")?,
        })
    }
}

/// One row by its id, the caller's own listing: no scope of the edition.
async fn read(db: &Db, id: &str) -> Result<Option<Selling>, sqlx::Error> {
    QueryBuilder::<Postgres>::new("SELECT ")
        .push(SALE_FACTS_COLUMNS)
        .push(
            r#", l.price, l.currency, l.title, l."listingType", l."sellerId", c.slug, s."ownerId", s.name FROM "Listing" l
 JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = "#,
        )
        .push_bind(id)
        .build_query_as()
        .fetch_optional(db)
        .await
}

/// `/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i`
fn uuid_of(text: &str) -> Option<Uuid> {
    Uuid::parse_str(text).ok().filter(|_| text.len() == 36)
}

async fn sold(asked: &Asked, request: Request) -> Result<Response, Failure> {
    let owner = asked.owner().await?;
    let body = or_nothing(read_json_within(request, BODY_CAP).await)?;
    let (cx, id) = (&asked.cx, asked.id.as_str());
    let db = &cx.db;
    let bad = |code: &str| Ok(error_text(StatusCode::BAD_REQUEST, code));

    let text = |name: &str| body.get(name).and_then(Value::as_str);
    let external = text("channel") == Some("external");
    let platform = text("platform").filter(|_| external);
    let platform = platform.map(|platform| utf16_truncate(trim(platform), MAX_PLATFORM_LEN));
    let platform = platform.filter(|platform| !platform.is_empty());
    if platform.as_ref().is_some_and(|text| text.contains('\0')) {
        return bad("invalid_body");
    }
    let spelled = text("buyerProfileId").filter(|buyer| !external && !buyer.is_empty());
    let buyer = match spelled {
        None => None,
        Some(spelled) => {
            let Some(buyer) = uuid_of(spelled) else {
                return bad("invalid_buyer");
            };
            let me = owner.profile_id;
            // ⛔ Only who wrote to this seller about this listing. A block between the two, or a teacher named by a store's reviewer,
            // gets the same answer: neither is told.
            let thread = buyer_thread_for(db, &owner.seller_id, me, id, buyer).await?;
            let Some(thread) = thread else {
                return bad("buyer_not_in_conversations");
            };
            if is_blocked_between(cx, Some(me), Some(buyer)).await?
                || review_seat_meets_teacher(db, me, Some(buyer), SeatOpts::default()).await?
            {
                return bad("buyer_not_in_conversations");
            }
            Some(Named { id: buyer, thread })
        }
    };
    let channel = match (external, &buyer) {
        (true, _) => Some("external"),
        (false, Some(_)) => Some("eno"),
        (false, None) => None,
    };

    for _ in 0..MAX_ATTEMPTS {
        let row = read(db, id).await?.filter(|r| r.facts.status != "removed");
        let Some(row) = row else {
            return Ok(error_text(StatusCode::NOT_FOUND, "not_found"));
        };
        let facts = &row.facts;
        // A figure nobody can mean counts as "did not say": it must not cost the seller the sale.
        let sale_price = match normalize_sale_price(body.get("salePrice"), Some(row.price)) {
            PriceInput::Price(price) => Some(price),
            PriceInput::NotSaid | PriceInput::Invalid => None,
        };
        // One spelling for a person: an id in capitals does not get round their "no".
        let named = buyer.as_ref().map(|buyer| buyer.id.to_string());
        let decision = validate_mark_sold(
            &MarkSoldInput {
                channel: channel.map(str::to_owned),
                buyer_profile_id: named.clone(),
                platform: platform.clone(),
                sale_price,
            },
            &MarkSoldContext {
                actor_profile_id: Some(owner.profile_id.to_string()),
                seller_profile_id: row.owner.map(|owner| owner.to_string()),
                compliance_status: facts.compliance_status.clone(),
                asking_price: Some(row.price),
                conversation_buyer_profile_ids: named.clone().into_iter().collect(),
                facts: facts.clone(),
                now: DbTime::now(),
            },
        );
        let patch = match decision {
            Ok(patch) => patch,
            Err(reason) => return Ok(refusal(reason)),
        };
        // Is there anything to ask this buyer? If not, the sale still names them, and the columns of the question stay as they were.
        let (kind, slug) = (Some(&*row.listing_type), Some(&*row.category));
        let asks =
            buyer.is_some() && asks_buyer_about(asked.scope()?, &row.seller_id, kind, slug).await;
        let asks_now = asks && mark_sold_asks(&patch, facts.sale_buyer_history.as_deref());
        let kept = buyer.is_some() && !asks;
        let sale = SalePatch {
            sale_price: patch.sale_price,
            sale_confirmed_at: patch.sale_confirmed_at,
            sale_declined_at: patch.sale_declined_at,
            sale_buyer_history: if kept {
                facts.sale_buyer_history.clone()
            } else {
                patch.sale_buyer_history
            },
            sale_confirm_prompted_at: if kept {
                facts.sale_confirm_prompted_at
            } else {
                patch.sale_confirm_prompted_at
            },
        };
        let meta = SoldMeta {
            channel: channel.map(str::to_owned),
            buyer_profile_id: named,
            platform: platform.clone(),
            sale: Some(sale),
            expect: Some(facts.clone()),
        };
        match set_status(cx, id, "sold", Some(meta), None).await? {
            Ok(_) => {}
            // The row changed since it was read, or is gone: the next read tells which.
            Err(refused) if refused.code == 404 => continue,
            Err(refused) => return Ok(error_text(status_of(refused.code), refused.error)),
        }
        // The question has moved away from an earlier buyer.
        let before = facts.sold_to_profile_id.as_deref();
        if before != patch.sold_to_profile_id.as_deref()
            && let Some(before) = before.and_then(uuid_of)
        {
            withdraw_sale_question(db, before, id).await;
        }
        let ask = buyer.as_ref().filter(|_| asks_now).map(|buyer| SaleAsk {
            buyer_profile_id: buyer.id,
            listing_id: id.to_owned(),
            conversation_id: buyer.thread.clone(),
            seller_name: row.seller_name,
            listing_title: row.title,
            price: patch.sale_price,
            currency: row.currency,
        });
        let told = match ask {
            Some(ask) => notify_sale_question(db, push(cx.clone()), ask).await,
            None => false,
        };
        // What happened: the question itself stands in either case, and the thread shows it.
        return Ok(Json(json!({ "ok": true, "asked": told })).into_response());
    }
    Ok(error_text(StatusCode::CONFLICT, "not_actionable"))
}

/// `sendPushToProfile`, as [`notify_sale_question`] takes it.
fn push(cx: Cx) -> impl FnOnce(Uuid, PushPayload) -> futures_util::future::BoxFuture<'static, ()> {
    move |to, payload| {
        Box::pin(async move {
            let input = PushInput {
                title: PushText::Plain(payload.title),
                body: payload.body.map(PushText::Plain),
                url: payload.url,
                tag: payload.tag,
                badge: payload.badge,
                silent: payload.silent,
                ring: payload.ring,
            };
            let sent = send_push_to_profile(&cx, to, input, &PushDelivery::default()).await;
            if let Err(error) = sent {
                tracing::error!(%error, op = "sale-loop.push");
            }
        })
    }
}

fn refusal(reason: DenyReason) -> Response {
    let (status, code) = match reason {
        DenyReason::BuyerNotInConversations | DenyReason::BuyerIsSeller => {
            (StatusCode::BAD_REQUEST, reason.as_str())
        }
        DenyReason::BuyerDeclined
        | DenyReason::AlreadyConfirmed
        | DenyReason::AskBudgetExhausted
        | DenyReason::ListingUnavailable => (StatusCode::CONFLICT, reason.as_str()),
        DenyReason::NotSeller => (StatusCode::FORBIDDEN, "forbidden"),
        _ => (StatusCode::BAD_REQUEST, "invalid_buyer"),
    };
    error_text(status, code)
}
