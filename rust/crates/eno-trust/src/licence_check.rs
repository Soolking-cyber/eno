//! `src/lib/core/licence-check.ts`; unit `shared:lib/core#3`, note `shared-lib_core-3.md`.
//!
//! A listing in e-Visa or Legal & permits from anyone but eno's own desk is public only once an admin has approved the provider's values.
//! Here are the question a publisher asks before it writes, and the sweep that takes down each night what got past.
//!
//! Not ported: `LICENCE_GRANDFATHER`'s checks (`licenceGrandfatherProblem`, the refusal `grandfather_unresolved`). Its seller is on the
//! whitelist for that very aisle, so TypeScript never reaches them either; a test holds that.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::fmt;

use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::taxonomy::{LICENCE_CHECK_SUBCATEGORIES, VISA_CATEGORY_SLUG};
use eno_core::cx::Cx;
use eno_core::edition_scope::{EditionScope, ScopeError};
#[cfg(not(test))]
use eno_core::listing_surfaces::refresh_listing_surfaces;
use eno_db::{Db, DbError, DbTime};
use serde::Serialize;
use serde_json::json;

#[cfg(not(test))]
use crate::compliance_audit::append_audit;
use crate::compliance_audit::{ActorType, AuditInput, SubjectType};
use crate::licence_stamp::{
    LICENCE_GRANDFATHER, LICENCE_HELD_NOTE, LICENCE_STAMP_PREFIX, LicenceRow, licence_cleared,
};
use crate::licence_whitelist::is_licence_whitelisted;
#[cfg(test)]
use crate::listing_tombstone::tests::stand_in::{append_audit, refresh_listing_surfaces};
use eno_base::compliance_legal_basis::LegalBasisKey;

/// The most rows whose stamp no longer fits that one run takes down; the job may raise it.
pub const LICENCE_SWEEP_MAX_PULL: usize = 50;

pub const LICENCE_SWEEP_DESK_UNRESOLVED: &str = "licence sweep: desk unresolved";

#[derive(Debug)]
pub enum LicenceError {
    /// No desk was found: its own rows would look like anyone's.
    DeskUnresolved,
    Scope(ScopeError),
    Db(DbError),
}

impl fmt::Display for LicenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeskUnresolved => f.write_str(LICENCE_SWEEP_DESK_UNRESOLVED),
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LicenceError {}

impl From<ScopeError> for LicenceError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for LicenceError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    seller_id: String,
    subcategory_slug: Option<String>,
    attributes: Option<String>,
    verification_method: Option<String>,
    category_slug: String,
}

impl Row {
    fn cleared(&self, desk: bool) -> bool {
        let row = LicenceRow {
            category_slug: &self.category_slug,
            subcategory_slug: self.subcategory_slug.as_deref(),
            seller_id: &self.seller_id,
            attributes: self.attributes.as_deref(),
            verification_method: self.verification_method.as_deref(),
        };
        licence_cleared(&row, desk)
    }

    fn stamped(&self) -> bool {
        self.verification_method
            .as_deref()
            .is_some_and(|method| method.starts_with(LICENCE_STAMP_PREFIX))
    }
}

/// Those of `ids` that must not be published yet: rows of the two aisles, not the desk's, whose values are missing or not approved as they
/// stand. An id nobody has is not among them. `desk`: for a caller that has asked already, taken as it is, also when empty.
pub async fn licence_blocked_ids(
    db: &Db,
    scope: &EditionScope,
    ids: &[String],
    desk: Option<&[String]>,
) -> Result<HashSet<String>, LicenceError> {
    let unique: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    if unique.is_empty() {
        return Ok(HashSet::new());
    }
    let asked;
    let desk = match desk {
        Some(desk) => desk,
        None => {
            asked = scope.desk_seller_ids().await?;
            &asked
        }
    };
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l."sellerId" AS seller_id, l."subcategorySlug" AS subcategory_slug, l.attributes,
                  l."verificationMethod" AS verification_method, c.slug AS category_slug
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
           WHERE l.id = ANY($1) AND l."subcategorySlug" = ANY($2)"#,
    )
    .bind(unique.into_iter().collect::<Vec<_>>())
    .bind(&LICENCE_CHECK_SUBCATEGORIES[..])
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let blocked = rows
        .into_iter()
        .filter(|row| !row.cleared(desk.contains(&row.seller_id)));
    Ok(blocked.map(|row| row.id).collect())
}

#[derive(Clone, Copy, Debug)]
pub struct SweepOptions {
    /// Writes nothing and reports what it would take down.
    pub dry_run: bool,
    pub max_pull: usize,
}

impl Default for SweepOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            max_pull: LICENCE_SWEEP_MAX_PULL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SweepRefusal {
    /// More stamps than `max_pull` no longer fit: a changed recipe, not that many real lapses. Those rows stay live.
    #[serde(rename = "mass_pull")]
    MassPull,
}

/// The job answers with these fields in this order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceSweepResult {
    /// Live rows in the two aisles, the desk's too.
    pub checked: usize,
    pub desk_exempt: usize,
    pub whitelisted: usize,
    /// Always 0: see the head of this file.
    pub grandfathered: usize,
    pub grandfather_until: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<SweepRefusal>,
    /// The rows a refusal kept live.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub would_pull: Option<usize>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub pulled: usize,
    pub pulled_ids: Vec<String>,
}

/// Takes down every live row of the two aisles that nobody approved, whatever its status: a hidden one is one step from public. A row that
/// never had a stamp always goes; `max_pull` is only for stamps that no longer fit.
pub async fn sweep_licence_holds(
    cx: &Cx,
    scope: &EditionScope,
    options: SweepOptions,
) -> Result<LicenceSweepResult, LicenceError> {
    let desk = scope.desk_seller_ids().await?;
    if desk.is_empty() {
        return Err(LicenceError::DeskUnresolved);
    }
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l."sellerId" AS seller_id, l."subcategorySlug" AS subcategory_slug, l.attributes,
                  l."verificationMethod" AS verification_method, c.slug AS category_slug
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
           WHERE l.verified AND l.status <> $1 AND c.slug = $2 AND l."subcategorySlug" = ANY($3)
           ORDER BY l.id"#,
    )
    .bind(LISTING_REMOVED)
    .bind(VISA_CATEGORY_SLUG)
    .bind(&LICENCE_CHECK_SUBCATEGORIES[..])
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;

    let mut result = LicenceSweepResult {
        checked: rows.len(),
        desk_exempt: 0,
        whitelisted: 0,
        grandfathered: 0,
        grandfather_until: LICENCE_GRANDFATHER.until,
        refused: None,
        would_pull: None,
        dry_run: options.dry_run,
        pulled: 0,
        pulled_ids: Vec::new(),
    };
    let mut pulling = Vec::new();
    for row in rows {
        if desk.contains(&row.seller_id) {
            result.desk_exempt += 1;
        } else if is_licence_whitelisted(Some(&row.seller_id), row.subcategory_slug.as_deref()) {
            result.whitelisted += 1;
        } else if !row.cleared(false) {
            pulling.push(row);
        }
    }
    let stale = pulling.iter().filter(|row| row.stamped()).count();
    if stale > options.max_pull {
        pulling.retain(|row| !row.stamped());
        result.refused = Some(SweepRefusal::MassPull);
        result.would_pull = Some(stale);
    }

    result.pulled_ids = if options.dry_run {
        pulling.into_iter().map(|row| row.id).collect()
    } else {
        let own = cx.clone();
        cx.db
            .run_to_end(async move { pull_all(&own, pulling).await })
            .await?
    };
    result.pulled = result.pulled_ids.len();
    Ok(result)
}

/// One transaction a row, and none more once the service stops: the next run takes the rest. What was taken down before that or before a
/// failure still leaves the pages and the search.
async fn pull_all(cx: &Cx, rows: Vec<Row>) -> Result<Vec<String>, DbError> {
    let mut pulled = Vec::new();
    let mut failed = None;
    for row in rows {
        if cx.db.is_stopping() {
            break;
        }
        let id = row.id.clone();
        match pull(&cx.db, row).await {
            Ok(true) => pulled.push(id),
            Ok(false) => {}
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    if !pulled.is_empty() {
        // Not the teachers' page: their profiles are in a category of their own, which the sweep never reads.
        refresh_listing_surfaces(cx, pulled.clone(), "licence.sweep", true, false);
    }
    failed.map_or(Ok(pulled), Err)
}

/// `false` when the row is no longer the one that was judged. Compared by its values: SQL written by hand does not move `updatedAt`.
async fn pull(db: &Db, row: Row) -> Result<bool, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            let done = sqlx::query(
                r#"UPDATE "Listing" SET verified = false, "identityHold" = false, "verificationNotes" = $1, "updatedAt" = $2
                   WHERE id = $3 AND verified AND status <> $4 AND "verificationMethod" IS NOT DISTINCT FROM $5
                     AND "subcategorySlug" IS NOT DISTINCT FROM $6 AND attributes IS NOT DISTINCT FROM $7"#,
            )
            .bind(LICENCE_HELD_NOTE)
            .bind(DbTime::now())
            .bind(&row.id)
            .bind(LISTING_REMOVED)
            .bind(&row.verification_method)
            .bind(&row.subcategory_slug)
            .bind(&row.attributes)
            .execute(&mut **tx)
            .await?;
            if done.rows_affected() != 1 {
                return Ok(false);
            }
            let detail =
                json!({ "subcategory": row.subcategory_slug, "reason": "no_checked_licence" });
            let audit = AuditInput {
                actor_type: ActorType::System,
                actor_id: None,
                actor_ip: None,
                action: "listing.licence_unpublished",
                subject_type: SubjectType::Listing,
                subject_id: &row.id,
                detail: &detail,
                legal_basis: Some(LegalBasisKey::EcommerceLaw),
            };
            append_audit(tx, audit).await?;
            Ok(true)
        })
    })
    .await
}

#[cfg(test)]
#[path = "licence_check_tests.rs"]
mod tests;
