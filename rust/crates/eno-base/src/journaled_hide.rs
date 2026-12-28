//! `src/lib/journaled-hide.ts`; unit `shared:lib#25`, note `shared-lib-25.md`.
//!
//! Hides imported listings that may not be shown, so that it can be undone. Only rows of a shop without an owner, or of one eno runs
//! itself: `hidden` is a seller's own state, nobody is told and nothing is audited. That rule is in every statement.
//!
//! The journal keeps each row's status and `updatedAt` as they were just before, and is on disk before a row changes. Neither the hide nor
//! the restore touches `updatedAt`, while every other write does: a row that somebody changed since no longer fits its journal and is left
//! alone. ⛔ Never add an `updatedAt` to these statements.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::{error, fmt, fs, io};

use eno_db::{Db, DbError, DbTime};
use indexmap::IndexMap;
use js_compat::{date::to_iso_string, json::stringify_pretty};
use serde::{Deserialize, Serialize};
use sqlx::AssertSqlSafe;

use crate::eno_run_partners::eno_run_partner_sql;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HideKind {
    HideAdBanned,
    ImportScreenHide,
    RetireNewRetail,
    HideAccesstrade,
    RemoveLinkingShops,
}

/// One hidden listing, its fields in the order `ImportScreen` gives them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideJournalRow {
    pub id: String,
    pub rule: String,
    pub matched: Option<String>,
    pub title: String,
    /// `active` or `sold`: what a restore puts back.
    pub prior_status: String,
    /// `"updatedAt"::text` at the hide, never parsed. A row without it is never restored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// The file `scripts/hide-ad-banned.ts --rollback` reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideJournal {
    pub kind: HideKind,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub importer: Option<String>,
    pub rows: Vec<HideJournalRow>,
}

#[derive(Clone, Debug)]
pub struct HideCandidate {
    pub id: String,
    pub rule: String,
    pub matched: Option<String>,
    pub title: String,
    /// The `"updatedAt"::text` the caller judged the row at: one written since is skipped. Not in the journal.
    pub expect_updated_at: Option<String>,
}

#[derive(Clone, Debug)]
pub struct JournalTarget {
    pub path: PathBuf,
    pub kind: HideKind,
    pub importer: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HideOutcome {
    /// None when there was nothing to hide: then there is no file either.
    pub journal: Option<PathBuf>,
    pub journaled: usize,
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreOutcome {
    pub total: usize,
    pub unstamped: usize,
    pub restorable: Vec<String>,
    pub restored: Vec<String>,
}

#[derive(Debug)]
pub enum HideError {
    /// After the journal was written some rows may be hidden; the journal covers them.
    Database(DbError),
    /// The journal could not be written, so nothing is hidden.
    Journal(io::Error),
}

impl fmt::Display for HideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "hiding listings: {error}"),
            Self::Journal(error) => write!(f, "the hide journal: {error}"),
        }
    }
}

impl error::Error for HideError {}

impl From<DbError> for HideError {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

/// A purchase link in the staff's own table also makes a row a linked one.
fn imported_row() -> String {
    format!(
        r#"(s."ownerId" IS NULL OR {}) AND (l."externalId" IS NOT NULL OR l."affiliateUrl" IS NOT NULL OR EXISTS (SELECT 1 FROM "PartnerPurchaseLink" pl WHERE pl."listingId" = l.id))"#,
        eno_run_partner_sql("s.")
    )
}

/// Still what the hide left: hidden, untouched, no compliance decision since, and nobody has taken the shop over. `since` is the parameter
/// with the journal's `createdAt`. For a statement with `"Listing" l` and `j(id, prior, upd)`.
pub fn restorable_where(since: &str) -> String {
    format!(
        r#"l.id = j.id AND l.status = 'hidden' AND l."updatedAt"::text = j.upd AND NOT EXISTS (SELECT 1 FROM compliance_audit a WHERE a."subjectType" = 'listing' AND a."subjectId" = l.id AND a."occurredAt" >= {since}::timestamp) AND EXISTS (SELECT 1 FROM "Seller" s WHERE s.id = l."sellerId" AND (s."ownerId" IS NULL OR {}))"#,
        eno_run_partner_sql("s.")
    )
}

static SNAPSHOT_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"SELECT l.id, l.status, l."updatedAt"::text AS "updatedAt" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = ANY($1::text[]) AND l.status IN ('active','sold') AND {}"#,
        imported_row()
    )
});

// updatedAt: left as it is on purpose, see the top of this file.
static HIDE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"UPDATE "Listing" l SET status = 'hidden' FROM "Seller" s, unnest($1::text[], $2::text[], $3::text[]) AS j(id, prior, upd) WHERE l.id = j.id AND s.id = l."sellerId" AND {} AND l.status = j.prior AND l."updatedAt"::text = j.upd RETURNING l.id"#,
        imported_row()
    )
});

static RESTORABLE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"SELECT l.id FROM "Listing" l, unnest($1::text[], $2::text[], $3::text[]) AS j(id, prior, upd) WHERE {}"#,
        restorable_where("$4")
    )
});

// updatedAt: left as it is on purpose, see the top of this file.
static RESTORE_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"UPDATE "Listing" l SET status = j.prior FROM unnest($1::text[], $2::text[], $3::text[]) AS j(id, prior, upd) WHERE {} RETURNING l.id"#,
        restorable_where("$4")
    )
});

const CHUNK: usize = 500;

/// The three arrays every statement takes.
struct Columns {
    ids: Vec<String>,
    prior: Vec<String>,
    updated: Vec<String>,
}

impl Columns {
    fn of(rows: &[HideJournalRow]) -> Self {
        let stamp = |row: &HideJournalRow| row.updated_at.clone().unwrap_or_default();
        Self {
            ids: rows.iter().map(|row| row.id.clone()).collect(),
            prior: rows.iter().map(|row| row.prior_status.clone()).collect(),
            updated: rows.iter().map(stamp).collect(),
        }
    }
}

/// The candidates that are live, imported and not written since they were judged, with their state of this moment.
async fn snapshot(db: &Db, candidates: Vec<HideCandidate>) -> Result<Vec<HideJournalRow>, DbError> {
    // An id that comes twice keeps its first place and its last values, as in a JavaScript Map.
    let by_id: IndexMap<String, HideCandidate> =
        candidates.into_iter().map(|c| (c.id.clone(), c)).collect();
    let ids: Vec<String> = by_id.keys().cloned().collect();
    let mut state: HashMap<String, (String, String)> = HashMap::new();
    for ids in ids.chunks(CHUNK) {
        let rows: Vec<(String, String, String)> =
            sqlx::query_as(AssertSqlSafe(SNAPSHOT_SQL.as_str()))
                .bind(ids)
                .fetch_all(db)
                .await?;
        state.extend(rows.into_iter().map(|(id, status, at)| (id, (status, at))));
    }
    let row = |c: HideCandidate| {
        let (prior_status, updated_at) = state.remove(&c.id)?;
        let as_judged = c.expect_updated_at.is_none_or(|at| at == updated_at);
        as_judged.then_some(HideJournalRow {
            id: c.id,
            rule: c.rule,
            matched: c.matched,
            title: c.title,
            prior_status,
            updated_at: Some(updated_at),
        })
    };
    Ok(by_id.into_values().filter_map(row).collect())
}

fn write_journal(path: &Path, journal: &HideJournal) -> io::Result<()> {
    let text = stringify_pretty(journal)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, text)
}

async fn hide(
    db: &Db,
    candidates: Vec<HideCandidate>,
    target: JournalTarget,
) -> Result<HideOutcome, HideError> {
    let rows = snapshot(db, candidates).await?;
    if rows.is_empty() {
        return Ok(HideOutcome::default());
    }
    let journal = HideJournal {
        kind: target.kind,
        created_at: to_iso_string(DbTime::now().millis() as f64).unwrap_or_default(),
        importer: target.importer.filter(|name| !name.is_empty()),
        rows,
    };
    // ⛔ On disk before a single row changes: when this fails nothing is hidden.
    let path = target.path.clone();
    let write = move || write_journal(&path, &journal).map(|()| journal);
    let journal = tokio::task::spawn_blocking(write)
        .await
        .map_err(io::Error::other)
        .flatten()
        .map_err(HideError::Journal)?;

    let mut hidden = Vec::new();
    for part in journal.rows.chunks(CHUNK) {
        let columns = Columns::of(part);
        let done: Vec<String> = sqlx::query_scalar(AssertSqlSafe(HIDE_SQL.as_str()))
            .bind(columns.ids)
            .bind(columns.prior)
            .bind(columns.updated)
            .fetch_all(db.one_write())
            .await
            .map_err(DbError::from)?;
        hidden.extend(done);
    }
    Ok(HideOutcome {
        journal: Some(target.path),
        journaled: journal.rows.len(),
        hidden,
    })
}

/// Hides the candidates that are still live rows of an import; the others are skipped and not in the journal. The journal at `j.path` is
/// written first, and only when there is something to hide. Runs to its end also when the caller goes away.
pub async fn journaled_hide(
    db: &Db,
    c: Vec<HideCandidate>,
    j: JournalTarget,
) -> Result<HideOutcome, HideError> {
    let own = db.clone();
    db.run_to_end(async move { hide(&own, c, j).await }).await
}

async fn restore(
    db: &Db,
    created_at: &str,
    stamped: &[HideJournalRow],
    apply: bool,
) -> Result<(Vec<String>, Vec<String>), DbError> {
    let (mut restorable, mut restored) = (Vec::new(), Vec::new());
    for part in stamped.chunks(CHUNK) {
        let columns = Columns::of(part);
        let can: Vec<String> = sqlx::query_scalar(AssertSqlSafe(RESTORABLE_SQL.as_str()))
            .bind(&columns.ids)
            .bind(&columns.prior)
            .bind(&columns.updated)
            .bind(created_at)
            .fetch_all(db)
            .await?;
        restorable.extend(can);
        if apply {
            let done: Vec<String> = sqlx::query_scalar(AssertSqlSafe(RESTORE_SQL.as_str()))
                .bind(columns.ids)
                .bind(columns.prior)
                .bind(columns.updated)
                .bind(created_at)
                .fetch_all(db.one_write())
                .await?;
            restored.extend(done);
        }
    }
    Ok((restorable, restored))
}

/// Puts back the status of each row that is still exactly what the hide left. Without `apply` it only says which those are.
pub async fn journaled_restore(
    db: &Db,
    j: &HideJournal,
    apply: bool,
) -> Result<RestoreOutcome, DbError> {
    let has_stamp =
        |row: &&HideJournalRow| row.updated_at.as_ref().is_some_and(|at| !at.is_empty());
    let stamped: Vec<HideJournalRow> = j.rows.iter().filter(has_stamp).cloned().collect();
    let unstamped = j.rows.len() - stamped.len();
    let (own, created_at) = (db.clone(), j.created_at.clone());
    let work = async move { restore(&own, &created_at, &stamped, apply).await };
    let (restorable, restored) = db.run_to_end(work).await?;
    Ok(RestoreOutcome {
        total: j.rows.len(),
        unstamped,
        restorable,
        restored,
    })
}

#[cfg(test)]
#[path = "journaled_hide_tests.rs"]
mod tests;
