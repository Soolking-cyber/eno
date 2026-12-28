//! `src/lib/kyc/service.ts`; unit `area:seller#2`, note `area-seller-2.md`.
//!
//! The one place that files an identity for review. ⛔ It never verifies: the case waits for a person (`kyc_review.rs`).
//!
//! What the seller can put right in the form is refused first and costs nothing. Everything after that costs the challenge. The number of the document is never stored, only its keyed hash.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::ops::RangeInclusive;
use std::sync::Arc;

use eno_base::log::{ErrorInfo, log_error};
use eno_base::visa_mrz::{MrzFields, parse_passport_mrz};
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, cuid};
use js_compat::text;
use serde::Serialize;
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use crate::compliance_recompute_verification::{IdentitySideEffects, recompute_verification};
use crate::compliance_subject_hash::{hmac_subject, identity_hashing_available};
use crate::identity_challenge::{ChallengeRefusal, consume_challenge};
pub use crate::identity_verify_decision::Tier;
use crate::identity_verify_decision::{Status, TierBInput, decide_tier_b, parse_iso_date};
use crate::kyc_image::KycImageKind;
use crate::kyc_passport_number::passport_number_shape;
use crate::kyc_store::owns_kyc_path;

const ICT_MS: i64 = 7 * 60 * 60 * 1000;

/// What the form sent. The machine-readable lines are as the camera read them; the other fields are what the seller typed or confirmed.
#[derive(Clone)]
pub struct KycSubmitInput {
    pub challenge_code: String,
    /// The seller's claim. It has no default: a passport filed as an ID card would skip the rules for passports.
    pub tier: Tier,
    pub document_path: String,
    pub selfie_path: String,
    pub mrz_line1: Option<String>,
    pub mrz_line2: Option<String>,
    pub surname: Option<String>,
    pub given_names: Option<String>,
    /// The number of the ID card for tier A.
    pub passport_number: Option<String>,
    pub nationality: Option<String>,
    pub document_expiry: Option<String>,
    pub consent_version: String,
}

/// It holds a person's document: nothing of it may reach a log.
impl std::fmt::Debug for KycSubmitInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KycSubmitInput").finish_non_exhaustive()
    }
}

impl KycSubmitInput {
    /// `kycSubmitSchema`. Other keys are ignored; a field may be missing but not `null`. `None`: `invalid_body`.
    #[must_use]
    pub fn from_json(v: &Value) -> Option<Self> {
        let body = v.as_object()?;
        let required = |name: &str, max| sized(body.get(name)?, 1..=max);
        // The outer `None` refuses the body, the inner one is a missing field.
        let optional = |name: &str, length| match body.get(name) {
            None => Some(None),
            Some(v) => sized(v, length).map(Some),
        };
        // No column takes a NUL (decision 27).
        let filed = ["surname", "givenNames", "nationality", "consentVersion"];
        if filed.iter().any(|name| {
            let text = body.get(*name).and_then(Value::as_str);
            text.is_some_and(|text| text.contains('\0'))
        }) {
            return None;
        }
        let document_expiry = optional("documentExpiry", 10..=10)?;
        if !document_expiry.as_deref().is_none_or(written_as_day) {
            return None;
        }
        Some(Self {
            challenge_code: required("challengeCode", 32)?,
            tier: match body.get("tier")?.as_str()? {
                "A" => Tier::A,
                "B" => Tier::B,
                _ => return None,
            },
            document_path: required("documentPath", 300)?,
            selfie_path: required("selfiePath", 300)?,
            mrz_line1: optional("mrzLine1", 0..=60)?,
            mrz_line2: optional("mrzLine2", 0..=60)?,
            surname: optional("surname", 0..=120)?,
            given_names: optional("givenNames", 0..=120)?,
            passport_number: optional("passportNumber", 0..=40)?,
            nationality: optional("nationality", 3..=3)?,
            document_expiry,
            consent_version: required("consentVersion", 40)?,
        })
    }
}

/// Zod 4.6 counts code points, not UTF-16 units.
fn sized(v: &Value, length: RangeInclusive<usize>) -> Option<String> {
    let v = v.as_str()?;
    length.contains(&v.chars().count()).then(|| v.to_owned())
}

/// `^\d{4}-\d{2}-\d{2}$`: the day need not exist.
fn written_as_day(v: &str) -> bool {
    v.len() == 10
        && v.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KycSubmitError {
    ChallengeMissing,
    ChallengeExpired,
    ChallengeMismatch,
    /// A typed number that cannot be one. Not `DocumentUnreadable`, which tells the seller to take the photo again.
    DocumentNumberInvalid,
    /// A passport without a name or without a real expiry date.
    DocumentDetailsMissing,
    PathNotOwned,
    IdentityHashingUnavailable,
    DocumentUnreadable,
    /// An ID card has no machine-readable lines of a passport.
    TierMismatch,
    AlreadyPending,
    DuplicateIdentity,
    Rejected,
}

impl KycSubmitError {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChallengeMissing => "challenge_missing",
            Self::ChallengeExpired => "challenge_expired",
            Self::ChallengeMismatch => "challenge_mismatch",
            Self::DocumentNumberInvalid => "document_number_invalid",
            Self::DocumentDetailsMissing => "document_details_missing",
            Self::PathNotOwned => "path_not_owned",
            Self::IdentityHashingUnavailable => "identity_hashing_unavailable",
            Self::DocumentUnreadable => "document_unreadable",
            Self::TierMismatch => "tier_mismatch",
            Self::AlreadyPending => "already_pending",
            Self::DuplicateIdentity => "duplicate_identity",
            Self::Rejected => "rejected",
        }
    }
}

impl From<ChallengeRefusal> for KycSubmitError {
    fn from(refusal: ChallengeRefusal) -> Self {
        match refusal {
            ChallengeRefusal::NoChallenge => Self::ChallengeMissing,
            ChallengeRefusal::Expired => Self::ChallengeExpired,
            ChallengeRefusal::Mismatch => Self::ChallengeMismatch,
        }
    }
}

/// The case is always `pending`.
#[derive(Clone, Debug)]
pub struct Submitted {
    pub verification_id: String,
}

/// Where the lines hold but the seller typed something else. For the reviewer: that the number differs, never the number that was read.
#[derive(Serialize)]
struct ReadDisagreement {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    number: bool,
    /// The day in the lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    expiry: Option<String>,
}

/// What a submission says about its document.
struct DocumentRead {
    surname: String,
    given_names: String,
    /// `YYYY-MM-DD`
    expiry: Option<String>,
    nationality: Option<String>,
    /// Otherwise the applicant typed it, or nobody said it.
    nationality_from_mrz: bool,
    issuing_state: Option<String>,
    number: Option<String>,
    mrz_valid: bool,
    disagreement: Option<ReadDisagreement>,
}

impl DocumentRead {
    fn has_name(&self) -> bool {
        !(self.surname.is_empty() && self.given_names.is_empty())
    }

    /// Where two dates disagree the later one is judged: neither a slip nor a misread refuses the case here. The reviewer decides.
    fn judged_expiry(&self) -> Option<&str> {
        let read = self.disagreement.as_ref().and_then(|d| d.expiry.as_deref());
        // As texts: both are `YYYY-MM-DD`, and a missing one is the smallest.
        self.expiry.as_deref().max(read)
    }
}

/// Twelve digits, however they are spaced.
fn cccd_digits(raw: Option<&str>) -> Option<String> {
    let digits: String = raw?
        .chars()
        .filter(|c| !text::is_space(*c) && !matches!(c, '.' | '-'))
        .collect();
    (digits.len() == 12 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// `''` counts as missing, a space does not.
fn written(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|v| !v.is_empty())
}

/// The fields of the lines, when both are there and their check digits hold.
fn verified_lines(input: &KycSubmitInput, current_year: i32) -> Option<MrzFields> {
    let (line1, line2) = (written(&input.mrz_line1)?, written(&input.mrz_line2)?);
    let read = parse_passport_mrz(line1, line2, current_year);
    read.valid.then_some(read.fields)
}

/// Midnight in Vietnam at the start of that day. A year before 1 is no date: Prisma cannot store one.
fn vietnam_midnight(day: &str) -> Option<DbTime> {
    let at = DbTime::from_millis(parse_iso_date(Some(day))? - ICT_MS)?;
    (at.as_utc().year() >= 1).then_some(at)
}

/// Reads the document from the seller's own input alone, and refuses what the form can put right.
fn read_document(
    input: &KycSubmitInput,
    current_year: i32,
) -> Result<DocumentRead, KycSubmitError> {
    use KycSubmitError as No;
    let raw_number = input.passport_number.as_deref();
    let or_typed = |read: Option<String>, typed: &Option<String>| {
        read.or_else(|| typed.clone()).unwrap_or_default()
    };
    if input.tier == Tier::A {
        return Ok(DocumentRead {
            surname: or_typed(None, &input.surname),
            given_names: or_typed(None, &input.given_names),
            // A card for life has none.
            expiry: input.document_expiry.clone(),
            // Whatever the client claims: only a Vietnamese citizen has this card.
            nationality: Some("VNM".to_owned()),
            nationality_from_mrz: false,
            issuing_state: None,
            number: Some(cccd_digits(raw_number).ok_or(No::DocumentNumberInvalid)?),
            mrz_valid: false,
            disagreement: None,
        });
    }

    let typed = passport_number_shape(raw_number);
    let lines = verified_lines(input, current_year);
    // A number that is given must be one, or a slip in a correction would silently lose to the lines.
    let given = raw_number.is_some_and(|raw| !text::trim(raw).is_empty());
    if typed.is_none() && (given || lines.is_none()) {
        return Err(No::DocumentNumberInvalid);
    }
    let disagreement = lines.as_ref().and_then(|read| {
        let read_number = read.passport_number.as_deref().filter(|n| !n.is_empty());
        let number = typed.is_some() && read_number.is_some() && typed.as_deref() != read_number;
        let typed_day = input.document_expiry.as_ref();
        let expiry = read.passport_expiry_date.clone();
        let expiry = expiry.filter(|read| typed_day.is_some_and(|typed| typed != read));
        (number || expiry.is_some()).then_some(ReadDisagreement { number, expiry })
    });
    let doc = match lines {
        Some(read) if disagreement.is_none() => DocumentRead {
            surname: or_typed(read.surname, &input.surname),
            given_names: or_typed(read.given_names, &input.given_names),
            expiry: read
                .passport_expiry_date
                .or_else(|| input.document_expiry.clone()),
            nationality_from_mrz: read.nationality_code.is_some(),
            nationality: read.nationality_code.or_else(|| input.nationality.clone()),
            issuing_state: read.issuing_state,
            number: read.passport_number,
            mrz_valid: true,
            disagreement: None,
        },
        // As typed. ⛔ Without a nationality, whatever the client says: nothing read one, and the reviewer takes it from the photo.
        _ => DocumentRead {
            surname: or_typed(None, &input.surname),
            given_names: or_typed(None, &input.given_names),
            expiry: input.document_expiry.clone(),
            nationality: None,
            nationality_from_mrz: false,
            issuing_state: None,
            number: Some(typed.ok_or(No::DocumentNumberInvalid)?),
            mrz_valid: false,
            disagreement,
        },
    };
    // The filed day itself, not only the judged one: an impossible day would be stored as another.
    let dated = doc.expiry.as_deref().and_then(vietnam_midnight).is_some();
    if !doc.has_name() || !dated {
        return Err(No::DocumentDetailsMissing);
    }
    Ok(doc)
}

/// Never the document: what was claimed, what the checks said and where the two pictures lie. A key that is missing says something else
/// than `null`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Evidence<'a> {
    /// Nothing on the server told the kind of the document.
    tier_claimed_by: &'static str,
    /// For the reviewer to confirm, when the lines do not show a nationality. It is not the holder's nationality.
    #[serde(skip_serializing_if = "Option::is_none")]
    nationality_suggested: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nationality_suggested_from: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nationality_from_mrz: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_disagreement: Option<&'a ReadDisagreement>,
    /// The hash without an issuer, under which a typed passport of the same number is filed.
    #[serde(skip_serializing_if = "Option::is_none")]
    any_issuer_hash: Option<String>,
    document_path: &'a str,
    selfie_path: &'a str,
    /// The review decides again on these; they cannot be had back from the columns.
    decision_input: DecisionInput<'a>,
    consent_version: &'a str,
    consent_at: DbTime,
    /// Spent, so no secret any more.
    challenge_code: &'a str,
    challenge_satisfied: bool,
    checks_passed: &'a [&'static str],
    limitations: &'static [&'static str],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DecisionInput<'a> {
    surname: &'a str,
    given_names: &'a str,
    document_expiry: Option<&'a str>,
    mrz_valid: bool,
    account_name: &'a str,
}

/// It runs to its end when the visitor leaves; otherwise a challenge could be spent for nothing.
///
/// # Errors
/// Those of the database.
pub async fn submit_kyc_for_review(
    ctx: Cx,
    fx: Arc<dyn IdentitySideEffects>,
    profile: Uuid,
    account_name: String,
    input: KycSubmitInput,
    now: DbTime,
) -> Result<Result<Submitted, KycSubmitError>, Error> {
    let db = ctx.db.clone();
    db.run_to_end(async move { submit(&ctx, &*fx, profile, &account_name, &input, now).await })
        .await
}

async fn submit(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    profile: Uuid,
    account_name: &str,
    input: &KycSubmitInput,
    now: DbTime,
) -> Result<Result<Submitted, KycSubmitError>, Error> {
    use KycSubmitError as No;
    let db = &ctx.db;
    // The century of the dates in the lines follows the real clock, not `now`.
    let doc = match read_document(input, DbTime::now().as_utc().year()) {
        Ok(doc) => doc,
        Err(no) => return Ok(Err(no)),
    };

    let spent = match consume_challenge(db, profile, &input.challenge_code, now).await? {
        Ok(spent) => spent,
        Err(refusal) => return Ok(Err(refusal.into())),
    };

    // ⛔ The paths come from the client, and a reviewer later opens what they name. Each kind has names of its own, so they are two pictures.
    let owner = profile.to_string();
    let owned = |path: &str, kind| owns_kyc_path(&owner, path, Some(kind));
    if !owned(&input.document_path, KycImageKind::Document)
        || !owned(&input.selfie_path, KycImageKind::Selfie)
    {
        return Ok(Err(No::PathNotOwned));
    }
    if !identity_hashing_available(&ctx.config) {
        return Ok(Err(No::IdentityHashingUnavailable));
    }
    let Some(number) = written(&doc.number).filter(|_| doc.has_name()) else {
        return Ok(Err(No::DocumentUnreadable));
    };

    let waiting: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM identity_verifications WHERE "profileId" = $1 AND status = 'pending')"#,
    )
    .bind(profile)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if waiting {
        return Ok(Err(No::AlreadyPending));
    }

    let hash = |issuer: Option<&str>| {
        hmac_subject(&ctx.config, number, issuer).map_err(|error| Error::Other(error.to_string()))
    };
    let subject_hash = hash(doc.nationality.as_deref())?;
    // One person with two accounts. A typed passport has no issuer and meets only others without one here; the approval looks under every
    // issuer. `<>` leaves out the rows of erased accounts, which have no profile.
    let elsewhere: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM identity_verifications
                          WHERE "subjectHash" = $1::bpchar AND status = 'verified' AND "profileId" <> $2)"#,
    )
    .bind(&subject_hash)
    .bind(profile)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if elsewhere {
        return Ok(Err(No::DuplicateIdentity));
    }

    // Only the claim that contradicts itself. A passport sent as an ID card without its lines is for the reviewer to see.
    let foreign = input.tier == Tier::B;
    let lines = written(&input.mrz_line1).or(written(&input.mrz_line2));
    if !foreign && lines.is_some() {
        return Ok(Err(No::TierMismatch));
    }

    let decision = decide_tier_b(&TierBInput {
        tier: input.tier,
        surname: &doc.surname,
        given_names: &doc.given_names,
        document_expiry: doc.judged_expiry(),
        mrz_valid: doc.mrz_valid,
        account_name,
        // Nobody has looked yet, so the answer is never `verified`.
        human_review: None,
        now: now.millis(),
    });
    if decision.status == Status::Rejected {
        return Ok(Err(No::Rejected));
    }

    let suggested = doc
        .issuing_state
        .as_deref()
        .filter(|_| !doc.nationality_from_mrz);
    let evidence = Evidence {
        tier_claimed_by: "applicant",
        nationality_suggested: suggested,
        nationality_suggested_from: suggested.map(|_| "mrz_issuing_state"),
        nationality_from_mrz: foreign.then_some(doc.nationality_from_mrz),
        read_disagreement: doc.disagreement.as_ref(),
        any_issuer_hash: if doc.mrz_valid {
            Some(hash(None)?)
        } else {
            None
        },
        document_path: &input.document_path,
        selfie_path: &input.selfie_path,
        decision_input: DecisionInput {
            surname: &doc.surname,
            given_names: &doc.given_names,
            document_expiry: doc.expiry.as_deref(),
            mrz_valid: doc.mrz_valid,
            account_name,
        },
        consent_version: &input.consent_version,
        consent_at: now,
        challenge_code: &spent.code,
        challenge_satisfied: true,
        checks_passed: &decision.checks_passed,
        limitations: decision.limitations,
    };
    let (tier, document, method) = match (input.tier, doc.mrz_valid) {
        (Tier::A, _) => ("A", "cccd", "cccd_manual"),
        (Tier::B, true) => ("B", "passport", "passport_mrz"),
        (Tier::B, false) => ("B", "passport", "passport_manual"),
    };
    // One of the two may be empty: the space beside it goes with the others at the ends.
    let full_name = format!("{} {}", doc.given_names, doc.surname);
    let full_name = Some(text::trim(&full_name)).filter(|name| !name.is_empty());
    // What the seller affirmed to get the challenge, never the wording of today. Without one the columns stay empty.
    let affirmed = spent.declaration.as_ref();

    let id = cuid();
    sqlx::query(
        r#"INSERT INTO identity_verifications
               (id, "submittedAt", "profileId", tier, method, status, "subjectHash", "declarationVersion", "declarationHash", "declaredAt",
                "declarationIp", "fullName", nationality, "documentType", "documentExpiresAt", evidence)
           VALUES ($1, $2, $3, $4, $5, 'pending', $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)"#,
    )
    .bind(&id)
    .bind(DbTime::now())
    .bind(profile)
    .bind(tier)
    .bind(method)
    .bind(&subject_hash)
    .bind(affirmed.map(|a| a.version.as_str()))
    .bind(affirmed.map(|a| a.hash.as_str()))
    .bind(affirmed.map(|a| a.declared_at))
    .bind(affirmed.and_then(|a| a.ip.as_deref()))
    .bind(full_name)
    .bind(doc.nationality.as_deref())
    .bind(document)
    .bind(doc.expiry.as_deref().and_then(vietnam_midnight))
    .bind(Json(&evidence))
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;

    // The status on the profile follows the record. With its row the case is filed: the nightly reconcile writes a status that failed here.
    if let Err(error) = recompute_verification(ctx, fx, profile, now).await {
        let info = ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        };
        let context = [
            ("op".to_owned(), "kyc.submit.recompute".into()),
            ("profileId".to_owned(), profile.to_string().into()),
        ];
        log_error(info, context.into_iter().collect());
    }
    Ok(Ok(Submitted {
        verification_id: id,
    }))
}

#[cfg(test)]
#[path = "kyc_service_tests.rs"]
mod tests;
