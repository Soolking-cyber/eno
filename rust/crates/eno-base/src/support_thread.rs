//! `src/lib/support-thread.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! A conversation without a listing: with eno's support, or with a desk behind which a person answers. No `listingId` is what makes it
//! one, for every reader.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, DbErrorKind, DbTime, cuid};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The support desk of eno.vn: a seller without an owner. Its answers come from the admin console.
pub const SUPPORT_SELLER_ID: &str = "eno-support-desk";
/// The desk of the other site, which shares the database. Its threads must never show here.
pub const FOREIGN_SUPPORT_SELLER_ID: &str = "eno-support-desk-forum";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportThread {
    pub id: String,
    /// False also for the one of two taps that came second.
    pub created: bool,
}

/// This person's thread with support, opened without a message if there is none.
///
/// # Errors
/// The database's. No profile with this id is one ([`DbErrorKind::ForeignKeyViolation`]).
pub async fn get_or_create_support_thread(db: &Db, buyer: Uuid) -> Result<SupportThread, DbError> {
    let own = db.clone();
    db.run_to_end(async move {
        let (id, seen) = find_or_create(&own, buyer, SUPPORT_SELLER_ID, None).await?;
        Ok(SupportThread {
            id,
            created: seen.is_none(),
        })
    })
    .await
}

/// The same with a desk that has a person behind it. `seller_profile` is who answers: an older thread is pointed to them on its next use.
///
/// # Errors
/// As [`get_or_create_support_thread`].
pub async fn get_or_create_listingless_thread(
    db: &Db,
    buyer: Uuid,
    seller_id: &str,
    seller_profile: Uuid,
) -> Result<SupportThread, DbError> {
    let (own, seller_id) = (db.clone(), seller_id.to_owned());
    db.run_to_end(async move {
        let (id, seen) = find_or_create(&own, buyer, &seller_id, Some(seller_profile)).await?;
        if seen.is_some_and(|answers| answers != Some(seller_profile)) {
            sqlx::query(
                r#"UPDATE "Conversation" SET "sellerProfileId" = $1
                   WHERE id = $2 AND "buyerProfileId" = $3 AND "sellerId" = $4 AND "listingId" IS NULL"#,
            )
            .bind(seller_profile)
            .bind(&id)
            .bind(buyer)
            .bind(&seller_id)
            .execute(own.one_write())
            .await?;
        }
        Ok(SupportThread {
            id,
            created: seen.is_none(),
        })
    })
    .await
}

/// The id, and who answers in a thread that was there already (`Some(None)`: nobody by name); `None` for a new one.
type Found = (String, Option<Option<Uuid>>);

/// Two taps send two requests. The index `Conversation_support_thread_key` refuses the second thread, and the first is the answer to both.
async fn find_or_create(
    db: &Db,
    buyer: Uuid,
    seller_id: &str,
    seller_profile: Option<Uuid>,
) -> Result<Found, DbError> {
    if let Some(found) = find(db, buyer, seller_id).await? {
        return Ok(found);
    }
    let id = cuid();
    let now = DbTime::now();
    let made = sqlx::query(
        r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $5)"#,
    )
    .bind(&id)
    .bind(buyer)
    .bind(seller_id)
    .bind(seller_profile)
    .bind(now)
    .execute(db.one_write())
    .await
    .map_err(DbError::from);
    match made {
        Ok(_) => Ok((id, None)),
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            find(db, buyer, seller_id).await?.ok_or(error)
        }
        Err(error) => Err(error),
    }
}

async fn find(db: &Db, buyer: Uuid, seller_id: &str) -> Result<Option<Found>, DbError> {
    // The index allows one such row at most.
    let found: Option<(String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT id, "sellerProfileId" FROM "Conversation"
           WHERE "buyerProfileId" = $1 AND "sellerId" = $2 AND "listingId" IS NULL LIMIT 1"#,
    )
    .bind(buyer)
    .bind(seller_id)
    .fetch_optional(db)
    .await?;
    Ok(found.map(|(id, answers)| (id, Some(answers))))
}

#[cfg(test)]
#[path = "support_thread_tests.rs"]
mod tests;
