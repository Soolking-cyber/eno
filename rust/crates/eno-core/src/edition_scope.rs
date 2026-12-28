//! `src/lib/edition-scope.ts`, the marketplace half (decision 1): which sellers a listing query must leave out, or may
//! only show. Everything that cannot be resolved refuses with [`DeskResolutionError`]; nothing widens the answer.
//!
//! One [`EditionScope`] for the process, one [`RequestMemo`] for each request.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use eno_base::{
    edition::EditionConfig,
    listing_where::{Column, ListingWhere, Scalar, Test},
    rental_check_desk_ids::{FOREIGN_RENTAL_DESK_SELLER_ID, RENTAL_DESK_SELLER_ID},
    support_thread::{FOREIGN_SUPPORT_SELLER_ID, SUPPORT_SELLER_ID},
    teachers_constants::TEACHERS_CATEGORY_SLUG,
    teachers_job_dms_constants::JOBS_DESK_SELLER_ID,
};
use eno_db::{Db, DbError};
use tokio::sync::OnceCell;

const SELLER_IDS_MAX_AGE: Duration = Duration::from_millis(5000);
const TEACHERS_MISS_TTL: Duration = Duration::from_millis(60_000);
const INGEST_ACTION: &str = "write a listing into the shared Vertex AI Search index";
const SERVE_ACTION: &str = "serve a marketplace listing query";

/// The desks or the allow-list could not be resolved. Never to be swallowed: the caller fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskResolutionError {
    pub detail: String,
    /// What is being refused.
    pub action: &'static str,
}

impl fmt::Display for DeskResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[edition] refusing to {}: {}. The visa/trip desk must be excluded here — eno.vn is a licensed sàn TMĐT and \
             may not surface e-visa or itinerary services — and the desk could not be resolved. Check \
             VISA_SHOP_OWNER_EMAIL and TRIP_DESK_OWNER_EMAIL in the deployed env, and that the desk Profile rows exist.",
            self.action, self.detail
        )
    }
}

impl std::error::Error for DeskResolutionError {}

#[derive(Clone, Debug)]
pub enum ScopeError {
    Desk(DeskResolutionError),
    /// Shared: every caller that waited for one read gets its failure.
    Db(Arc<DbError>),
}

impl fmt::Display for ScopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Desk(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ScopeError {}

impl From<DbError> for ScopeError {
    fn from(error: DbError) -> Self {
        Self::Db(Arc::new(error))
    }
}

impl From<DeskResolutionError> for ScopeError {
    fn from(error: DeskResolutionError) -> Self {
        Self::Desk(error)
    }
}

/// `{ sellerId: { in, notIn } }`; `None` is a key that is not there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SellerFilter {
    pub r#in: Option<Vec<String>>,
    pub not_in: Option<Vec<String>>,
}

impl SellerFilter {
    #[must_use]
    pub fn to_where(&self) -> ListingWhere {
        let texts = |ids: &[String]| ids.iter().map(|id| Scalar::Text(id.clone())).collect();
        let mut tests = Vec::new();
        if let Some(ids) = &self.r#in {
            tests.push(ListingWhere::Is(Column::SellerId, Test::In(texts(ids))));
        }
        if let Some(ids) = &self.not_in {
            tests.push(ListingWhere::Is(Column::SellerId, Test::NotIn(texts(ids))));
        }
        match <[ListingWhere; 1]>::try_from(tests) {
            Ok([test]) => test,
            Err(tests) => ListingWhere::And(tests),
        }
    }
}

/// What `scopedListingWhere` adds to a caller's filter.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ListingScope {
    pub seller: Option<SellerFilter>,
    /// The teachers' category, when its rows stay out.
    pub category_not: Option<String>,
}

impl ListingScope {
    /// `{ AND: [where, sellers, category] }`, or `where` itself when the scope adds nothing. Nothing of the caller's
    /// filter is overwritten.
    #[must_use]
    pub fn and_onto(&self, r#where: ListingWhere) -> ListingWhere {
        let seller = self.seller.as_ref().map(SellerFilter::to_where);
        let category = self.category_not.as_ref().map(|id| {
            ListingWhere::Is(Column::CategoryId, Test::Differs(Scalar::Text(id.clone())))
        });
        if seller.is_none() && category.is_none() {
            return r#where;
        }
        ListingWhere::And(
            [Some(r#where), seller, category]
                .into_iter()
                .flatten()
                .collect(),
        )
    }
}

/// `Instant::now`; the tests stop it and move it on by hand, as the recorded TypeScript did with `Date.now`.
fn now() -> Instant {
    #[cfg(test)]
    if let Some(at) = tests::STOPPED.get() {
        return at;
    }
    Instant::now()
}

fn since(then: Instant) -> Duration {
    now().saturating_duration_since(then)
}

type SellerIds = Result<Vec<String>, ScopeError>;

#[derive(Debug)]
struct Read {
    started: Instant,
    ids: Arc<OnceCell<SellerIds>>,
}

/// The seller lookups of one request: callers at the same time share one query, and the answer is used for five seconds.
/// An answer that lacks an address, and a failure, are not kept. Make one for each request and drop it with it.
#[derive(Clone, Debug, Default)]
pub struct RequestMemo {
    reads: Arc<Mutex<HashMap<String, Read>>>,
}

impl RequestMemo {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn reads(&self) -> std::sync::MutexGuard<'_, HashMap<String, Read>> {
        self.reads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self, key: &str) -> Arc<OnceCell<SellerIds>> {
        let mut reads = self.reads();
        if let Some(read) = reads.get(key)
            && since(read.started) < SELLER_IDS_MAX_AGE
        {
            return Arc::clone(&read.ids);
        }
        let ids = Arc::new(OnceCell::new());
        let read = Read {
            started: now(),
            ids: Arc::clone(&ids),
        };
        reads.insert(key.to_owned(), read);
        ids
    }

    /// Only if the key still holds this very read.
    fn forget(&self, key: &str, ids: &Arc<OnceCell<SellerIds>>) {
        let mut reads = self.reads();
        if reads
            .get(key)
            .is_some_and(|read| Arc::ptr_eq(&read.ids, ids))
        {
            reads.remove(key);
        }
    }
}

#[derive(Debug)]
enum Teachers {
    Found(String),
    Missed(Instant),
}

#[derive(Clone, Debug)]
pub struct EditionScope {
    db: Db,
    hidden: Arc<[String]>,
    allowed: Arc<[String]>,
    teachers: Arc<Mutex<Option<Teachers>>>,
    #[cfg(test)]
    queries: Arc<std::sync::atomic::AtomicUsize>,
}

impl EditionScope {
    #[must_use]
    pub fn new(db: Db, config: &EditionConfig) -> Self {
        Self {
            db,
            hidden: config.hidden_desk_emails.as_slice().into(),
            allowed: config.allowed_emails.as_slice().into(),
            teachers: Arc::default(),
            #[cfg(test)]
            queries: Arc::default(),
        }
    }

    /// `HIDDEN_DESK_OWNER_EMAILS`.
    #[must_use]
    pub fn hidden_desk_owner_emails(&self) -> &[String] {
        &self.hidden
    }

    fn count_query(&self) {
        #[cfg(test)]
        self.queries
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// The sellers of these addresses, which must be distinct. No address, no query.
    async fn sellers_of(&self, emails: &[String]) -> SellerIds {
        if emails.is_empty() {
            return Ok(Vec::new());
        }
        self.count_query();
        // One profile has one address and at most one seller, so no id comes twice. Through a function, because the service's login may
        // not read addresses (scripts/rust-login-reads.sql).
        sqlx::query_scalar::<_, String>("SELECT public.desk_seller_ids($1)")
            .bind(emails)
            .fetch_all(&self.db)
            .await
            .map_err(|error| DbError::from(error).into())
    }

    /// [`EditionScope::sellers_of`], once per request.
    async fn read_sellers(&self, memo: Option<&RequestMemo>, emails: &[String]) -> SellerIds {
        let Some(memo) = memo else {
            return self.sellers_of(emails).await;
        };
        if emails.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = emails.to_vec();
        sorted.sort();
        let key = sorted.join("\n");
        let cell = memo.read(&key);
        let read = cell.get_or_init(|| async {
            let read = self.sellers_of(emails).await;
            if !matches!(&read, Ok(ids) if ids.len() == emails.len()) {
                memo.forget(&key, &cell);
            }
            read
        });
        read.await.clone()
    }

    /// `marketplaceListingScope`: the filter of every listing query. Always `Some` here. An address of the desk list
    /// that has no seller is passed over as long as one has; an address of the allow-list is not.
    ///
    /// # Errors
    /// [`ScopeError::Desk`] when no desk resolves or the allow-list resolves short; [`ScopeError::Db`].
    pub async fn marketplace_listing_scope(
        &self,
        m: Option<&RequestMemo>,
    ) -> Result<Option<SellerFilter>, ScopeError> {
        let not_in = self.read_sellers(m, &self.hidden).await?;
        if not_in.is_empty() {
            return Err(no_desk(SERVE_ACTION));
        }
        Ok(Some(SellerFilter {
            r#in: self.allowed_seller_ids(m).await?,
            not_in: Some(not_in),
        }))
    }

    /// `scopedListingWhere`: [`ListingScope::and_onto`] puts it on the caller's filter. Teachers stay out unless asked
    /// for.
    ///
    /// # Errors
    /// As [`EditionScope::marketplace_listing_scope`].
    pub async fn scoped_listing(
        &self,
        m: Option<&RequestMemo>,
        include_teachers: bool,
    ) -> Result<ListingScope, ScopeError> {
        // Both run to their end, so that a refusal does not stop the category from being remembered.
        let (seller, category_not) = tokio::join!(
            self.marketplace_listing_scope(m),
            self.teacher_exclusion(include_teachers)
        );
        Ok(ListingScope {
            seller: seller?,
            category_not: category_not?,
        })
    }

    /// `teacherExclusion`: the category to leave out.
    ///
    /// # Errors
    /// [`ScopeError::Db`].
    pub async fn teacher_exclusion(
        &self,
        include_teachers: bool,
    ) -> Result<Option<String>, ScopeError> {
        if include_teachers {
            return Ok(None);
        }
        Ok(self
            .teachers_category_id()
            .await?
            .filter(|id| !id.is_empty()))
    }

    fn teachers(&self) -> std::sync::MutexGuard<'_, Option<Teachers>> {
        self.teachers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Kept for the life of the process once found; a miss is kept for a minute.
    ///
    /// # Errors
    /// [`ScopeError::Db`]; a failure is not kept.
    pub async fn teachers_category_id(&self) -> Result<Option<String>, ScopeError> {
        match &*self.teachers() {
            Some(Teachers::Found(id)) => return Ok(Some(id.clone())),
            Some(Teachers::Missed(at)) if since(*at) < TEACHERS_MISS_TTL => return Ok(None),
            _ => {}
        }
        self.count_query();
        let id = sqlx::query_scalar::<_, String>(r#"SELECT id FROM "Category" WHERE slug = $1"#)
            .bind(TEACHERS_CATEGORY_SLUG)
            .fetch_optional(&self.db)
            .await
            .map_err(DbError::from)?;
        *self.teachers() = Some(match &id {
            Some(id) => Teachers::Found(id.clone()),
            None => Teachers::Missed(now()),
        });
        Ok(id)
    }

    /// `editionAllowedSellerIds`: `None` without an allow-list, never `Some` of nothing.
    ///
    /// # Errors
    /// [`ScopeError::Desk`] when fewer sellers than addresses resolve; [`ScopeError::Db`].
    pub async fn allowed_seller_ids(
        &self,
        m: Option<&RequestMemo>,
    ) -> Result<Option<Vec<String>>, ScopeError> {
        if self.allowed.is_empty() {
            return Ok(None);
        }
        let ids = self.read_sellers(m, &self.allowed).await?;
        if ids.len() < self.allowed.len() {
            return Err(ScopeError::Desk(DeskResolutionError {
                detail: format!(
                    "MARKETPLACE_ALLOWED_OWNER_EMAILS names {} address(es) but only {} resolved to a seller",
                    self.allowed.len(),
                    ids.len()
                ),
                action: SERVE_ACTION,
            }));
        }
        Ok(Some(ids))
    }

    /// `editionHiddenSellerIds`: the desks and the two desks of the other site. Does not refuse when no desk resolves.
    ///
    /// # Errors
    /// [`ScopeError::Db`].
    pub async fn hidden_seller_ids(
        &self,
        m: Option<&RequestMemo>,
    ) -> Result<Vec<String>, ScopeError> {
        let mut ids = self.read_sellers(m, &self.hidden).await?;
        ids.push(FOREIGN_RENTAL_DESK_SELLER_ID.to_owned());
        ids.push(FOREIGN_SUPPORT_SELLER_ID.to_owned());
        Ok(ids)
    }

    /// `editionSellerScope`: the filter of conversations. With an allow-list the desks a visitor writes to stay in.
    /// Always `Some` here.
    ///
    /// # Errors
    /// As [`EditionScope::allowed_seller_ids`].
    pub async fn seller_scope(
        &self,
        m: Option<&RequestMemo>,
    ) -> Result<Option<SellerFilter>, ScopeError> {
        let (hidden, allowed) = tokio::join!(self.hidden_seller_ids(m), self.allowed_seller_ids(m));
        let (hidden, allowed) = (hidden?, allowed?);
        let allowed = allowed.map(|mut ids| {
            for desk in reachable_desk_seller_ids() {
                if !ids.iter().any(|id| id == desk) {
                    ids.push(desk.to_owned());
                }
            }
            ids
        });
        Ok(Some(SellerFilter {
            r#in: allowed,
            not_in: Some(hidden),
        }))
    }

    /// `isSellerHiddenHere`. No id, an empty one: not hidden, and nothing is asked.
    ///
    /// # Errors
    /// As [`EditionScope::allowed_seller_ids`], also for a seller that is hidden anyway.
    pub async fn is_seller_hidden_here(
        &self,
        m: Option<&RequestMemo>,
        id: Option<&str>,
    ) -> Result<bool, ScopeError> {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            return Ok(false);
        };
        let (hidden, allowed) = tokio::join!(self.hidden_seller_ids(m), self.allowed_seller_ids(m));
        let (hidden, allowed) = (hidden?, allowed?);
        if hidden.iter().any(|seller| seller == id) {
            return Ok(true);
        }
        Ok(allowed.is_some_and(|allowed| {
            !allowed.iter().any(|seller| seller == id) && !reachable_desk_seller_ids().contains(&id)
        }))
    }

    /// `deskSellerIds`: the sellers of the desk list, asked each time. Without the desks of the other site.
    ///
    /// # Errors
    /// [`ScopeError::Db`].
    pub async fn desk_seller_ids(&self) -> Result<Vec<String>, ScopeError> {
        self.sellers_of(&self.hidden).await
    }

    async fn required_desk_seller_ids(&self) -> Result<Vec<String>, ScopeError> {
        let ids = self.desk_seller_ids().await?;
        if ids.is_empty() {
            return Err(no_desk(INGEST_ACTION));
        }
        Ok(ids)
    }

    /// `isServicesDeskListing`, for what writes into the shared search index.
    ///
    /// # Errors
    /// [`ScopeError::Desk`] when no desk resolves, whatever the listing; [`ScopeError::Db`].
    pub async fn is_services_desk_listing(
        &self,
        seller_id: Option<&str>,
    ) -> Result<bool, ScopeError> {
        let ids = self.required_desk_seller_ids().await?;
        Ok(seller_id.is_some_and(|seller| !seller.is_empty() && ids.iter().any(|id| id == seller)))
    }

    /// `deskExcludedListingWhere`: the sellers to put under `sellerId notIn`, never empty.
    ///
    /// # Errors
    /// As [`EditionScope::is_services_desk_listing`].
    pub async fn desk_excluded(&self) -> Result<Vec<String>, ScopeError> {
        self.required_desk_seller_ids().await
    }
}

fn no_desk(action: &'static str) -> ScopeError {
    ScopeError::Desk(DeskResolutionError {
        detail: "no desk seller could be resolved".to_owned(),
        action,
    })
}

fn reachable_desk_seller_ids() -> [&'static str; 3] {
    [
        SUPPORT_SELLER_ID,
        RENTAL_DESK_SELLER_ID,
        JOBS_DESK_SELLER_ID,
    ]
}

#[cfg(test)]
#[path = "edition_scope_tests.rs"]
mod tests;
