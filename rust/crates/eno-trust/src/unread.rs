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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde_json::{Value, json};

    use super::*;

    /// `SHARED_LIB_63_DB="$(fleetdb shared-lib-63)"`: a throwaway database with the site's tables, which are emptied.
    async fn database() -> (Db, PgConnection) {
        let url = std::env::var("SHARED_LIB_63_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        (
            Db::open(&config).unwrap(),
            PgConnection::connect(&url).await.unwrap(),
        )
    }

    /// The rows `oracle/db.ts` wrote.
    async fn seed(admin: &mut PgConnection, case: &Value) {
        let mut sql = r#"SET session_replication_role = replica; TRUNCATE "Profile","Seller","Listing","Conversation","Notification","ForumUserBlock","Category",kv_store CASCADE"#.to_owned();
        for statement in case["sql"].as_array().unwrap() {
            sql.push(';');
            sql.push_str(statement.as_str().unwrap());
        }
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(admin)
            .await
            .unwrap();
    }

    fn cases(kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_63_FULL")
            .map(|dir| std::fs::read_to_string(format!("{dir}/db.jsonl")).unwrap());
        full.unwrap_or_else(|_| kept.to_owned())
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn answers(cx: &Cx, me: Uuid, desk: bool) -> Value {
        let badge = badge_count_for(cx, me).await;
        let totals = unread_totals(cx, None, me, desk).await;
        match conversation_unread(cx, None, me, desk).await {
            Ok(conversations) => json!([conversations, totals.unwrap(), badge]),
            // An owner of the allow-list has no shop: the edition's scope refuses.
            Err(UnreadError::Scope(_)) if totals.is_err() && badge.is_none() => json!("error"),
            Err(error) => json!(error.to_string()),
        }
    }

    /// Deletes to the millisecond, blocks, staff, an allow-list of shops, the desk's own threads, and tables that are away.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn as_typescript_on_equal_rows() {
        let (db, mut admin) = database().await;
        let (mut n, mut broken) = (0, 0);
        for case in cases(include_str!("../tests/fixtures/shared-lib-63-db.jsonl")) {
            let env = case["env"].as_object().into_iter().flatten();
            let env = env.map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()));
            let cx = Cx {
                db: db.clone(),
                fetch: Fetch::public().unwrap(),
                bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
                storage: None,
                config: Arc::new(Config::new(env)),
            };
            if case["kind"] == "broken" {
                seed(&mut admin, &case).await;
                let table = case["table"].as_str().unwrap();
                let away = format!(r#"ALTER TABLE "{table}" RENAME TO away"#);
                sqlx::raw_sql(AssertSqlSafe(away))
                    .execute(&mut admin)
                    .await
                    .unwrap();
                let me = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
                let totals = unread_totals(&cx, None, me, false).await;
                let badge = badge_count_for(&cx, me).await;
                let back = format!(r#"ALTER TABLE away RENAME TO "{table}""#);
                sqlx::raw_sql(AssertSqlSafe(back))
                    .execute(&mut admin)
                    .await
                    .unwrap();
                let totals = totals.map_or(json!("error"), |totals| json!(totals));
                assert_eq!(json!([totals, badge]), case["out"], "{case}");
                broken += 1;
            }
            if case["kind"] != "unread" {
                continue;
            }
            seed(&mut admin, &case).await;
            for call in case["calls"].as_array().unwrap() {
                let me = Uuid::parse_str(call[0]["me"].as_str().unwrap()).unwrap();
                let got = answers(&cx, me, call[0]["desk"] == true).await;
                assert_eq!(got, call[1], "{} {} {}", call[0], case["env"], case["sql"]);
                n += 1;
            }
        }
        assert!(n >= 40 && broken > 3, "{n} {broken}");
    }

    #[tokio::test]
    async fn no_database_no_badge() {
        let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        let settings = [("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
        let cx = Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(
                settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
            )),
        };
        let badge = badge_count_for(&cx, Uuid::nil());
        let badge = tokio::time::timeout(Duration::from_secs(60), badge).await;
        assert_eq!(badge.unwrap(), None);
    }
}
