//! `src/app/[lang]/listings/[id]/(pdp)/get-listing.ts`; unit `shared:app/[lang]/listings/[id]/(pdp)#1`, note `shared-app_lang_listings_id_pdp_-1.md`.
//!
//! The listing page's two reads. Neither filters on `status` or `verified`: whoever takes a row applies the rule
//! ([`listing_is_viewable`], or the gone page's [`is_gone_listing`]). Only the desk and allow-list sellers are cut off.
//!
//! React's `cache()` is a [`ListingMemo`]: one for each request, never kept longer.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use eno_base::gone_listing_ids::is_journaled_gone;
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Postgres, QueryBuilder, Row};
use tokio::sync::OnceCell;

use crate::c_category_category_data::push_scope;
use crate::gone_listing::{GoneCandidate, GoneCategory, GoneSeller, is_gone_listing};
use crate::serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow};

/// The full row: what [`crate::serialize`] reads (the listing, its category, shop and owner) and what the page reads
/// beside it. The shop's phone and identity columns, which TypeScript loads and never shows, are not read.
///
/// No `Serialize`, and `Debug` prints the id only: `owner_last_seen_at` never leaves the server as it is.
#[derive(Clone)]
pub struct FullListing {
    pub listing: ListingRow,
    pub updated_at: DbTime,
    pub compliance_status: String,
    /// `seller.owner.lastSeenAt`; `None` also when the shop has no owner.
    pub owner_last_seen_at: Option<DbTime>,
    /// `seller.handle.handle`.
    pub handle: Option<String>,
}

impl fmt::Debug for FullListing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FullListing")
            .field("id", &self.listing.id)
            .finish_non_exhaustive()
    }
}

impl FromRow<'_, PgRow> for FullListing {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            listing: ListingRow::from_row(row)?,
            updated_at: row.try_get("updatedAt")?,
            compliance_status: row.try_get("complianceStatus")?,
            owner_last_seen_at: row.try_get("owner.lastSeenAt")?,
            handle: row.try_get("handle")?,
        })
    }
}

impl FullListing {
    /// What the gone rule reads of the row.
    #[must_use]
    pub fn gone_candidate(&self) -> GoneCandidate {
        let l = &self.listing;
        GoneCandidate {
            id: l.id.clone(),
            updated_at: self.updated_at,
            verified: l.verified,
            status: l.status.clone(),
            listing_type: l.listing_type.clone(),
            compliance_status: self.compliance_status.clone(),
            affiliate_url: l.affiliate_url.clone(),
            title: l.title.clone(),
            title_vi: l.title_vi.clone(),
            description: Some(l.description.clone()),
            description_vi: l.description_vi.clone(),
            subcategory_slug: l.subcategory_slug.clone(),
            category: GoneCategory {
                slug: l.category.slug.clone(),
            },
            seller: GoneSeller {
                id: l.seller.id.clone(),
                owner_id: l.seller.owner_id.clone(),
                official_partner: l.seller.official_partner,
                name: l.seller.name.clone(),
            },
        }
    }
}

/// Both answer 500.
#[derive(Clone, Debug)]
pub enum ListingError {
    Scope(ScopeError),
    /// Shared: the memo hands the same failure to every later caller of the request.
    Db(Arc<DbError>),
}

impl fmt::Display for ListingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ListingError {}

impl From<ScopeError> for ListingError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<sqlx::Error> for ListingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(Arc::new(DbError::from(error)))
    }
}

/// One answer for each id; callers at the same time share one read. A failure is kept too, as `cache()` keeps it.
type Cells<T> = Mutex<HashMap<String, Arc<OnceCell<Result<T, ListingError>>>>>;

fn cell<T>(cells: &Cells<T>, id: &str) -> Arc<OnceCell<Result<T, ListingError>>> {
    let mut cells = cells.lock().unwrap_or_else(PoisonError::into_inner);
    Arc::clone(cells.entry(id.to_owned()).or_default())
}

#[derive(Default)]
struct Answers {
    viewable: Cells<bool>,
    rows: Cells<Option<Arc<FullListing>>>,
}

/// One for each request, dropped with it; clones share the answers.
#[derive(Clone, Default)]
pub struct ListingMemo {
    /// The request's seller lookups, shared with its other listing queries.
    sellers: RequestMemo,
    answers: Arc<Answers>,
}

impl fmt::Debug for ListingMemo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListingMemo").finish_non_exhaustive()
    }
}

impl ListingMemo {
    #[must_use]
    pub fn new(sellers: RequestMemo) -> Self {
        Self {
            sellers,
            answers: Arc::default(),
        }
    }
}

/// `scopedListingWhere({ id }, { teachers: true })`: one id is asked for, so teachers stay in.
async fn scope_of(scope: &EditionScope, req: &ListingMemo) -> Result<ListingScope, ScopeError> {
    scope.scoped_listing(Some(&req.sellers), true).await
}

/// `<head> WHERE l.id = <id> AND <scope> LIMIT 1`.
fn one(head: String, id: &str, scope: &ListingScope) -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(head);
    q.push(" WHERE l.id = ");
    q.push_bind(id.to_owned());
    push_scope(&mut q, scope);
    q.push(" LIMIT 1");
    q
}

/// The live half of the rule: active or sold. A hidden row is `false` here, whether or not it has a gone page.
#[must_use]
pub fn listing_is_viewable(row: Option<(bool, &str)>) -> bool {
    matches!(row, Some((true, "active" | "sold")))
}

/// Not a 404: a live row, or a hidden one that has the gone page. Only a verified hidden row of the cleanup's journal
/// costs the second read.
///
/// # Errors
/// [`ListingError`].
pub async fn is_listing_viewable(
    db: &Db,
    scope: &EditionScope,
    req: &ListingMemo,
    id: &str,
) -> Result<bool, ListingError> {
    viewable_by(db, scope, req, id, is_gone_listing).await
}

/// [`is_listing_viewable`] with the gone rule handed in: its own parts are other units', and the tests answer for it.
async fn viewable_by(
    db: &Db,
    scope: &EditionScope,
    req: &ListingMemo,
    id: &str,
    gone: impl Fn(Option<&GoneCandidate>) -> bool,
) -> Result<bool, ListingError> {
    cell(&req.answers.viewable, id)
        .get_or_init(|| async {
            let scope_now = scope_of(scope, req).await?;
            let head = r#"SELECT l.verified, l.status FROM "Listing" l"#.to_owned();
            let probe: Option<(bool, String)> = one(head, id, &scope_now)
                .build_query_as()
                .fetch_optional(db)
                .await?;
            let Some((verified, status)) = probe else {
                return Ok(false);
            };
            if listing_is_viewable(Some((verified, &status))) {
                return Ok(true);
            }
            if !(verified && status == "hidden" && is_journaled_gone(id)) {
                return Ok(false);
            }
            let row = get_listing(db, scope, req, id).await?;
            Ok(gone(row.map(|row| row.gone_candidate()).as_ref()))
        })
        .await
        .clone()
}

/// The row, whatever its status; `None` for an unknown id and for a desk's listing.
///
/// # Errors
/// [`ListingError`].
pub async fn get_listing(
    db: &Db,
    scope: &EditionScope,
    req: &ListingMemo,
    id: &str,
) -> Result<Option<Arc<FullListing>>, ListingError> {
    cell(&req.answers.rows, id)
        .get_or_init(|| async {
            let scope = scope_of(scope, req).await?;
            let head = format!(
                r#"SELECT {LISTING_COLUMNS}, l."updatedAt", l."complianceStatus", p."lastSeenAt" AS "owner.lastSeenAt",
 h.handle FROM {LISTING_FROM} LEFT JOIN "Handle" h ON h."sellerId" = s.id"#
            );
            let row: Option<FullListing> = one(head, id, &scope)
                .build_query_as()
                .fetch_optional(db)
                .await?;
            Ok(row.map(Arc::new))
        })
        .await
        .clone()
}

/// A teacher's profile. Asked of [`get_listing`]'s row, so it costs no read of its own; the status is not looked at.
///
/// # Errors
/// [`ListingError`].
pub async fn is_teacher_listing(
    db: &Db,
    scope: &EditionScope,
    req: &ListingMemo,
    id: &str,
) -> Result<bool, ListingError> {
    let row = get_listing(db, scope, req, id).await?;
    Ok(row.is_some_and(|row| row.listing.listing_type == TEACHER_LISTING_TYPE))
}

#[cfg(test)]
#[path = "id_get_listing_tests.rs"]
mod tests;
