//! `src/lib/job-pay-first.ts`; unit `shared:lib#24`, note `shared-lib-24.md`.
//!
//! In the default order of the Jobs list the jobs that state their pay come first, and `?pay=stated` lists only them. A job states its pay
//! when its card prints one, which is decided in code, so the ids are worked out here once a minute.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::{Debug, Display};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eno_base::job_pay_label::card_job_pay;
use eno_base::job_pay_param::JOBS_CATEGORY_SLUG;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, Scalar, Test};
use eno_core::edition_scope::{EditionScope, ScopeError, SellerFilter};
use eno_db::{BoxFuture, Db, DbError, float15};
use futures_util::future::{FutureExt, Shared};
use tokio::time::Instant;

use crate::feed_window::{FeedError, FeedOpts, FeedSource, FeedWindow};
use crate::serialize::safe_parse;

#[cfg(test)]
#[path = "job_pay_first_tests.rs"]
mod tests;

const TTL: Duration = Duration::from_secs(60);
/// `MAX_JOBS`: far above the stock, newest first past it.
const MAX_JOBS: i64 = 1_000;

#[derive(Clone, Debug)]
pub enum PaidJobsError {
    Read(ScopeError),
    /// The task that read the ids ended without an answer.
    Stopped,
}

impl Display for PaidJobsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => Display::fmt(error, f),
            Self::Stopped => f.write_str("[job-pay-first] the paid jobs were not read"),
        }
    }
}

impl std::error::Error for PaidJobsError {}

/// Why the head of the Jobs list could not be dealt; `E` is the feed's own error.
#[derive(Debug)]
pub enum JobsHeadError<E> {
    Paid(PaidJobsError),
    Feed(FeedError<E>),
}

impl<E: Display> Display for JobsHeadError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Paid(error) => Display::fmt(error, f),
            Self::Feed(error) => Display::fmt(error, f),
        }
    }
}

impl<E: Debug + Display> std::error::Error for JobsHeadError<E> {}

type Ids = Result<Arc<[String]>, PaidJobsError>;

struct Read {
    at: Instant,
    ids: Shared<BoxFuture<'static, Ids>>,
}

type Memo = Arc<Mutex<Option<Read>>>;

/// Empties the memo when it is dropped, unless the read of `at` was good or another one took its place.
struct Forget {
    memo: Memo,
    at: Instant,
    good: bool,
}

impl Drop for Forget {
    fn drop(&mut self) {
        let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.good && memo.as_ref().is_some_and(|read| read.at == self.at) {
            *memo = None;
        }
    }
}

type Reader = Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<String>, ScopeError>> + Send + Sync>;

/// The ids and their memo. The server keeps one.
#[derive(Clone)]
pub struct PaidJobs {
    read: Reader,
    memo: Memo,
}

impl Debug for PaidJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaidJobs")
    }
}

impl PaidJobs {
    #[must_use]
    pub fn new(db: Db, scope: EditionScope) -> Self {
        Self::reading(move || {
            let (db, scope) = (db.clone(), scope.clone());
            async move { read_paid_job_ids(&db, &scope).await }.boxed()
        })
    }

    fn reading(
        read: impl Fn() -> BoxFuture<'static, Result<Vec<String>, ScopeError>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            read: Arc::new(read),
            memo: Arc::default(),
        }
    }

    /// `paidJobIds`: newest first, read once a minute. Callers at the same time share one read; a failed one is not remembered.
    ///
    /// # Errors
    /// The desks could not be resolved, or the read failed.
    pub async fn ids(&self) -> Ids {
        // The lock is free again before the wait.
        let ids = self.shared();
        ids.await
    }

    /// The memo's read, in a task of its own so that a dropped request cannot stop it.
    fn shared(&self) -> Shared<BoxFuture<'static, Ids>> {
        let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(read) = memo.as_ref().filter(|read| read.at.elapsed() < TTL) {
            return read.ids.clone();
        }
        let at = Instant::now();
        let (read, table) = ((self.read)(), Arc::clone(&self.memo));
        let task = tokio::spawn(async move {
            // The lock is free only after the entry is in.
            let mut unless_good = Forget {
                memo: table,
                at,
                good: false,
            };
            let ids = read.await;
            unless_good.good = ids.is_ok();
            ids.map(Arc::from).map_err(PaidJobsError::Read)
        });
        let ids = async move { task.await.unwrap_or(Err(PaidJobsError::Stopped)) }
            .boxed()
            .shared();
        *memo = Some(Read {
            at,
            ids: ids.clone(),
        });
        ids
    }

    /// `paidJobsFirstHead`: the head of the default feed with the paid jobs dealt first. Never goods seats.
    ///
    /// ⛔ The page and the API must cut the same head: both ask here, and `feed_page_after_head` leaves the whole head out of the rows
    /// after it.
    ///
    /// # Errors
    /// The ids or one of the two windows could not be read.
    pub async fn first_head<S: FeedSource>(
        &self,
        feed: &FeedWindow<S>,
        where_: ListingWhere,
        order: &[ListingOrder],
        o: FeedOpts,
    ) -> Result<Vec<S::Row>, JobsHeadError<S::Error>> {
        let ids = self.ids().await.map_err(JobsHeadError::Paid)?;
        let o = FeedOpts {
            goods_seats: false,
            ..o
        };
        if ids.is_empty() {
            let head = feed.head(where_, order, o).await;
            return head.map_err(JobsHeadError::Feed);
        }
        let ids: Vec<_> = ids.iter().cloned().map(Scalar::Text).collect();
        let and =
            |test| ListingWhere::And(vec![where_.clone(), ListingWhere::Is(Column::Id, test)]);
        // One after the other: each window alone already takes the four places of decision 5.
        let paid = feed.head(and(Test::In(ids.clone())), order, o).await;
        let mut head = paid.map_err(JobsHeadError::Feed)?;
        let rest = feed.head(and(Test::NotIn(ids)), order, o).await;
        head.extend(rest.map_err(JobsHeadError::Feed)?);
        Ok(head)
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct PayRow {
    id: String,
    title: String,
    price: f64,
    price_unit: String,
    attributes: Option<String>,
    affiliate_url: Option<String>,
}

/// Whether the job's card prints a pay. An employer's own job at 0 is "negotiable", whatever its text says.
fn states_pay(row: &PayRow) -> bool {
    let price = float15(row.price);
    if price > 0.0 {
        return true;
    }
    if row.affiliate_url.as_deref().is_none_or(str::is_empty) {
        return false;
    }
    let attributes = safe_parse(row.attributes.as_deref()).unwrap_or_default();
    let line = attributes.get("salaryText");
    card_job_pay(&row.title, line, price, &row.price_unit).is_some()
}

async fn read_paid_job_ids(db: &Db, scope: &EditionScope) -> Result<Vec<String>, ScopeError> {
    // With teachers: the scope then adds the sellers alone.
    let scope = scope.scoped_listing(None, true).await?;
    let (only, never) = scope
        .seller
        .map_or((None, None), |SellerFilter { r#in, not_in }| (r#in, not_in));
    let rows: Vec<PayRow> = sqlx::query_as(
        r#"SELECT l.id, l.title, l.price, l."priceUnit", l.attributes, l."affiliateUrl"
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
           WHERE c.slug = $1 AND l.verified AND l.status = 'active'
             AND ($2::text[] IS NULL OR l."sellerId" = ANY($2)) AND ($3::text[] IS NULL OR l."sellerId" <> ALL($3))
           ORDER BY l."postedAt" DESC, l.id DESC LIMIT $4"#,
    )
    .bind(JOBS_CATEGORY_SLUG)
    .bind(only)
    .bind(never)
    .bind(MAX_JOBS)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let paid = rows.into_iter().filter(states_pay);
    Ok(paid.map(|row| row.id).collect())
}
