//! `src/lib/rent-reference-store.ts`; unit `shared:lib#45`, note `shared-lib-45.md`.
//!
//! Two append-only tables (`scripts/rent-reference-ddl.mjs`). An aggregate is handled as the stored JSON, keys in Postgres's order.

use std::fmt;

use eno_core::cx::Error;
use eno_db::{Db, DbError};
use js_compat::{json, number, order::compare_utf16, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rent_reference::{RefAggregate, describe_change, digest_of, verify_aggregate};

/// Why a revision was not stored or approved, where TypeScript throws.
#[derive(Debug)]
pub enum StoreError {
    /// The first problem `verifyAggregate` found.
    DoesNotVerify(String),
    /// A stored aggregate or one to be compared lacks a part `describeChange` reads.
    Unreadable,
    Db(DbError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DoesNotVerify(problem) => write!(f, "aggregate does not verify: {problem}"),
            Self::Unreadable => f.write_str("the stored aggregate cannot be read"),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<DbError> for StoreError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// A refusal of [`approve_revision`]: an answer, not a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApproveError {
    UnknownRevision,
    AlreadyApproved,
    ReasonRequired,
    DoesNotVerify,
    NotNewer,
}

impl ApproveError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownRevision => "unknown_revision",
            Self::AlreadyApproved => "already_approved",
            Self::ReasonRequired => "reason_required",
            Self::DoesNotVerify => "does_not_verify",
            Self::NotNewer => "not_newer",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: f64,
    pub revision: String,
    pub kind: String,
    pub approved_by: String,
    pub approved_at: String,
    pub supersedes: Option<String>,
    pub change: Value,
    pub reason: String,
}

const MIN_REASON: usize = 10;

/// id, revision, kind, approved_by, approved_at as `toISOString` writes it, supersedes, change, reason.
type ApprovalRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
);

fn to_approval(row: ApprovalRow) -> Result<Approval, sqlx::Error> {
    let (id, revision, kind, approved_by, approved_at, supersedes, change, reason) = row;
    Ok(Approval {
        id: id as f64,
        revision,
        kind,
        approved_by,
        approved_at,
        supersedes,
        change: match change {
            Some(text) => match stored(&text)? {
                Value::Null => Value::Object(serde_json::Map::new()),
                value => value,
            },
            None => Value::Object(serde_json::Map::new()),
        },
        reason,
    })
}

fn stored(text: &str) -> Result<Value, sqlx::Error> {
    json::parse(text).map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

macro_rules! approval_columns {
    () => {
        r#"a.id, a.revision, a.kind, a.approved_by, to_char(a.approved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'), a.supersedes, a.change::text, a.reason"#
    };
}

const GET_REVISION: &str =
    "SELECT aggregate::text FROM rent_reference_revision WHERE revision = $1";
const APPROVED_REVISION: &str = "SELECT v.aggregate::text FROM rent_reference_approval a JOIN rent_reference_revision v USING (revision) WHERE a.revision = $1";
const CURRENT_APPROVED: &str = concat!(
    "SELECT ",
    approval_columns!(),
    ", v.aggregate::text FROM rent_reference_approval a JOIN rent_reference_revision v USING (revision) ORDER BY a.approved_at DESC, a.id DESC LIMIT 1"
);
const HISTORY: &str = concat!(
    "SELECT ",
    approval_columns!(),
    " FROM rent_reference_approval a ORDER BY a.approved_at DESC, a.id DESC LIMIT $1"
);
/// The time is that of this statement, as without a transaction: with the default, the start of the transaction, an approval that waited
/// would stand before the one it supersedes.
const INSERT_APPROVAL: &str = concat!(
    "INSERT INTO rent_reference_approval AS a (revision, kind, approved_by, supersedes, change, reason, approved_at) VALUES ($1,$2,$3,$4,$5::jsonb,$6,statement_timestamp()) RETURNING ",
    approval_columns!()
);

type CurrentRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
);

fn to_current(row: CurrentRow) -> Result<(Value, Approval), sqlx::Error> {
    let (id, revision, kind, by, at, supersedes, change, reason, aggregate) = row;
    let approval = to_approval((id, revision, kind, by, at, supersedes, change, reason))?;
    Ok((stored(&aggregate)?, approval))
}

/// Stores a computed revision and says whether it was new. The same contents are the same revision.
///
/// # Errors
/// [`StoreError::DoesNotVerify`] for an aggregate that does not verify; a database error.
pub async fn save_revision(db: &Db, agg: &Value, actor: &str) -> Result<bool, StoreError> {
    let problems = verify_aggregate(agg).map_err(|_| StoreError::Unreadable)?;
    if let Some(problem) = problems.into_iter().next() {
        return Err(StoreError::DoesNotVerify(problem));
    }
    let digest = digest_of(agg);
    // A missing member is NULL, which the columns refuse, as they refuse JavaScript's `undefined`.
    let revision = member_text(agg.get("revision"));
    let as_of = member_text(agg.get("period").and_then(|p| p.get("asOf")));
    let rules_version = member_text(agg.get("rulesVersion"));
    let aggregate = json::stringify(agg).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let actor = actor.to_owned();
    let writer = db.clone();
    db.run_to_end(async move {
        let done = sqlx::query(
            "INSERT INTO rent_reference_revision (revision, digest, as_of, rules_version, aggregate, created_by) VALUES ($1,$2,$3::date,$4::int4,$5::jsonb,$6) ON CONFLICT (revision) DO NOTHING",
        )
        .bind(revision)
        .bind(digest)
        .bind(as_of)
        .bind(rules_version)
        .bind(aggregate)
        .bind(actor)
        .execute(writer.one_write())
        .await?;
        Ok(done.rows_affected() > 0)
    })
    .await
}

fn member_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => n.as_f64().map(number::to_string),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

async fn one_aggregate(
    db: &Db,
    sql: &'static str,
    revision: Option<&str>,
) -> Result<Option<Value>, Error> {
    let mut query = sqlx::query_scalar::<_, String>(sql);
    if let Some(revision) = revision {
        query = query.bind(revision);
    }
    let text = query.fetch_optional(db).await.map_err(DbError::from)?;
    Ok(text
        .as_deref()
        .map(stored)
        .transpose()
        .map_err(DbError::from)?)
}

/// The aggregate of one stored revision, approved or not.
///
/// # Errors
/// A database error.
pub async fn get_revision(db: &Db, revision: &str) -> Result<Option<Value>, Error> {
    one_aggregate(db, GET_REVISION, Some(revision)).await
}

/// The newest stored revision.
///
/// # Errors
/// A database error.
pub async fn latest_revision(db: &Db) -> Result<Option<Value>, Error> {
    one_aggregate(
        db,
        "SELECT aggregate::text FROM rent_reference_revision ORDER BY created_at DESC, revision DESC LIMIT 1",
        None,
    )
    .await
}

/// An approved revision by id, so that an old citation can still be reproduced. `None` when not approved.
///
/// # Errors
/// A database error.
pub async fn approved_revision(db: &Db, revision: &str) -> Result<Option<Value>, Error> {
    one_aggregate(db, APPROVED_REVISION, Some(revision)).await
}

/// The revision the public page shows, with its approval. `None` until a person approves one.
///
/// # Errors
/// A database error.
pub async fn current_approved(db: &Db) -> Result<Option<(Value, Approval)>, Error> {
    let row = sqlx::query_as::<_, CurrentRow>(CURRENT_APPROVED)
        .fetch_optional(db)
        .await
        .map_err(DbError::from)?;
    Ok(row.map(to_current).transpose().map_err(DbError::from)?)
}

/// Every approval, newest first. TypeScript's default limit is 50; it is held to 1..=200.
///
/// # Errors
/// A database error.
pub async fn approval_history(db: &Db, limit: i64) -> Result<Vec<Approval>, Error> {
    let rows = sqlx::query_as::<_, ApprovalRow>(HISTORY)
        .bind(limit.clamp(1, 200))
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    Ok(rows
        .into_iter()
        .map(to_approval)
        .collect::<Result<_, _>>()
        .map_err(DbError::from)?)
}

/// The parts of a stored aggregate that `describe_change` reads.
fn typed(agg: &Value) -> Option<RefAggregate> {
    let part = |key: &str| agg.get(key).cloned();
    Some(RefAggregate {
        schema: part("schema")?,
        revision: part("revision")?.as_str()?.to_owned(),
        rules_version: part("rulesVersion")?.as_f64()?,
        floor: part("floor")?.as_f64()?,
        period: part("period")?,
        supply: part("supply")?,
        city: serde_json::from_value(part("city")?).ok()?,
        districts: serde_json::from_value(part("districts")?).ok()?,
        sources: serde_json::from_value(part("sources")?).ok()?,
    })
}

fn as_of(agg: &Value) -> Option<&str> {
    agg.get("period")?.get("asOf")?.as_str()
}

/// A person approves a revision. The first approval is `initial`; every later one is a `correction` that says why and records what
/// changed. Of two approvals of one revision the second fails on the unique column.
///
/// # Errors
/// A database error. A refusal is the inner `Err`.
pub async fn approve_revision(
    db: &Db,
    revision: &str,
    actor: &str,
    reason: Option<&str>,
) -> Result<Result<Approval, ApproveError>, StoreError> {
    let wanted = revision.to_owned();
    let actor = actor.to_owned();
    let reason = text::trim(reason.unwrap_or("")).to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            let found = sqlx::query_scalar::<_, String>(GET_REVISION)
                .bind(wanted)
                .fetch_optional(&mut **tx)
                .await?;
            let Some(found) = found else {
                return Ok(Err(ApproveError::UnknownRevision));
            };
            let agg = stored(&found)?;
            if !verify_aggregate(&agg)
                .map_err(|_| StoreError::Unreadable)?
                .is_empty()
            {
                return Ok(Err(ApproveError::DoesNotVerify));
            }
            let current = sqlx::query_as::<_, CurrentRow>(CURRENT_APPROVED)
                .fetch_optional(&mut **tx)
                .await?
                .map(to_current)
                .transpose()?;
            let id = member_text(agg.get("revision"));
            let current_id = current
                .as_ref()
                .and_then(|(cur, _)| member_text(cur.get("revision")));
            if current.is_some() && current_id == id {
                return Ok(Err(ApproveError::AlreadyApproved));
            }
            let approved = sqlx::query_scalar::<_, String>(APPROVED_REVISION)
                .bind(id.clone())
                .fetch_optional(&mut **tx)
                .await?;
            if approved.is_some() {
                return Ok(Err(ApproveError::AlreadyApproved));
            }
            if let Some((cur, _)) = &current {
                if let (Some(new), Some(old)) = (as_of(&agg), as_of(cur))
                    && compare_utf16(new, old).is_lt()
                {
                    return Ok(Err(ApproveError::NotNewer));
                }
                if text::utf16_len(&reason) < MIN_REASON {
                    return Ok(Err(ApproveError::ReasonRequired));
                }
            }
            let change = match &current {
                Some((cur, _)) => {
                    let (Some(prev), Some(next)) = (typed(cur), typed(&agg)) else {
                        return Err(StoreError::Unreadable);
                    };
                    json::stringify(&describe_change(&prev, &next))
                        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?
                }
                None => "{}".to_owned(),
            };
            let row = sqlx::query_as::<_, ApprovalRow>(INSERT_APPROVAL)
                .bind(id)
                .bind(if current.is_some() {
                    "correction"
                } else {
                    "initial"
                })
                .bind(actor)
                .bind(current_id)
                .bind(change)
                .bind(reason)
                .fetch_one(&mut **tx)
                .await?;
            Ok(Ok(to_approval(row)?))
        })
    })
    .await
}

#[cfg(test)]
#[path = "rent_reference_store_tests.rs"]
mod tests;
