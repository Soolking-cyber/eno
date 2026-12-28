//! `src/lib/compliance/audit.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
//!
//! The chain of what was decided. TypeScript and Rust write one chain while both run, so the hash must have the same bytes in both.
#![warn(unused, clippy::all, clippy::todo)]

use std::vec::IntoIter;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_db::{DbError, DbTime, LockKey, Tx, sqlx};
use eno_rules::audit::{self, Json};
use js_compat::{date, number};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectType {
    Profile,
    Listing,
    Seller,
    Consent,
}

impl SubjectType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Listing => "listing",
            Self::Seller => "seller",
            Self::Consent => "consent",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorType {
    User,
    Admin,
    Authority,
    System,
}

impl ActorType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Admin => "admin",
            Self::Authority => "authority",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AuditInput<'a> {
    pub actor_type: ActorType,
    pub actor_id: Option<&'a str>,
    pub actor_ip: Option<&'a str>,
    /// `identity.verified`, `listing.taken_down`, …
    pub action: &'a str,
    pub subject_type: SubjectType,
    pub subject_id: &'a str,
    pub detail: &'a Value,
    pub legal_basis: Option<LegalBasisKey>,
}

/// The numbers of a value as JavaScript writes them, in the order [`borrowed`] meets them.
fn numbers(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Number(n) => out.push(number::to_string(n.as_f64().unwrap_or(f64::NAN))),
        Value::Array(items) => items.iter().for_each(|item| numbers(item, out)),
        Value::Object(map) => map.values().for_each(|item| numbers(item, out)),
        _ => {}
    }
}

fn borrowed<'a>(value: &'a Value, numbers: &mut IntoIter<&'a str>) -> Json<'a> {
    match value {
        Value::Null => Json::Null,
        Value::Bool(yes) => Json::Bool(*yes),
        Value::Number(_) => numbers.next().map_or(Json::Null, Json::Number),
        Value::String(text) => Json::Text(text),
        Value::Array(items) => {
            Json::List(items.iter().map(|item| borrowed(item, numbers)).collect())
        }
        Value::Object(map) => Json::Object(
            map.iter()
                .map(|(name, item)| (name.as_str(), borrowed(item, numbers)))
                .collect(),
        ),
    }
}

fn with_json<T>(value: &Value, then: impl FnOnce(Json<'_>) -> T) -> T {
    let mut texts = Vec::new();
    numbers(value, &mut texts);
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    then(borrowed(value, &mut texts.into_iter()))
}

/// One text for one value, whatever the order of its names.
#[must_use]
pub fn canonical_json(v: &Value) -> String {
    with_json(v, |json| audit::canonical_json(&json))
}

/// SHA-256 in small hexadecimal digits over the hash of the row before and everything this row says.
#[must_use]
pub fn compute_row_hash(prev: Option<&str>, row: &AuditInput<'_>, at: DbTime) -> String {
    let occurred_at = date::to_iso_string(at.millis() as f64).unwrap_or_default();
    let text = with_json(row.detail, |detail| {
        audit::hash_input(
            prev,
            audit::Row {
                occurred_at: &occurred_at,
                actor_type: row.actor_type.as_str(),
                actor_id: row.actor_id,
                actor_ip: row.actor_ip,
                action: row.action,
                subject_type: row.subject_type.as_str(),
                subject_id: row.subject_id,
                detail,
                legal_basis: row.legal_basis.map(LegalBasisKey::as_str),
            },
        )
    });
    let digest = Sha256::digest(text);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Adds a row in the caller's transaction, so what happened and its record are written together or not at all. One writer at a time: the
/// lock is held to the end of the transaction.
pub async fn append_audit(tx: &mut Tx<'_>, row: AuditInput<'_>) -> Result<(), DbError> {
    tx.lock(&LockKey::text("compliance_audit")).await?;
    let prev: Option<String> =
        sqlx::query_scalar(r#"SELECT "rowHash" FROM compliance_audit ORDER BY id DESC LIMIT 1"#)
            .fetch_optional(&mut **tx)
            .await?;
    let at = DbTime::now();
    let hash = compute_row_hash(prev.as_deref(), &row, at);
    sqlx::query(
        r#"INSERT INTO compliance_audit ("occurredAt", "actorType", "actorId", "actorIp", action, "subjectType", "subjectId", detail,
               "legalBasis", "prevHash", "rowHash")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8::text::jsonb, $9, $10, $11)"#,
    )
    .bind(at)
    .bind(row.actor_type.as_str())
    .bind(row.actor_id)
    .bind(row.actor_ip)
    .bind(row.action)
    .bind(row.subject_type.as_str())
    .bind(row.subject_id)
    .bind(canonical_json(row.detail))
    .bind(row.legal_basis.map(LegalBasisKey::as_str))
    .bind(prev)
    .bind(hash)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// [`append_audit`] for what a person chose for themselves: the same line in the same chain, through functions that let this service's login
/// write such lines only (scripts/rust-login-own-writes.sql). They write no address, no basis in law, and `user` as who acted.
pub async fn append_choice(tx: &mut Tx<'_>, choice: Choice<'_>) -> Result<(), DbError> {
    tx.lock(&LockKey::text("compliance_audit")).await?;
    let prev: Option<String> = sqlx::query_scalar("SELECT public.audit_chain_head()")
        .fetch_one(&mut **tx)
        .await?;
    let at = DbTime::now();
    let row = choice.row();
    let hash = compute_row_hash(prev.as_deref(), &row, at);
    sqlx::query("SELECT public.audit_append_choice($1, $2, $3, $4, $5, $6::text::jsonb, $7, $8)")
        .bind(at)
        .bind(row.actor_id)
        .bind(row.action)
        .bind(row.subject_type.as_str())
        .bind(row.subject_id)
        .bind(canonical_json(row.detail))
        .bind(prev)
        .bind(hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A line of [`append_choice`]. `actor`: the account, where somebody is signed in.
#[derive(Clone, Copy, Debug)]
pub struct Choice<'a> {
    pub actor: Option<&'a str>,
    pub action: &'a str,
    pub subject_type: SubjectType,
    pub subject: &'a str,
    pub detail: &'a Value,
}

impl<'a> Choice<'a> {
    #[must_use]
    pub const fn row(self) -> AuditInput<'a> {
        AuditInput {
            actor_type: ActorType::User,
            actor_id: self.actor,
            actor_ip: None,
            action: self.action,
            subject_type: self.subject_type,
            subject_id: self.subject,
            detail: self.detail,
            legal_basis: None,
        }
    }
}

#[cfg(test)]
#[path = "shared_lib_3_tests.rs"]
mod tests;
