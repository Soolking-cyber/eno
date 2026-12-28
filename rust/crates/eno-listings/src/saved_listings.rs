//! `src/lib/saved-listings.ts`; unit `area:saved-listings#1`, note `area-saved-listings-1.md`.
//!
//! A signed-in person's saved listings (the table `SavedListing`). Only what the public saved-ids path shows is stored and answered: verified,
//! in a kept status, inside the edition's scope, teacher profiles included. So nothing here confirms that a hidden listing exists. A row whose
//! listing is hidden later stays and is no longer returned.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashSet, sync::Arc};

use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, DbError, DbTime, LockKey};
use eno_trust::user_blocks::is_missing_table;
use sqlx::{Postgres, QueryBuilder};

/// What either function fails with. TypeScript throws both kinds.
#[derive(Clone, Debug)]
pub enum SavedError {
    Scope(ScopeError),
    Db(Arc<DbError>),
}

impl SavedError {
    /// `isMissingTable`, which covers every read in the route's `try`, the scope's too.
    #[must_use]
    pub fn is_missing_table(&self) -> bool {
        match self {
            Self::Db(error) | Self::Scope(ScopeError::Db(error)) => is_missing_table(error),
            Self::Scope(ScopeError::Desk(_)) => false,
        }
    }
}

impl std::fmt::Display for SavedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SavedError {}

impl From<ScopeError> for SavedError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for SavedError {
    fn from(error: DbError) -> Self {
        Self::Db(Arc::new(error))
    }
}

/// The most rows one account holds. Rows of listings hidden since they were saved still count.
pub const SAVED_LISTINGS_CAP: i64 = 5000;

/// The most ids one write may name in `add`, and in `remove`.
pub const SAVED_IDS_PER_WRITE: usize = 200;

/// `lib/listing-ids.ts`: live, or ended through the listing's own life. Anything else is gone.
pub const SAVED_KEEPABLE_STATUSES: [&str; 4] = ["active", "sold", "expired", "stale"];

/// `SAVED_LISTING_ID_RE`: `^[A-Za-z0-9_-]{1,64}$`.
#[must_use]
pub fn is_saved_listing_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedWriteResult {
    Ok,
    LimitReached,
}

#[derive(Clone, Debug)]
pub struct SavedWrite {
    pub result: SavedWriteResult,
    pub not_stored: Vec<String>,
}

/// The sellers a saved listing may and may not have here.
struct Sellers {
    only: Option<Vec<String>>,
    but: Option<Vec<String>>,
}

async fn sellers(scope: &EditionScope) -> Result<Sellers, ScopeError> {
    // Teachers stay in: a recruiter's saved teachers come back.
    let seller = scope.scoped_listing(None, true).await?.seller;
    let (only, but) = seller.map_or((None, None), |s| (s.r#in, s.not_in));
    Ok(Sellers { only, but })
}

/// The account's saved listing ids that are visible here, newest saved first.
///
/// # Errors
/// The scope cannot be resolved, or the database fails.
pub async fn saved_listing_ids(
    db: &Db,
    scope: &EditionScope,
    profile_id: &str,
) -> Result<Vec<String>, SavedError> {
    let sellers = sellers(scope).await?;
    let ids = sqlx::query_scalar::<_, String>(
        r#"SELECT s."listingId" FROM "SavedListing" s JOIN "Listing" l ON l.id = s."listingId"
           WHERE s."profileId" = $1::uuid AND l.verified AND l.status = ANY($2)
             AND ($3::text[] IS NULL OR l."sellerId" = ANY($3))
             AND ($4::text[] IS NULL OR l."sellerId" <> ALL($4))
           ORDER BY s."createdAt" DESC, s."listingId" ASC LIMIT $5"#,
    )
    .bind(profile_id)
    .bind(&SAVED_KEEPABLE_STATUSES[..])
    .bind(sellers.only)
    .bind(sellers.but)
    .bind(SAVED_LISTINGS_CAP)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(ids)
}

/// `[...new Set(ids)]`.
fn distinct(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let first = ids.iter().filter(|id| seen.insert(id.as_str()));
    first.cloned().collect()
}

/// Saves and unsaves for one account, all or nothing. `remove` takes any of the account's rows. `add` stores only what is visible here, the
/// rest comes back in `not_stored`; the last id named is the newest save. One writer per account at a time, and the cap is looked at before
/// anything changes. The read of what is visible stays outside the transaction.
///
/// # Errors
/// The scope cannot be resolved, or the database fails (a listing or the profile deleted between the read and the insert too).
pub async fn write_saved_listings(
    db: &Db,
    scope: &EditionScope,
    profile_id: &str,
    add: &[String],
    remove: &[String],
    now: DbTime,
) -> Result<SavedWrite, SavedError> {
    let wanted = distinct(add);
    let visible: HashSet<String> = if wanted.is_empty() {
        HashSet::new()
    } else {
        let sellers = sellers(scope).await?;
        let rows = sqlx::query_scalar::<_, String>(
            r#"SELECT l.id FROM "Listing" l
               WHERE l.id = ANY($1) AND l.verified AND l.status = ANY($2)
                 AND ($3::text[] IS NULL OR l."sellerId" = ANY($3))
                 AND ($4::text[] IS NULL OR l."sellerId" <> ALL($4))"#,
        )
        .bind(&wanted)
        .bind(&SAVED_KEEPABLE_STATUSES[..])
        .bind(sellers.only)
        .bind(sellers.but)
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
        rows.into_iter().collect()
    };
    let (storable, not_stored): (Vec<String>, Vec<String>) =
        wanted.into_iter().partition(|id| visible.contains(id));
    // An id both added and removed stays.
    let mut leaving = distinct(remove);
    leaving.retain(|id| !storable.contains(id));
    let profile = profile_id.to_owned();
    let result = db
        .transaction(move |tx| {
            Box::pin(async move {
                tx.lock(&LockKey::text(format!("saved-listings:{profile}")))
                    .await?;
                if !storable.is_empty() {
                    let (held, already, gone) = sqlx::query_as::<_, (i64, i64, i64)>(
                        r#"SELECT count(*), count(*) FILTER (WHERE "listingId" = ANY($2)),
                                  count(*) FILTER (WHERE "listingId" = ANY($3))
                           FROM "SavedListing" WHERE "profileId" = $1::uuid"#,
                    )
                    .bind(&profile)
                    .bind(&storable)
                    .bind(&leaving)
                    .fetch_one(&mut **tx)
                    .await?;
                    let new = i64::try_from(storable.len()).unwrap_or(i64::MAX);
                    if held - gone + (new - already) > SAVED_LISTINGS_CAP {
                        return Ok::<_, DbError>(SavedWrite {
                            result: SavedWriteResult::LimitReached,
                            not_stored,
                        });
                    }
                }
                if !leaving.is_empty() {
                    sqlx::query(
                        r#"DELETE FROM "SavedListing" WHERE "profileId" = $1::uuid AND "listingId" = ANY($2)"#,
                    )
                    .bind(&profile)
                    .bind(&leaving)
                    .execute(&mut **tx)
                    .await?;
                }
                if !storable.is_empty() {
                    let mut insert = QueryBuilder::<Postgres>::new(
                        r#"INSERT INTO "SavedListing" ("profileId", "listingId", "createdAt") "#,
                    );
                    let mut back = i64::try_from(storable.len()).unwrap_or(0);
                    insert.push_values(storable, |mut row, id| {
                        back -= 1;
                        let at = DbTime::from_millis(now.millis() - back).unwrap_or(now);
                        row.push_bind(profile.clone())
                            .push_unseparated("::uuid")
                            .push_bind(id)
                            .push_bind(at);
                    });
                    insert.push(" ON CONFLICT DO NOTHING");
                    insert.build().execute(&mut **tx).await?;
                }
                Ok(SavedWrite {
                    result: SavedWriteResult::Ok,
                    not_stored,
                })
            })
        })
        .await?;
    Ok(result)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_what_typescript_takes() {
        let cases = include_str!("../tests/fixtures/saved-listings-ids.jsonl");
        assert!(cases.lines().count() > 100);
        for line in cases.lines() {
            let (id, ok): (String, bool) = serde_json::from_str(line).unwrap();
            assert_eq!(is_saved_listing_id(&id), ok, "{line}");
        }
    }

    #[test]
    fn a_name_counts_once_in_its_first_place() {
        let ids = ["b", "a", "b", "c", "a"].map(str::to_owned);
        assert_eq!(distinct(&ids), ["b", "a", "c"]);
    }
}
