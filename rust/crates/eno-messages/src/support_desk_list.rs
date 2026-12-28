//! `src/lib/support-desk-list.ts`; unit `gap-lib#3`, note `gap-lib-3.md`.
//!
//! Which support threads the desk lists. "Message support" opens a thread on the tap, before a word is typed, so most of them are empty;
//! an empty thread is in neither list and still opens by its link.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::DbError;

pub const DESK_LIST_MAX: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskList {
    /// The customer wrote (a message they removed later counts), and there is something to read or an unread mark.
    Inbox,
    /// We wrote, they have not. It moves to the inbox by itself when they answer.
    Sent,
}

/// `deskThreadIds`: the ids of the newest [`DESK_LIST_MAX`] threads of a list. Whether the caller may see them is the caller's question.
///
/// # Errors
/// Those of the database.
pub async fn desk_thread_ids(
    db: &Db,
    seller_id: &str,
    list: DeskList,
) -> Result<Vec<String>, DbError> {
    // TypeScript orders by the time alone; the id makes a tie at the limit come out alike each time (decision 5).
    let ids = sqlx::query_scalar(
        r#"SELECT c.id FROM "Conversation" c
            WHERE c."sellerId" = $1
              AND (c."sellerUnread" > 0
                   OR EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id AND m."deletedAt" IS NULL))
              AND EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id)
              AND EXISTS (SELECT 1 FROM "Message" m
                           WHERE m."conversationId" = c.id AND m."senderProfileId" = c."buyerProfileId") = $2
            ORDER BY c."lastMessageAt" DESC, c.id ASC
            LIMIT $3"#,
    )
    .bind(seller_id)
    .bind(list == DeskList::Inbox)
    .bind(DESK_LIST_MAX)
    .fetch_all(db)
    .await?;
    Ok(ids)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::Value;
    use sqlx::{Connection, PgConnection};

    /// Recorded by `oracle/db.ts`. The first line holds the statements that make the rows, each other line the threads (seller, buyer,
    /// unread, minutes, messages) and the numbers of those that TypeScript listed, in its order.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn lists_as_typescript_on_the_same_rows() {
        let url = std::env::var("GAP_LIB_3_DB").unwrap();
        assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let mut sql = PgConnection::connect(&url).await.unwrap();
        let recorded = include_str!("../tests/fixtures/gap-lib-3-desk.jsonl");
        let mut lines = recorded
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap());
        let head = lines.next().unwrap();
        let mut full = 0;
        for case in lines {
            for statement in head.as_array().unwrap() {
                let text = statement.as_str().unwrap();
                let query = sqlx::query(sqlx::AssertSqlSafe(text.to_owned()));
                let query = if text.contains("$1") {
                    query.bind(case["threads"].to_string())
                } else {
                    query
                };
                query.execute(&mut sql).await.unwrap();
            }
            for (seller, inbox, sent) in [("desk", 0, 1), ("other", 2, 3), ("nobody", 4, 5)] {
                for (list, at) in [(DeskList::Inbox, inbox), (DeskList::Sent, sent)] {
                    let ours = desk_thread_ids(&db, seller, list).await.unwrap();
                    full += usize::from(ours.len() == 300);
                    let theirs = case["out"][at].as_array().unwrap();
                    let theirs: Vec<String> = theirs.iter().map(|n| format!("c{n}")).collect();
                    assert_eq!(ours, theirs, "{seller} {list:?}");
                }
            }
            // Equal times: by id.
            let before = desk_thread_ids(&db, "desk", DeskList::Sent).await.unwrap();
            sqlx::query(r#"UPDATE "Conversation" SET "lastMessageAt" = '2026-01-01'"#)
                .execute(&mut sql)
                .await
                .unwrap();
            let tied = desk_thread_ids(&db, "desk", DeskList::Sent).await.unwrap();
            assert!(tied.is_sorted() && tied.len() == before.len());
        }
        assert!(full >= 2, "{full}");

        // The page fails with the database, as in TypeScript.
        let away = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
        let away = Db::open(&away).unwrap();
        assert!(
            desk_thread_ids(&away, "desk", DeskList::Sent)
                .await
                .is_err()
        );
    }
}
