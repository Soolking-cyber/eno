//! `src/lib/partner-inbox.ts`; unit `shared:lib#37`, note `shared-lib-37.md`.
//!
//! How many chats wait unread at each partner shop, for eno's team. ⛔ Numbers only: no text, no customer, no thread id and no time leaves
//! this module. The list of shops is `contract/partner-shops.json`, exported from the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use eno_base::eno_run_partners::{eno_run_partner_sql, is_eno_run_partner};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_trust::{unread::LIVE_FOR_SELLER_SQL, user_blocks::blocked_conversation_ids};
use serde::{Deserialize, Serialize};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

pub const ENO_OWN_STORE: &str = "eno-trading";

fn read_handles() -> serde_json::Result<Vec<String>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Shops {
        inbox_handles: Vec<String>,
    }
    serde_json::from_str::<Shops>(include_str!("../../../contract/partner-shops.json"))
        .map(|shops| shops.inbox_handles)
}

/// `PARTNER_INBOX_HANDLES`, in the owner's order. The file is compiled in and a test reads it, so the empty list is never used.
pub static PARTNER_INBOX_HANDLES: LazyLock<Vec<String>> = LazyLock::new(|| {
    read_handles().unwrap_or_else(|error| {
        tracing::error!(%error, "partner-shops.json: inbox handles");
        Vec::new()
    })
});

/// A shop on the list. No `Debug`: it names the account of a person.
#[derive(Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct InboxSeller {
    pub id: String,
    pub name: String,
    pub owner_id: Option<String>,
    pub official_partner: bool,
    pub handle: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerInboxShop {
    pub seller_id: String,
    pub name: String,
    pub handle: String,
    /// Conversations with at least one message the shop has not read.
    pub unread_chats: i64,
    pub unread_messages: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerInbox {
    pub shops: Vec<PartnerInboxShop>,
    pub unread_chats: i64,
    pub unread_messages: i64,
}

/// Whether eno's team answers for this shop: a listed handle of an official partner, eno's own store, or a shop eno runs. A handle can be
/// given up and taken by somebody else, so for a partner it never counts without the flag. No shop at all: the caller says no.
#[must_use]
pub fn is_partner_inbox_seller(
    id: &str,
    owner_id: Option<&str>,
    official_partner: bool,
    handle: Option<&str>,
) -> bool {
    let listed = handle.is_some_and(|handle| {
        (official_partner || handle == ENO_OWN_STORE)
            && PARTNER_INBOX_HANDLES.iter().any(|known| known == handle)
    });
    listed || is_eno_run_partner(Some(id), owner_id, Some(official_partner))
}

/// The shops of the list as they stand, by id (the TypeScript names no order).
///
/// # Errors
/// Those of the database.
pub async fn partner_inbox_sellers(db: &Db) -> Result<Vec<InboxSeller>, DbError> {
    let sql = format!(
        r#"SELECT s.id, s.name, s."ownerId"::text AS owner_id, s."officialPartner" AS official_partner, h.handle
           FROM "Seller" s LEFT JOIN "Handle" h ON h."sellerId" = s.id
           WHERE h.handle = ANY($1::text[]) OR {}
           ORDER BY s.id"#,
        eno_run_partner_sql("s.")
    );
    let mut sellers: Vec<InboxSeller> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(PARTNER_INBOX_HANDLES.as_slice())
        .fetch_all(db)
        .await?;
    sellers.retain(|s| {
        let (owner, handle) = (s.owner_id.as_deref(), s.handle.as_deref());
        is_partner_inbox_seller(&s.id, owner, s.official_partner, handle)
    });
    Ok(sellers)
}

/// `partnerInboxCounts`
///
/// # Errors
/// Those of the database: never a count with a shop missing.
pub async fn partner_inbox_counts(ctx: &Cx) -> Result<PartnerInbox, DbError> {
    let sellers = partner_inbox_sellers(&ctx.db).await?;
    // Threads with people the owner blocked, which the shop's own inbox does not show either.
    let (mut shops, mut hidden) = (Vec::new(), Vec::new());
    for seller in &sellers {
        if let Some(owner) = &seller.owner_id {
            let owner = Uuid::parse_str(owner)
                .map_err(|error| DbError::from(sqlx::Error::Decode(error.into())))?;
            for id in blocked_conversation_ids(ctx, owner).await? {
                shops.push(seller.id.clone());
                hidden.push(id);
            }
        }
    }
    count(&ctx.db, sellers, &shops, &hidden).await
}

/// `hidden[i]` is a thread that `shops[i]` does not see.
async fn count(
    db: &Db,
    sellers: Vec<InboxSeller>,
    shops: &[String],
    hidden: &[String],
) -> Result<PartnerInbox, DbError> {
    if sellers.is_empty() {
        return Ok(sum(Vec::new()));
    }
    let sql = format!(
        r#"SELECT "sellerId", count(*), sum("sellerUnread") FROM "Conversation"
           WHERE "sellerId" = ANY($1::text[]) AND "sellerUnread" > 0 AND {LIVE_FOR_SELLER_SQL}
             AND ("sellerId", id) NOT IN (SELECT * FROM unnest($2::text[], $3::text[]))
           GROUP BY "sellerId""#
    );
    let ids: Vec<&str> = sellers.iter().map(|s| s.id.as_str()).collect();
    let counted: Vec<(String, i64, i64)> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(ids)
        .bind(shops)
        .bind(hidden)
        .fetch_all(db)
        .await?;
    let counted: HashMap<String, (i64, i64)> = counted
        .into_iter()
        .map(|(id, chats, messages)| (id, (chats, messages)))
        .collect();
    let shops = sellers.into_iter().map(|s| {
        let (unread_chats, unread_messages) = counted.get(&s.id).copied().unwrap_or_default();
        PartnerInboxShop {
            seller_id: s.id,
            name: s.name,
            handle: s.handle.unwrap_or_default(),
            unread_chats,
            unread_messages,
        }
    });
    Ok(sum(shops.collect()))
}

/// In the order of the list, the shops without a listed handle after it.
fn sum(mut shops: Vec<PartnerInboxShop>) -> PartnerInbox {
    let handles = &PARTNER_INBOX_HANDLES;
    shops.sort_by_key(|s| {
        handles
            .iter()
            .position(|h| *h == s.handle)
            .unwrap_or(handles.len())
    });
    PartnerInbox {
        unread_chats: shops.iter().map(|s| s.unread_chats).sum(),
        unread_messages: shops.iter().map(|s| s.unread_messages).sum(),
        shops,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "partner_inbox_tests.rs"]
mod tests;
