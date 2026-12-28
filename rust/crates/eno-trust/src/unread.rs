//! `src/lib/unread.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
//!
//! The number on the bell and on the app's icon.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::notification_scope::hidden_notification_types;
use eno_base::support_thread::SUPPORT_SELLER_ID;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{RequestMemo, ScopeError, SellerFilter};
use eno_db::DbError;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use serde::Serialize;
use uuid::Uuid;

use crate::compliance_identity_holds::edition_scope;
use crate::user_blocks::blocked_conversation_ids;

const LIVE_FOR_BUYER_SQL: &str =
    r#"("buyerDeletedAt" IS NULL OR "lastMessageAt" > "buyerDeletedAt")"#;
/// `liveForSeller()`: a thread the seller deleted counts again once somebody writes in it.
pub const LIVE_FOR_SELLER_SQL: &str =
    r#"("sellerDeletedAt" IS NULL OR "lastMessageAt" > "sellerDeletedAt")"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UnreadTotals {
    pub notifications: i64,
    pub conversations: i64,
    pub total: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum UnreadError {
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Other(#[from] Error),
}

impl From<sqlx::Error> for UnreadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

type Query = QueryBuilder<Postgres>;

fn push_scope(q: &mut Query, scope: &SellerFilter, blocked: &[String]) {
    if let Some(ids) = &scope.r#in {
        q.push(r#" AND "sellerId" = ANY("#).push_bind(ids.clone());
        q.push(")");
    }
    if let Some(ids) = &scope.not_in {
        q.push(r#" AND "sellerId" <> ALL("#).push_bind(ids.clone());
        q.push(")");
    }
    if !blocked.is_empty() {
        q.push(" AND id <> ALL(").push_bind(blocked.to_vec());
        q.push(")");
    }
}

/// Messages waiting for `me` as a buyer and as a seller, without those of blocked people and of shops this site does not show; for the
/// people at the support desk its threads too.
pub async fn conversation_unread(
    ctx: &Cx,
    memo: Option<&RequestMemo>,
    me: Uuid,
    include_support_desk: bool,
) -> Result<i64, UnreadError> {
    let scope = edition_scope(ctx)?.seller_scope(memo).await?;
    let scope = scope.unwrap_or(SellerFilter {
        r#in: None,
        not_in: None,
    });
    let blocked = blocked_conversation_ids(ctx, me).await?;
    let mut q = Query::new(
        r#"SELECT (coalesce((SELECT sum("buyerUnread") FROM "Conversation" WHERE "buyerProfileId" = "#,
    );
    q.push_bind(me);
    push_scope(&mut q, &scope, &blocked);
    q.push(" AND ").push(LIVE_FOR_BUYER_SQL);
    q.push(r#"), 0) + coalesce((SELECT sum("sellerUnread") FROM "Conversation" WHERE "sellerProfileId" = "#);
    q.push_bind(me);
    q.push(r#" AND "sellerId" <> "#)
        .push_bind(SUPPORT_SELLER_ID);
    push_scope(&mut q, &scope, &blocked);
    q.push(" AND ").push(LIVE_FOR_SELLER_SQL).push("), 0)");
    if include_support_desk {
        q.push(
            r#" + coalesce((SELECT sum("sellerUnread") FROM "Conversation" WHERE "sellerId" = "#,
        );
        q.push_bind(SUPPORT_SELLER_ID);
        q.push(" AND ").push(LIVE_FOR_SELLER_SQL).push("), 0)");
    }
    q.push(")::bigint");
    Ok(q.build_query_scalar().fetch_one(&ctx.db).await?)
}

pub async fn unread_totals(
    ctx: &Cx,
    memo: Option<&RequestMemo>,
    me: Uuid,
    include_support_desk: bool,
) -> Result<UnreadTotals, UnreadError> {
    let hidden = hidden_notification_types(true).map(str::to_owned).to_vec();
    let notifications = async {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*) FROM "Notification" WHERE "recipientId" = $1 AND type <> ALL($2) AND NOT read"#,
        )
        .bind(me)
        .bind(hidden)
        .fetch_one(&ctx.db)
        .await
        .map_err(UnreadError::from)
    };
    let (notifications, conversations) = tokio::try_join!(
        notifications,
        conversation_unread(ctx, memo, me, include_support_desk)
    )?;
    Ok(UnreadTotals {
        notifications,
        conversations,
        total: notifications + conversations,
    })
}

/// For the icon of the app: none when it cannot be counted, and the icon keeps its number.
pub async fn badge_count_for(ctx: &Cx, me: Uuid) -> Option<i64> {
    unread_totals(ctx, None, me, false)
        .await
        .ok()
        .map(|totals| totals.total)
}
