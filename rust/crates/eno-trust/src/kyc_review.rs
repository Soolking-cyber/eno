//! `src/lib/kyc/review.ts`; unit `area:admin-identity#2`, note `area-admin-identity-2.md`.
//!
//! The human half of the identity check, and the only place where a case becomes `verified`: the queue of a reviewer, the decision on one
//! case, the correction of a verified record and fresh links to the two pictures. Passport data and a legal gate: ⛔ the order of the checks
//! is part of the behaviour.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use eno_base::{
    compliance_account_state::VerificationStatus, edition::Edition,
    payments_eligibility::iso_alpha3,
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbErrorKind, DbTime, Isolation, Tx, TxOptions, sqlx::PgExecutor};
use eno_fetch::storage::Storage;
use futures_util::future::try_join_all;
use js_compat::{json, text};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::business_verification_store::{
    Presence, sign_verification_doc, verification_doc_exists,
};
use crate::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use crate::compliance_derive_verification::start_of_ict_day;
use crate::compliance_recompute_verification::{IdentitySideEffects, recompute_verification};
use crate::compliance_subject_hash::{HashError, hmac_subject, subject_hash_equals};
use crate::emails_identity_verification::{IdentityOutcome, Tier as NoticeTier};
use crate::identity_verify_decision::{
    Assurance, HumanReview, RejectReason, Status, Tier, TierBInput, decide_tier_b, parse_iso_date,
};
use crate::kyc_identity::{address_verifying_sources, iso_nationality};
use crate::kyc_notify_outcome::{OutcomeDetail, notify_identity_outcome};
use crate::kyc_on_verified::provision_within_budget;
use crate::kyc_passport_number::passport_number_shape;
use crate::kyc_person_gate::KycConfig;
use crate::kyc_store::owns_kyc_path;

/// How long a link opens a picture, in seconds. Links are made for each request and never stored.
const REVIEW_URL_TTL: u32 = 600;
const ICT_MS: i64 = 7 * 60 * 60 * 1000;
/// Who says where somebody lives when an admin read it off a document.
const ADMIN_SOURCE: &str = "admin_document_review";
/// A reviewer's note is cut to this many UTF-16 units.
const NOTE_UNITS: usize = 500;
/// `evidence` is written whole each time, so the list of corrections in it has an end. The log that lasts is the audit chain.
const CORRECTIONS_KEPT: usize = 20;

/// The nationality codes of ICAO 9303 that are not ISO alpha-3: a camera may have filed a passport under one of them too.
const ICAO_ONLY_ISSUERS: [&str; 17] = [
    "D", "GBD", "GBN", "GBO", "GBP", "GBS", "UNO", "UNA", "UNK", "EUE", "RKS", "XXA", "XXB", "XXC",
    "XXX", "XOM", "XPO",
];

/// Links to the two pictures of a case. A picture that cannot be shown is `None`.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Captures {
    pub document_url: Option<String>,
    pub selfie_url: Option<String>,
}

/// Whoever has a link sees a passport: it must not reach a log.
impl std::fmt::Debug for Captures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Captures").finish_non_exhaustive()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KycQueueItem {
    pub id: String,
    /// `A` a Vietnamese CCCD, `B` a passport: other checks apply to each.
    pub tier: String,
    pub profile_id: Option<Uuid>,
    pub full_name: Option<String>,
    pub nationality: Option<String>,
    /// The issuing state, where the nationality could not be read: a help for the reviewer, not a nationality.
    pub nationality_suggested: Option<Value>,
    /// ⛔ `None` is "nobody knows", for a case from before this was recorded, and not `false`.
    pub nationality_from_mrz: Option<bool>,
    /// What the machine-readable lines said otherwise than the applicant typed.
    pub read_disagreement: Option<Value>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub account_name: Option<String>,
    pub document_expires_at: Option<DbTime>,
    pub submitted_at: DbTime,
    pub method: String,
    pub document_url: Option<String>,
    pub selfie_url: Option<String>,
    pub checks_passed: Value,
}

/// It names a person or holds a secret: neither may reach a log.
impl std::fmt::Debug for KycQueueItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KycQueueItem").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reviewed {
    Verified,
    Rejected,
}

impl Reviewed {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewRefusal {
    NotFound,
    /// Somebody else was first, or the person deleted their account.
    NotPending,
    /// ⚠️ The case is decided all the same, as a refusal: the document no longer lasts long enough.
    ExpiredAtReview,
    /// The document belongs to a verified person on another account.
    DuplicateIdentity,
    /// The person's own record of this document still stands.
    IdentityConflict,
    StillPending,
    EvidenceUnavailable,
    NationalityInvalid,
    NumberRequired,
    NumberMismatch,
    ExpiryRequired,
    /// The storage is unwell. Nothing was changed.
    Failed,
}

impl ReviewRefusal {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NotPending => "not_pending",
            Self::ExpiredAtReview => "expired_at_review",
            Self::DuplicateIdentity => "duplicate_identity",
            Self::IdentityConflict => "identity_conflict",
            Self::StillPending => "still_pending",
            Self::EvidenceUnavailable => "evidence_unavailable",
            Self::NationalityInvalid => "nationality_invalid",
            Self::NumberRequired => "number_required",
            Self::NumberMismatch => "number_mismatch",
            Self::ExpiryRequired => "expiry_required",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone)]
pub struct ReviewInput {
    pub verification_id: String,
    /// The reviewer's email.
    pub admin: String,
    pub decision: Decision,
    pub note: Option<String>,
    /// `None` leaves the nationality as it is, an empty text clears it. Not read on a refusal.
    pub nationality: Option<String>,
    /// As the reviewer reads them off the picture, for `passport_manual`: there nothing but the applicant's typing stands behind them.
    pub passport_number: Option<String>,
    pub document_expiry: Option<String>,
    pub now: DbTime,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for ReviewInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewInput").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionRefusal {
    /// Also a record whose person deleted their account.
    NotFound,
    NotVerified,
    NationalityInvalid,
    ResidenceInvalid,
    /// The payment provider said where the person lives, and only it may take that back.
    ResidenceProviderOwned,
    NoteRequired,
    /// Somebody else wrote the record at the same moment.
    Conflict,
}

impl CorrectionRefusal {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NotVerified => "not_verified",
            Self::NationalityInvalid => "nationality_invalid",
            Self::ResidenceInvalid => "residence_invalid",
            Self::ResidenceProviderOwned => "residence_provider_owned",
            Self::NoteRequired => "note_required",
            Self::Conflict => "conflict",
        }
    }
}

/// `None` leaves a field as it is, an empty text clears it.
#[derive(Clone)]
pub struct CorrectionInput {
    pub verification_id: String,
    pub admin: String,
    pub nationality: Option<String>,
    pub residence_country: Option<String>,
    pub note: String,
    pub now: DbTime,
}

/// It speaks of a person, which must not reach a log.
impl std::fmt::Debug for CorrectionInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CorrectionInput").finish_non_exhaustive()
    }
}

/// Why the work ended early: an answer for the reviewer, or a failure.
enum Stop<R> {
    Refused(R),
    Failed(Error),
}

impl From<ReviewRefusal> for Stop<ReviewRefusal> {
    fn from(code: ReviewRefusal) -> Self {
        Self::Refused(code)
    }
}

impl From<CorrectionRefusal> for Stop<CorrectionRefusal> {
    fn from(code: CorrectionRefusal) -> Self {
        Self::Refused(code)
    }
}

impl<R> From<Error> for Stop<R> {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl<R> From<DbError> for Stop<R> {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl<R> From<HashError> for Stop<R> {
    fn from(error: HashError) -> Self {
        Self::Failed(Error::Other(error.to_string()))
    }
}

fn answer<T, R>(result: Result<T, Stop<R>>) -> Result<Result<T, R>, Error> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(Stop::Refused(code)) => Ok(Err(code)),
        Err(Stop::Failed(error)) => Err(error),
    }
}

/// The JSON of `evidence`. ⛔ Never read into a type of its own: names nobody here knows must survive the next write.
struct Evidence(Map<String, Value>);

impl Evidence {
    fn read(stored: Option<&str>) -> Result<Self, Error> {
        let value = stored.map(json::parse).transpose()?;
        Ok(Self(match value {
            Some(Value::Object(names)) => names,
            _ => Map::new(),
        }))
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    /// A text that is there and not empty.
    fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_str().filter(|text| !text.is_empty())
    }

    fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.0.insert(name.to_owned(), value.into());
    }

    fn set_note(&mut self, note: Option<&str>) {
        if let Some(note) = note.filter(|note| !note.is_empty()) {
            self.set("reviewerNote", text::utf16_truncate(note, NOTE_UNITS));
        }
    }

    /// The day the reviewer read off the picture. The applicant's own stays in `decisionInput`.
    fn set_expiry(&mut self, reviewed: Option<&str>) {
        if let Some(day) = reviewed {
            self.set("reviewedExpiry", day);
        }
    }

    fn to_json(&self) -> Result<String, Error> {
        Ok(json::stringify(&self.0)?)
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct QueueRow {
    id: String,
    tier: String,
    profile_id: Option<Uuid>,
    full_name: Option<String>,
    nationality: Option<String>,
    document_expires_at: Option<DbTime>,
    submitted_at: DbTime,
    method: String,
    evidence: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    display_name: Option<String>,
}

/// The columns by name: the login of the service may not read the others. The condition is [`KYC_QUEUE_WHERE`][crate::kyc_queue_where],
/// written out because a statement is a literal; a test holds the two together.
const QUEUE: &str = r#"SELECT v.id, v.tier, v."profileId", v."fullName", v.nationality, v."documentExpiresAt", v."submittedAt", v.method,
           v.evidence::text AS evidence, p.email, p.phone, p."displayName"
    FROM (SELECT id, tier, "profileId", "fullName", nationality, "documentExpiresAt", "submittedAt", method, evidence
          FROM identity_verifications WHERE status = 'pending' AND "profileId" IS NOT NULL ORDER BY "submittedAt", id LIMIT $1) v
    LEFT JOIN "Profile" p ON p.id = v."profileId"
    ORDER BY v."submittedAt", v.id"#;

/// Every case that waits, both tiers, the oldest first, with its links. At most 200; TypeScript asks for 50 where nothing is said.
///
/// ⛔ For an admin only, and never cached: the answer opens pictures of passports.
pub async fn list_kyc_queue(ctx: &Cx, limit: i64) -> Result<Vec<KycQueueItem>, Error> {
    let rows: Vec<QueueRow> = sqlx::query_as(QUEUE)
        .bind(limit.min(200))
        .fetch_all(&ctx.db)
        .await
        .map_err(DbError::from)?;
    let storage = ctx.storage.as_ref();
    try_join_all(rows.into_iter().map(|row| queue_item(storage, row))).await
}

async fn queue_item(storage: Option<&Storage>, row: QueueRow) -> Result<KycQueueItem, Error> {
    let evidence = Evidence::read(row.evidence.as_deref())?;
    let links = captures(storage, row.profile_id, &evidence).await?;
    let kept = |name| evidence.get(name).cloned();
    // `evidence.challengeCode` is left out on purpose: no applicant is shown a code any more.
    Ok(KycQueueItem {
        id: row.id,
        tier: row.tier,
        profile_id: row.profile_id,
        full_name: row.full_name,
        nationality: row.nationality,
        nationality_suggested: kept("nationalitySuggested"),
        nationality_from_mrz: evidence.get("nationalityFromMrz").and_then(Value::as_bool),
        read_disagreement: kept("readDisagreement"),
        email: row.email,
        phone: row.phone,
        account_name: row.display_name,
        document_expires_at: row.document_expires_at,
        submitted_at: row.submitted_at,
        method: row.method,
        document_url: links.document_url,
        selfie_url: links.selfie_url,
        checks_passed: kept("checksPassed").unwrap_or_else(|| json!([])),
    })
}

/// The two links of one waiting case again, because they end after ten minutes. Both `None` when no such case waits.
///
/// ⛔ By the id of the case and never by a path: a path from the caller would open the whole bucket.
pub async fn resign_kyc_captures(ctx: &Cx, id: &str) -> Result<Captures, Error> {
    let row: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        r#"SELECT "profileId", evidence::text FROM identity_verifications WHERE id = $1 AND status = 'pending'"#,
    )
    .bind(id)
    .fetch_optional(&ctx.db)
    .await
    .map_err(DbError::from)?;
    let Some((profile, evidence)) = row else {
        return Ok(Captures::default());
    };
    let evidence = Evidence::read(evidence.as_deref())?;
    captures(ctx.storage.as_ref(), profile, &evidence).await
}

async fn captures(
    storage: Option<&Storage>,
    profile: Option<Uuid>,
    evidence: &Evidence,
) -> Result<Captures, Error> {
    Ok(Captures {
        document_url: sign_owned(storage, profile, evidence.text("documentPath")).await?,
        selfie_url: sign_owned(storage, profile, evidence.text("selfiePath")).await?,
    })
}

/// ⛔ The one place that turns a stored path into a link, so it asks again whose picture it is and does not trust the row.
async fn sign_owned(
    storage: Option<&Storage>,
    profile: Option<Uuid>,
    path: Option<&str>,
) -> Result<Option<String>, Error> {
    let (Some(profile), Some(path)) = (profile, path) else {
        return Ok(None);
    };
    if !owns_kyc_path(&profile.to_string(), path, None) {
        return Ok(None);
    }
    // TypeScript throws here too: an empty queue would hide the fault.
    let storage = storage.ok_or_else(|| Error::Other("no login for files is set".to_owned()))?;
    Ok(sign_verification_doc(storage, path, REVIEW_URL_TTL).await)
}

/// The Vietnamese calendar day of a stored moment. ⛔ Not the day in UTC, which is the one before.
fn ict_date(at: DbTime) -> Option<String> {
    let mut iso = DbTime::from_millis(at.millis() + ICT_MS)?.to_string();
    iso.truncate(10);
    Some(iso)
}

/// ⛔ The conditions of the UPDATE decide a race, not an earlier read: only one of two reviewers finds the case still waiting. The profile
/// is gone in the moment an account is erased, and then nothing about the person may be written back.
async fn reject_once(
    db: &Db,
    id: &str,
    input: &ReviewInput,
    reason: &str,
    evidence: &Evidence,
) -> Result<bool, Error> {
    let written = sqlx::query(
        r#"UPDATE identity_verifications SET status = 'rejected', "decidedAt" = $2, "decidedBy" = $3, "rejectReason" = $4,
               evidence = $5::text::jsonb
           WHERE id = $1 AND status = 'pending' AND "profileId" IS NOT NULL"#,
    )
    .bind(id)
    .bind(input.now)
    .bind(&input.admin)
    .bind(reason)
    .bind(evidence.to_json()?)
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    Ok(written.rows_affected() == 1)
}

#[derive(Clone)]
struct Approval {
    id: String,
    admin: String,
    now: DbTime,
    assurance: Option<&'static str>,
    /// `None`: the column stays as it is.
    expires: Option<DbTime>,
    /// `None`: the column stays as it is.
    nationality: Option<Option<&'static str>>,
    evidence: String,
}

impl Approval {
    /// As [`reject_once`]. ⛔ One UPDATE for everything: a nationality written on its own would also change the case of the reviewer who
    /// lost the race.
    async fn write(&self, db: impl PgExecutor<'_>) -> Result<bool, DbError> {
        let written = sqlx::query(
            r#"UPDATE identity_verifications SET status = 'verified', "decidedAt" = $2, "decidedBy" = $3, "assuranceLevel" = $4,
                   "documentExpiresAt" = coalesce($5, "documentExpiresAt"),
                   nationality = CASE WHEN $6 THEN $7::bpchar ELSE nationality END, evidence = $8::text::jsonb
               WHERE id = $1 AND status = 'pending' AND "profileId" IS NOT NULL"#,
        )
        .bind(&self.id)
        .bind(self.now)
        .bind(&self.admin)
        .bind(self.assurance)
        .bind(self.expires)
        .bind(self.nationality.is_some())
        .bind(self.nationality.flatten())
        .bind(&self.evidence)
        .execute(db)
        .await?;
        Ok(written.rows_affected() == 1)
    }
}

/// The database keeps one verified row for a document (`identity_subject_live_uniq`), and the row in the way decides the answer: that of
/// another account is a duplicate; the person's own, past its date (a renewed card keeps its number), makes room in the same transaction;
/// any other is a conflict.
async fn approve_once(
    db: &Db,
    profile: Uuid,
    subject_hash: &str,
    approval: Approval,
) -> Result<(), Stop<ReviewRefusal>> {
    let taken = |error: &DbError| error.kind() == DbErrorKind::UniqueViolation;
    match approval.write(db.one_write()).await {
        Ok(true) => return Ok(()),
        Ok(false) => return Err(ReviewRefusal::NotPending.into()),
        Err(error) if taken(&error) => {}
        Err(error) => return Err(error.into()),
    }
    let holder: Option<(String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT id, "profileId" FROM identity_verifications
           WHERE "subjectHash" = $1::bpchar AND status = 'verified' AND id <> $2 ORDER BY id LIMIT 1"#,
    )
    .bind(subject_hash)
    .bind(&approval.id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    let Some((holder, owner)) = holder else {
        return Err(ReviewRefusal::IdentityConflict.into());
    };
    if owner != Some(profile) {
        return Err(ReviewRefusal::DuplicateIdentity.into());
    }
    let today = start_of_ict_day(approval.now);
    let renewed = db.transaction(move |tx: &mut Tx<'_>| {
        Box::pin(async move {
            let retired = sqlx::query(
                r#"UPDATE identity_verifications SET status = 'expired'
                   WHERE id = $1 AND "profileId" = $2 AND status = 'verified' AND "documentExpiresAt" < $3"#,
            )
            .bind(holder)
            .bind(profile)
            .bind(today)
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
            if retired.rows_affected() == 0 {
                return Err(ReviewRefusal::IdentityConflict.into());
            }
            if !approval.write(&mut **tx).await? {
                return Err(ReviewRefusal::NotPending.into());
            }
            Ok(())
        })
    });
    match renewed.await {
        Err(Stop::Failed(Error::Db(error))) if taken(&error) => {
            Err(ReviewRefusal::IdentityConflict.into())
        }
        other => other,
    }
}

/// Whether one of these hashes is verified on another account. ⚠️ Not "in another row": who renews a document has an earlier one of their
/// own. A row whose account was erased does not count, as in the TypeScript.
async fn verified_elsewhere(db: &Db, hashes: &[String], profile: Uuid) -> Result<bool, DbError> {
    let clash: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM identity_verifications
           WHERE "subjectHash" = ANY($1::bpchar[]) AND status = 'verified' AND "profileId" <> $2 LIMIT 1"#,
    )
    .bind(hashes)
    .bind(profile)
    .fetch_optional(db)
    .await?;
    Ok(clash.is_some())
}

/// `Some(new value)` when the reviewer's word changes what is stored; `Err` for a code this app cannot judge.
fn nationality_change(
    asked: Option<&str>,
    stored: Option<&str>,
) -> Result<Option<Option<&'static str>>, ()> {
    let new = match asked {
        None => return Ok(None),
        Some("") => None,
        Some(code) => Some(iso_nationality(Some(code)).ok_or(())?),
    };
    Ok((new != stored).then_some(new))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct CaseRow {
    id: String,
    profile_id: Option<Uuid>,
    status: String,
    tier: String,
    full_name: Option<String>,
    subject_hash: String,
    nationality: Option<String>,
    document_expires_at: Option<DbTime>,
    method: String,
    evidence: Option<String>,
    display_name: Option<String>,
}

/// Approves or refuses one case. The decision is made again with the day of the review: a passport that was good enough when it was sent
/// may not be any more.
///
/// It runs to its end when the visitor leaves; otherwise a case could be decided and nobody told.
pub async fn review_kyc_case(
    ctx: Cx,
    fx: Arc<dyn IdentitySideEffects>,
    input: ReviewInput,
) -> Result<Result<Reviewed, ReviewRefusal>, Error> {
    let db = ctx.db.clone();
    let work = async move { review(&ctx, &*fx, &input).await };
    answer(db.run_to_end(work).await)
}

async fn review(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    input: &ReviewInput,
) -> Result<Reviewed, Stop<ReviewRefusal>> {
    use ReviewRefusal as No;
    let (db, now) = (&ctx.db, input.now);
    let row: Option<CaseRow> = sqlx::query_as(
        r#"SELECT v.id, v."profileId", v.status, v.tier, v."fullName", v."subjectHash", v.nationality, v."documentExpiresAt", v.method,
                  v.evidence::text AS evidence, p."displayName"
           FROM identity_verifications v LEFT JOIN "Profile" p ON p.id = v."profileId" WHERE v.id = $1"#,
    )
    .bind(&input.verification_id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    let row = row.ok_or(No::NotFound)?;
    if row.status != "pending" {
        return Err(No::NotPending.into());
    }
    let mut evidence = Evidence::read(row.evidence.as_deref())?;
    let (tier, notice_tier) = match row.tier.as_str() {
        "A" => (Tier::A, NoticeTier::A),
        _ => (Tier::B, NoticeTier::B),
    };

    if input.decision == Decision::Reject {
        evidence.set_note(input.note.as_deref());
        if !reject_once(db, &row.id, input, "manual", &evidence).await? {
            return Err(No::NotPending.into());
        }
        if let Some(profile) = row.profile_id {
            let detail = OutcomeDetail {
                reason: Some("manual".to_owned()),
                note: input.note.clone(),
                tier: notice_tier,
            };
            tell_refused(ctx, fx, profile, now, detail).await;
        }
        return Ok(Reviewed::Rejected);
    }

    // Nobody can vouch for pictures that cannot be shown. A refusal needs none, so this comes after it.
    let profile = row.profile_id.ok_or(No::EvidenceUnavailable)?;
    let owner = profile.to_string();
    let picture = |name| {
        let path = evidence.text(name);
        path.filter(|path| owns_kyc_path(&owner, path, None))
            .ok_or(No::EvidenceUnavailable)
    };
    check_pictures(
        ctx.storage.as_ref(),
        picture("documentPath")?,
        picture("selfiePath")?,
    )
    .await?;

    let mut reviewed_expiry = None;
    if row.method == "passport_manual" {
        let seen =
            passport_number_shape(input.passport_number.as_deref()).ok_or(No::NumberRequired)?;
        let hash = |issuer: Option<&str>| hmac_subject(&ctx.config, &seen, issuer);
        // The applicant's number was filed without an issuer.
        if !subject_hash_equals(&hash(None)?, &row.subject_hash) {
            return Err(No::NumberMismatch.into());
        }
        let day = input.document_expiry.as_deref();
        let midnight = parse_iso_date(day).ok_or(No::ExpiryRequired)?;
        reviewed_expiry = day.zip(DbTime::from_millis(midnight - ICT_MS));
        // Under every issuer: nothing the reviewer types may choose where to look.
        let issuers = [""]
            .iter()
            .chain(&ICAO_ONLY_ISSUERS)
            .chain(iso_alpha3())
            .copied();
        let hashes: Vec<String> = issuers
            .map(|issuer| hash(Some(issuer)))
            .collect::<Result<_, _>>()?;
        if verified_elsewhere(db, &hashes, profile).await? {
            return Err(No::DuplicateIdentity.into());
        }
    }
    let reviewed_day = reviewed_expiry.map(|(day, _)| day);

    // Again, although it was asked when the case came in: two accounts can wait with one passport. The second hash is where a typed
    // passport of the same number is filed.
    let mut hashes = vec![row.subject_hash.clone()];
    hashes.extend(evidence.text("anyIssuerHash").map(str::to_owned));
    if verified_elsewhere(db, &hashes, profile).await? {
        return Err(No::DuplicateIdentity.into());
    }

    let decision = {
        // What the decision was made on when the case came in. The other readings are for rows from before that was kept.
        let given = evidence.get("decisionInput");
        let given = |name: &str| given.and_then(|given| given.get(name));
        let said = |name: &str| given(name).and_then(Value::as_str);
        let name = row.full_name.as_deref().unwrap_or_default();
        let (first, last) = name.rsplit_once(' ').unwrap_or(("", name));
        let stored_day = row.document_expires_at.and_then(ict_date);
        decide_tier_b(&TierBInput {
            tier,
            surname: said("surname").unwrap_or(last),
            given_names: said("givenNames").unwrap_or(first),
            document_expiry: reviewed_day
                .or_else(|| said("documentExpiry"))
                .or(stored_day.as_deref()),
            mrz_valid: given("mrzValid")
                .and_then(Value::as_bool)
                .unwrap_or(row.method == "passport_mrz"),
            account_name: said("accountName")
                .or(row.display_name.as_deref())
                .unwrap_or(name),
            human_review: Some(HumanReview::Approved),
            now: now.millis(),
        })
    };
    match decision.status {
        Status::Verified => {}
        Status::Rejected => {
            // The seller hears the rule's reason and not the note: the reviewer pressed "approve".
            let reason = decision
                .reject_reason
                .map_or("expired", RejectReason::as_str);
            evidence.set_note(input.note.as_deref());
            evidence.set_expiry(reviewed_day);
            if !reject_once(db, &row.id, input, reason, &evidence).await? {
                return Err(No::NotPending.into());
            }
            let detail = OutcomeDetail {
                reason: Some(reason.to_owned()),
                note: None,
                tier: notice_tier,
            };
            tell_refused(ctx, fx, profile, now, detail).await;
            return Err(No::ExpiredAtReview.into());
        }
        Status::Pending => {
            tracing::error!(id = %row.id, "[kyc] decideTierB returned pending under humanReview:approved");
            return Err(No::StillPending.into());
        }
    }

    // A nationality that cannot be judged does not stand in the way of an approval; a wrong code from the reviewer does.
    let stored = row.nationality.as_deref();
    let nationality = nationality_change(input.nationality.as_deref(), stored)
        .map_err(|()| No::NationalityInvalid)?;
    evidence.set("checksPassedAtReview", decision.checks_passed);
    evidence.set_note(input.note.as_deref());
    // To confirm what was there is a fact worth keeping too.
    if nationality.is_some()
        || input
            .nationality
            .as_deref()
            .is_some_and(|code| !code.is_empty())
    {
        evidence.set("nationalitySource", "reviewer");
        evidence.set("nationalityConfirmedOnly", nationality.is_none());
        evidence.set("nationalityBefore", stored);
        evidence.set("nationalityAfter", nationality.unwrap_or(stored));
        evidence.set("nationalitySetBy", input.admin.as_str());
        evidence.set("nationalitySetAt", now.to_string());
    }
    evidence.set_expiry(reviewed_day);
    let approval = Approval {
        id: row.id,
        admin: input.admin.clone(),
        now,
        assurance: decision.assurance.map(Assurance::as_str),
        expires: reviewed_expiry.map(|(_, at)| at),
        nationality,
        evidence: evidence.to_json()?,
    };
    approve_once(db, profile, &row.subject_hash, approval).await?;

    // The case is decided by now; a failure here is told to the admin, as in the TypeScript.
    let status = recompute_verification(ctx, fx, profile, now).await?.status;
    // A revoked person stays revoked whatever was approved, and must not read that they are verified.
    if status == VerificationStatus::Verified {
        let detail = OutcomeDetail {
            reason: None,
            note: None,
            tier: notice_tier,
        };
        notify_identity_outcome(ctx, profile, IdentityOutcome::Approved, detail).await;
        provision_within_budget(profile);
    }
    Ok(Reviewed::Verified)
}

/// Whether both pictures are there and can be opened. ⛔ "Gone" and "the storage does not answer" are two answers: only after the first may
/// a reviewer refuse the person. So presence is asked before a link, which fails for both.
async fn check_pictures(
    storage: Option<&Storage>,
    document: &str,
    selfie: &str,
) -> Result<(), ReviewRefusal> {
    let storage = storage.ok_or(ReviewRefusal::Failed)?;
    let there = tokio::join!(
        verification_doc_exists(storage, document),
        verification_doc_exists(storage, selfie),
    );
    let there = [there.0, there.1];
    if there.contains(&Presence::Absent) {
        return Err(ReviewRefusal::EvidenceUnavailable);
    }
    if there.contains(&Presence::Unknown) {
        return Err(ReviewRefusal::Failed);
    }
    let links = tokio::join!(
        sign_verification_doc(storage, document, REVIEW_URL_TTL),
        sign_verification_doc(storage, selfie, REVIEW_URL_TTL),
    );
    links.0.and(links.1).map(drop).ok_or(ReviewRefusal::Failed)
}

/// After a refusal: the status first, so that the page the notice links to is right, and the notice in any case.
async fn tell_refused(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    profile: Uuid,
    now: DbTime,
    detail: OutcomeDetail,
) {
    if let Err(error) = recompute_verification(ctx, fx, profile, now).await {
        tracing::error!(at = "kyc.review.recompute", %profile, %error, "[kyc] recompute after a refusal failed");
    }
    notify_identity_outcome(ctx, profile, IdentityOutcome::Rejected, detail).await;
}

/// Corrects nationality or residence on a verified record. It never decides anything again: status, reviewer and day stay. `true`: something
/// was written.
///
/// It runs to its end when the visitor leaves.
pub async fn correct_verified_identity(
    ctx: Cx,
    input: CorrectionInput,
) -> Result<Result<bool, CorrectionRefusal>, Error> {
    let db = ctx.db.clone();
    let work = async move {
        match correct(&ctx, input).await {
            // Another transaction wrote the row; nothing of this one was saved.
            Err(Stop::Failed(Error::Db(error))) if error.is_retryable() => {
                Err(CorrectionRefusal::Conflict.into())
            }
            other => other,
        }
    };
    answer(db.run_to_end(work).await)
}

async fn correct(ctx: &Cx, mut input: CorrectionInput) -> Result<bool, Stop<CorrectionRefusal>> {
    input.note = text::trim(&input.note).to_owned();
    if input.note.is_empty() {
        return Err(CorrectionRefusal::NoteRequired.into());
    }
    let cfg = KycConfig::new(Edition::Marketplace, &ctx.config);
    // ⛔ `evidence` is read, added to and written whole. An erasure that empties it in between would be undone, and no condition on the
    // other columns sees that when they were empty before. Serializable ends one of the two.
    let options = TxOptions {
        isolation: Isolation::Serializable,
        ..TxOptions::default()
    };
    let corrected = ctx
        .db
        .transaction_with(options, move |tx| {
            Box::pin(async move { correct_in(tx, &cfg, &input).await })
        })
        .await?;
    if let Some(profile) = corrected {
        provision_within_budget(profile);
    }
    Ok(corrected.is_some())
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct RecordRow {
    id: String,
    profile_id: Option<Uuid>,
    status: String,
    full_name: Option<String>,
    nationality: Option<String>,
    residence_country: Option<String>,
    residence_source: Option<String>,
    evidence: Option<String>,
}

/// The person whose record changed, or `None` when there was nothing to write.
async fn correct_in(
    tx: &mut Tx<'_>,
    cfg: &KycConfig,
    input: &CorrectionInput,
) -> Result<Option<Uuid>, Stop<CorrectionRefusal>> {
    use CorrectionRefusal as No;
    let row: Option<RecordRow> = sqlx::query_as(
        r#"SELECT id, "profileId", status, "fullName", nationality, "residenceCountry", "residenceSource", evidence::text AS evidence
           FROM identity_verifications WHERE id = $1"#,
    )
    .bind(&input.verification_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(DbError::from)?;
    let row = row.ok_or(No::NotFound)?;
    if row.status != "verified" {
        return Err(No::NotVerified.into());
    }
    // An erased account: the row is kept as proof only, and nothing about the person may return to it.
    let profile = row.profile_id.ok_or(No::NotFound)?;

    let stored = row.nationality.as_deref();
    let nationality = nationality_change(input.nationality.as_deref(), stored)
        .map_err(|()| No::NationalityInvalid)?;
    let residence = residence_change(cfg, input.residence_country.as_deref(), &row)?;

    let (mut entry, mut fields) = (Map::new(), Vec::new());
    if let Some(after) = nationality {
        entry.insert("nationalityAfter".to_owned(), after.into());
        entry.insert("nationalityBefore".to_owned(), stored.into());
        fields.push("nationality");
    }
    if let Some(after) = residence {
        let mut keep =
            |name: &str, value: Option<&str>| entry.insert(name.to_owned(), value.into());
        keep("residenceAfter", after);
        keep("residenceBefore", row.residence_country.as_deref());
        keep("residenceSourceBefore", row.residence_source.as_deref());
        fields.extend(["residenceCountry", "residenceSource"]);
    }
    if fields.is_empty() {
        return Ok(None);
    }
    entry.insert("by".to_owned(), input.admin.as_str().into());
    entry.insert("at".to_owned(), input.now.to_string().into());
    let note = text::utf16_truncate(&input.note, NOTE_UNITS);
    entry.insert("note".to_owned(), note.into());

    let mut evidence = Evidence::read(row.evidence.as_deref())?;
    let before = evidence.get("corrections").and_then(Value::as_array);
    let mut corrections = before.cloned().unwrap_or_default();
    corrections.push(entry.into());
    corrections.drain(..corrections.len().saturating_sub(CORRECTIONS_KEPT));
    evidence.set("corrections", corrections);

    let written = sqlx::query(
        r#"UPDATE identity_verifications SET
               nationality = CASE WHEN $2 THEN $3::bpchar ELSE nationality END,
               "residenceCountry" = CASE WHEN $4 THEN $5::bpchar ELSE "residenceCountry" END,
               "residenceSource" = CASE WHEN $4 THEN $6 ELSE "residenceSource" END,
               evidence = $7::text::jsonb
           WHERE id = $1 AND status = 'verified' AND "profileId" = $8 AND "fullName" IS NOT DISTINCT FROM $9
             AND nationality IS NOT DISTINCT FROM $10::bpchar AND "residenceCountry" IS NOT DISTINCT FROM $11::bpchar
             AND "residenceSource" IS NOT DISTINCT FROM $12"#,
    )
    .bind(&row.id)
    .bind(nationality.is_some())
    .bind(nationality.flatten())
    .bind(residence.is_some())
    .bind(residence.flatten())
    .bind(residence.flatten().map(|_| ADMIN_SOURCE))
    .bind(evidence.to_json()?)
    .bind(profile)
    .bind(&row.full_name)
    .bind(&row.nationality)
    .bind(&row.residence_country)
    .bind(&row.residence_source)
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;
    if written.rows_affected() != 1 {
        return Err(No::Conflict.into());
    }

    // ⛔ Which fields, never their values or the note: nothing in this log can be erased.
    let detail = json!({ "verificationId": row.id, "fields": fields });
    let subject = profile.to_string();
    append_audit(
        tx,
        AuditInput {
            actor_type: ActorType::Admin,
            actor_id: Some(&input.admin),
            actor_ip: None,
            action: "identity.corrected",
            subject_type: SubjectType::Profile,
            subject_id: &subject,
            detail: &detail,
            legal_basis: None,
        },
    )
    .await?;
    Ok(Some(profile))
}

/// `Some(new country)` when country and source are written. A source that counts is never replaced by a weaker one while the country stays,
/// and never cleared.
fn residence_change(
    cfg: &KycConfig,
    asked: Option<&str>,
    row: &RecordRow,
) -> Result<Option<Option<&'static str>>, CorrectionRefusal> {
    let Some(asked) = asked else { return Ok(None) };
    let source = row.residence_source.as_deref().unwrap_or_default();
    let source = text::to_lower_case(text::trim(source));
    let counts = || address_verifying_sources(cfg).contains(source.as_str());
    if asked.is_empty() {
        if counts() {
            return Err(CorrectionRefusal::ResidenceProviderOwned);
        }
        let any = row.residence_country.is_some() || row.residence_source.is_some();
        return Ok(any.then_some(None));
    }
    // ⚠️ Not `iso_nationality`: Germany's `D` belongs to passports, not to a residence.
    let asked = text::to_upper_case(text::trim(asked));
    let known = iso_alpha3().iter().copied().find(|iso| *iso == asked);
    let country = known.ok_or(CorrectionRefusal::ResidenceInvalid)?;
    let write =
        row.residence_country.as_deref() != Some(country) || (source != ADMIN_SOURCE && !counts());
    Ok(write.then_some(Some(country)))
}

#[cfg(test)]
#[path = "kyc_review_tests.rs"]
mod tests;
