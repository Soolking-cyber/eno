use sqlx::PgConnection;

use crate::{DbError, tx::Tx};

/// A transaction-long advisory lock shared with the TypeScript app.
///
/// Two hashes are in use and they never meet: the same words under the other hash are another lock. Postgres
/// computes both, from the exact text TypeScript sends, so nothing is hashed here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockKey {
    /// `pg_advisory_xact_lock(hashtext(key))`: teachers, ads, messages, trust, the audit chain.
    Text(String),
    /// `pg_advisory_xact_lock(hashtextextended(key, 0))`: classroom, calls, reviews in chat.
    Extended(String),
}

impl LockKey {
    pub fn text(key: impl Into<String>) -> Self {
        Self::Text(key.into())
    }

    pub fn extended(key: impl Into<String>) -> Self {
        Self::Extended(key.into())
    }
}

impl Tx<'_> {
    /// Waits for the lock and holds it until the transaction ends. Takes `Tx`, not a connection: outside a
    /// transaction the lock would be gone as soon as the statement returned.
    ///
    /// Several locks: take them in the order the TypeScript twin does, or the two apps can deadlock.
    pub async fn lock(&mut self, key: &LockKey) -> Result<(), DbError> {
        let conn: &mut PgConnection = self;
        match key {
            LockKey::Text(key) => {
                sqlx::query!("SELECT pg_advisory_xact_lock(hashtext($1))", key)
                    .execute(conn)
                    .await?
            }
            LockKey::Extended(key) => {
                sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", key)
                    .execute(conn)
                    .await?
            }
        };
        Ok(())
    }

    /// `false` when somebody else holds it.
    pub async fn try_lock(&mut self, key: &LockKey) -> Result<bool, DbError> {
        let conn: &mut PgConnection = self;
        Ok(match key {
            LockKey::Text(key) => {
                sqlx::query_scalar!(
                    r#"SELECT pg_try_advisory_xact_lock(hashtext($1)) AS "held!""#,
                    key
                )
                .fetch_one(conn)
                .await?
            }
            LockKey::Extended(key) => {
                sqlx::query_scalar!(
                    r#"SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0)) AS "held!""#,
                    key
                )
                .fetch_one(conn)
                .await?
            }
        })
    }
}
