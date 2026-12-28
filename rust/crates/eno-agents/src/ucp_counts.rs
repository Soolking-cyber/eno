//! `src/lib/ucp-counts.ts`; unit `gap-lib#3`, note `gap-lib-3.md`.
//!
//! The live line under the hero of ucp.eno.vn: partner shops with something to sell, and how much of it an import or the Partner API brought.
//! A failed or slow read gives nothing, and the page leaves the line out.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use eno_core::edition_scope::{EditionScope, ListingScope};
use eno_db::{Db, DbError};
use serde::Serialize;
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UcpCounts {
    /// Official partners with at least one live listing.
    pub partners: i64,
    /// Their live listings with an `externalId`, which no hand-posted listing has.
    pub imported: i64,
}

/// `None` until the read has ended.
type Outcome = Option<Result<UcpCounts, Arc<str>>>;

#[derive(Debug, Default)]
struct State {
    kept: Option<(Instant, UcpCounts)>,
    /// The read under way, which every caller shares.
    running: Option<watch::Receiver<Outcome>>,
}

#[derive(Clone, Copy, Debug)]
struct Limits {
    /// `TTL_MS`, from the end of the read.
    keep: Duration,
    /// `READ_BUDGET_MS`: how long one caller waits.
    wait: Duration,
    /// How long a read may go on with nobody waiting. TypeScript has no limit here; the statements have theirs.
    read: Duration,
}

const LIMITS: Limits = Limits {
    keep: Duration::from_secs(600),
    wait: Duration::from_millis(3000),
    read: Duration::from_secs(120),
};

#[derive(Debug)]
struct Inner {
    db: Db,
    edition: EditionScope,
    state: Arc<Mutex<State>>,
}

/// One for the process; all clones are one memory.
#[derive(Clone, Debug)]
pub struct UcpCountsCache(Arc<Inner>);

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl UcpCountsCache {
    #[must_use]
    pub fn new(db: Db, edition: EditionScope) -> Self {
        let state = Arc::default();
        Self(Arc::new(Inner { db, edition, state }))
    }

    /// `loadUcpCounts`: the counts, or `None` when they cannot be had within three seconds or when there is nothing to count. A failure is
    /// not remembered, and counts older than ten minutes are never served.
    ///
    /// ⚠️ As in TypeScript, counts that are kept come back as they are: after a first answer of `None` for a zero, the zero itself.
    pub async fn load(&self) -> Option<UcpCounts> {
        let inner = Arc::clone(&self.0);
        let read = async move {
            let scope = inner.edition.scoped_listing(None, false).await;
            let scope = scope.map_err(|error| error.to_string())?;
            let counts = read_counts(&inner.db, &scope).await;
            counts.map_err(|error| Arc::from(error.to_string()))
        };
        self.0.load(LIMITS, read).await
    }
}

impl Inner {
    /// `read` runs only when no counts are kept and no other read is under way.
    async fn load(
        &self,
        limits: Limits,
        read: impl Future<Output = Result<UcpCounts, Arc<str>>> + Send + 'static,
    ) -> Option<UcpCounts> {
        let mut outcome = {
            let mut state = lock(&self.state);
            if let Some((at, counts)) = state.kept
                && at.elapsed() < limits.keep
            {
                return Some(counts);
            }
            // A read that was given up or panicked has closed its channel.
            let running = state.running.take().filter(|r| r.has_changed().is_ok());
            let running = running.unwrap_or_else(|| self.start(limits.read, read));
            state.running.insert(running).clone()
        };
        let ended = async {
            match outcome.wait_for(Option::is_some).await {
                Ok(outcome) => outcome.clone(),
                Err(_) => None,
            }
        };
        // Time up: no line in the log. The read goes on and serves the next caller.
        let ended = tokio::time::timeout(limits.wait, ended).await.ok()?;
        let error = match ended {
            Some(Ok(counts)) => {
                return (counts.partners > 0 && counts.imported > 0).then_some(counts);
            }
            Some(Err(error)) => error,
            None => "the read was given up".into(),
        };
        tracing::error!(
            %error,
            "[ucp-counts] unavailable — the hero leaves its live line out"
        );
        None
    }

    /// The read is a task of its own: a caller who leaves does not end it.
    fn start(
        &self,
        limit: Duration,
        read: impl Future<Output = Result<UcpCounts, Arc<str>>> + Send + 'static,
    ) -> watch::Receiver<Outcome> {
        let (ended, outcome) = watch::channel(None);
        let state = Arc::clone(&self.state);
        self.db.spawn_tracked("ucp counts", limit, async move {
            let counts = read.await;
            let mut state = lock(&state);
            if let Ok(counts) = &counts {
                state.kept = Some((Instant::now(), *counts));
            }
            state.running = None;
            ended.send_replace(Some(counts));
        });
        outcome
    }
}

/// Live, and not left out by the edition ($1 to $3).
macro_rules! live {
    () => {
        r#"l.verified AND l.status = 'active' AND ($1::text[] IS NULL OR l."sellerId" = ANY($1)) AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2)) AND ($3::text IS NULL OR l."categoryId" <> $3)"#
    };
}

const PARTNERS: &str = concat!(
    r#"SELECT count(*) FROM "Seller" s WHERE s."officialPartner" AND EXISTS (SELECT 1 FROM "Listing" l WHERE l."sellerId" = s.id AND "#,
    live!(),
    ")"
);
const IMPORTED: &str = concat!(
    r#"SELECT count(*) FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE s."officialPartner" AND l."externalId" IS NOT NULL AND "#,
    live!()
);

async fn read_counts(db: &Db, scope: &ListingScope) -> Result<UcpCounts, DbError> {
    let seller = scope.seller.as_ref();
    let count = |sql: &'static str| {
        sqlx::query_scalar::<_, i64>(sql)
            .bind(seller.and_then(|s| s.r#in.as_deref()))
            .bind(seller.and_then(|s| s.not_in.as_deref()))
            .bind(scope.category_not.as_deref())
            .fetch_one(db)
    };
    let (partners, imported) = tokio::try_join!(count(PARTNERS), count(IMPORTED))?;
    Ok(UcpCounts { partners, imported })
}

#[cfg(test)]
#[path = "ucp_counts_tests.rs"]
mod tests;
