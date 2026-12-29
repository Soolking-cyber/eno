//! `src/app/api/listings/[id]/buyers/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! Whom the seller may name as the buyer: everybody who wrote to the shop, or with `?scope=listing` who wrote about this listing, by the
//! rule `POST /sold` checks too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::utils::mask_email_handle;
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime};
use eno_guard::{Json, bare_500, error_text, exports};
use eno_trust::user_blocks::{blocking_on, is_blocked_between};
use futures_util::future::try_join_all;
use js_compat::url::Query;
use serde::Serialize;
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

use super::id_status::{Asked, Door, Failure, one_listing};
use crate::sale_loop::{
    SALE_FACTS_COLUMNS, SaleFactsRow, asks_buyer_about, declined_buyer_ids, nobody_ever_messaged,
    offer_thread_ids_for, push_listing_threads,
};

const SHOWN: i64 = 50;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            let query = Query::parse(request.uri().query().unwrap_or_default());
            buyers(&asked, query.get("scope") == Some("listing")).await
        })
        .await
    };
    Router::new().route("/api/listings/{id}/buyers", exports().get(get).done())
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Thread {
    id: String,
    buyer_profile_id: Uuid,
    last_message_at: DbTime,
    display_name: Option<String>,
    email: Option<String>,
    avatar_url: Option<String>,
    avatar_color: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Buyer {
    conversation_id: String,
    profile_id: Uuid,
    name: Option<String>,
    avatar_url: Option<String>,
    avatar_color: Option<String>,
    last_message_at: String,
}

impl From<Thread> for Buyer {
    fn from(thread: Thread) -> Self {
        let name = thread.display_name.filter(|name| !name.is_empty());
        Self {
            conversation_id: thread.id,
            profile_id: thread.buyer_profile_id,
            name: name.or_else(|| mask_email_handle(thread.email.as_deref())),
            avatar_url: thread.avatar_url,
            avatar_color: thread.avatar_color,
            last_message_at: thread.last_message_at.to_string(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    buyers: Vec<Buyer>,
    /// These two only for one listing.
    #[serde(skip_serializing_if = "Option::is_none")]
    nobody_messaged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asks_buyer: Option<bool>,
}

async fn buyers(asked: &Asked, listing_only: bool) -> Result<Response, Failure> {
    let owner = asked.owner().await?;
    let (cx, id) = (&asked.cx, &asked.id);
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT c.id, c."buyerProfileId", c."lastMessageAt", p."displayName", p.email, p."avatarUrl", p."avatarColor"
 FROM "Conversation" c LEFT JOIN "Profile" p ON p.id = c."buyerProfileId" WHERE "#,
    );
    if listing_only {
        let offers = offer_thread_ids_for(&cx.db, owner.profile_id, id).await?;
        push_listing_threads(&mut q, &owner.seller_id, id, &offers);
    } else {
        q.push(r#"c."sellerId" = "#).push_bind(&owner.seller_id);
    }
    q.push(r#" ORDER BY c."lastMessageAt" DESC, c.id LIMIT "#)
        .push_bind(SHOWN);
    let mut threads: Vec<Thread> = q.build_query_as().fetch_all(&cx.db).await?;
    // Somebody left out below wrote all the same.
    let nobody_here = threads.is_empty();
    let blocked = blocked_buyers(cx, owner.profile_id, &threads).await?;
    threads.retain(|thread| !blocked.contains(&thread.buyer_profile_id));
    let mut answer = Answer {
        buyers: Vec::new(),
        nobody_messaged: None,
        asks_buyer: None,
    };
    if listing_only {
        // One row by its id, the caller's own listing: no scope of the edition.
        let row = QueryBuilder::<Postgres>::new("SELECT ")
            .push(SALE_FACTS_COLUMNS)
            .push(
                r#", l."createdAt", l."listingType", c.slug FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = "#,
            )
            .push_bind(id)
            .build()
            .fetch_optional(&cx.db)
            .await?;
        let Some(row) = row else {
            return Ok(error_text(StatusCode::NOT_FOUND, "not_found"));
        };
        let listing = About::from_row(&row)?;
        let declined = declined_buyer_ids(&listing.facts.0);
        threads.retain(|thread| !declined.contains(&thread.buyer_profile_id.to_string()));
        let created = listing.created_at;
        answer.nobody_messaged =
            Some(nobody_here && nobody_ever_messaged(&cx.db, &owner.seller_id, created).await?);
        let (kind, slug) = (Some(&*listing.listing_type), Some(&*listing.category));
        answer.asks_buyer =
            Some(asks_buyer_about(asked.scope()?, &owner.seller_id, kind, slug).await);
    }
    answer.buyers = threads.into_iter().map(Buyer::from).collect();
    Ok(Json(answer).into_response())
}

struct About {
    facts: SaleFactsRow,
    created_at: DbTime,
    listing_type: String,
    category: String,
}

impl FromRow<'_, PgRow> for About {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            facts: SaleFactsRow::from_row(row)?,
            created_at: row.try_get("createdAt")?,
            listing_type: row.try_get("listingType")?,
            category: row.try_get("slug")?,
        })
    }
}

/// The buyers with a block between them and this seller, either way, which `POST /sold` refuses. One read for the whole list;
/// `is_blocked_between` has the last word on each hit.
async fn blocked_buyers(cx: &Cx, me: Uuid, threads: &[Thread]) -> Result<HashSet<Uuid>, DbError> {
    if !blocking_on(&cx.config) || threads.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: BTreeSet<Uuid> = threads.iter().map(|t| t.buyer_profile_id).collect();
    let hits: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT "blockedProfileId" FROM "ForumUserBlock" WHERE "blockerProfileId" = $1 AND "blockedProfileId" = ANY($2)
 UNION SELECT "blockerProfileId" FROM "ForumUserBlock" WHERE "blockedProfileId" = $1 AND "blockerProfileId" = ANY($2)"#,
    )
    .bind(me)
    .bind(ids.into_iter().collect::<Vec<_>>())
    .fetch_all(&cx.db)
    .await?;
    let mut blocked = HashSet::new();
    // Four at once: a request does not take the whole pool.
    for some in hits.chunks(4) {
        let real = some
            .iter()
            .map(|b| is_blocked_between(cx, Some(me), Some(*b)));
        let real = try_join_all(real).await?;
        blocked.extend(
            some.iter()
                .zip(real)
                .filter(|(_, real)| *real)
                .map(|(b, _)| *b),
        );
    }
    Ok(blocked)
}
