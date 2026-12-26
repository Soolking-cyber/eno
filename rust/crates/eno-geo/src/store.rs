//! What the routes ask of the database. "GeoBoundary" is keyed by the area's own name and has no `updatedAt`: `fetchedAt` is the server's
//! clock, as in TypeScript, because the 30 days of a miss are counted there.

use std::future::Future;

use axum::response::{IntoResponse, Response};
use eno_db::{Db, DbError};
use eno_guard::{ApiError, RateLimiter};

use crate::Stored;

/// A miss is asked again after this long.
pub(crate) const MISS_DAYS: i32 = 30;

/// The reason is in the log.
#[derive(Clone, Copy, Debug)]
pub struct Unavailable;

pub trait Backend: RateLimiter + Clone + 'static {
    /// One area, unless it is a miss older than [`MISS_DAYS`].
    fn outline(
        &self,
        key: &str,
    ) -> impl Future<Output = Result<Option<Stored>, Unavailable>> + Send;
    fn outlines(
        &self,
        keys: &[String],
    ) -> impl Future<Output = Result<Vec<Stored>, Unavailable>> + Send;
    /// `outline`: its JSON, or none for a miss.
    fn keep(
        &self,
        key: &str,
        outline: Option<String>,
    ) -> impl Future<Output = Result<(), Unavailable>> + Send;
    /// Runs to its end although the visitor leaves, as a Next route does: a question that was counted and asked is also stored.
    fn to_end(
        &self,
        work: impl Future<Output = Response> + Send + 'static,
    ) -> impl Future<Output = Response> + Send;
}

fn failed(what: &str, error: &DbError) -> Unavailable {
    tracing::warn!(%error, "GeoBoundary: {what}");
    Unavailable
}

impl Backend for Db {
    async fn outline(&self, key: &str) -> Result<Option<Stored>, Unavailable> {
        let row = sqlx::query!(
            r#"SELECT geojson::text AS outline, found,
                      (found = false AND "fetchedAt" < now() - make_interval(days => $2)) AS "stale!"
                 FROM "GeoBoundary" WHERE key = $1"#,
            key,
            MISS_DAYS
        )
        .fetch_optional(self)
        .await
        .map_err(|error| failed("one area", &error.into()))?;
        let Some(row) = row.filter(|row| !row.stale) else {
            return Ok(None);
        };
        Ok(Some(Stored {
            key: key.to_owned(),
            text: row.outline,
            found: row.found,
        }))
    }

    async fn outlines(&self, keys: &[String]) -> Result<Vec<Stored>, Unavailable> {
        let rows = sqlx::query!(
            r#"SELECT key, geojson::text AS outline, found FROM "GeoBoundary" WHERE key = ANY($1)"#,
            keys
        )
        .fetch_all(self)
        .await
        .map_err(|error| failed("several areas", &error.into()))?;
        let stored = rows.into_iter().map(|row| Stored {
            key: row.key,
            text: row.outline,
            found: row.found,
        });
        Ok(stored.collect())
    }

    async fn keep(&self, key: &str, outline: Option<String>) -> Result<(), Unavailable> {
        let found = outline.is_some();
        sqlx::query!(
            r#"INSERT INTO "GeoBoundary" (key, geojson, found, "fetchedAt") VALUES ($1, $2::text::jsonb, $3, now())
               ON CONFLICT (key) DO UPDATE SET geojson = excluded.geojson, found = excluded.found, "fetchedAt" = now()"#,
            key,
            outline,
            found
        )
        .execute(self.one_write())
        .await
        .map_err(|error| failed("store", &error.into()))?;
        Ok(())
    }

    async fn to_end(&self, work: impl Future<Output = Response> + Send + 'static) -> Response {
        let done = self
            .run_to_end(async move { Ok::<_, DbError>(work.await) })
            .await;
        done.unwrap_or_else(|_| ApiError::internal().into_response())
    }
}
