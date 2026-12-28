//! `src/lib/core/business-verification-service.ts`: the case behind the "Business verified" badge. It goes from `draft`, where papers are
//! added, to `pending`, where papers and identity are fixed, and to `approved` or `rejected`. A new attempt is a new version.
//!
//! The badge is no status of the case: [`eno_base::business_verification`] works it out from the hash an approval leaves on the seller.
//!
//! `listPendingVerifications`, `listDecidedVerifications`, `HISTORY_LIMIT` and `loadVerificationForReview` stay in TypeScript: only the
//! admin's pages use them (decision 9).

#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt, time::Duration};

use eno_base::{
    business_verification::{
        CaseStatus, SellerIdentity, VERIFICATION_DOC_RETENTION_MS, VERIFICATION_VALIDITY_MS,
        VerificationFacts, VerificationView, is_business_verified, seller_identity_hash,
        verification_view,
    },
    edition::Edition,
    log::{ErrorInfo, log_error},
    tax_lookup::{TaxFacts, TaxVerdict, tax_verdict},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbErrorKind, DbTime, cuid};
use eno_send::{
    emails_layout::EmailLang,
    mail::{MailMessage, send_mail},
};
use js_compat::text::utf16_truncate;
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{
    business_verification_store::{
        VerificationDoc, VerificationDocKind, parse_verification_docs, remove_verification_docs,
    },
    emails_business_verification::{VerificationOutcome, render_verification_outcome_email},
    kyc_person_gate::{KycConfig, owner_person_verified, person_before_business_enforced},
    push::{PushDelivery, PushInput, PushText, send_push_to_profile},
};

const SITE: Edition = Edition::Marketplace;

/// Why a case was not handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError {
    NoSeller,
    PersonUnverified,
    MissingLegalFields,
    NothingToSubmit,
    AlreadyOpen,
    MissingIdentityDoc,
    MissingBankDoc,
    DuplicateTax,
}

impl SubmitError {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoSeller => "no_seller",
            Self::PersonUnverified => "person_unverified",
            Self::MissingLegalFields => "missing_legal_fields",
            Self::NothingToSubmit => "nothing_to_submit",
            Self::AlreadyOpen => "already_open",
            Self::MissingIdentityDoc => "missing_identity_doc",
            Self::MissingBankDoc => "missing_bank_doc",
            Self::DuplicateTax => "duplicate_tax",
        }
    }
}

/// Why a review did not take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewError {
    NotFound,
    NotPending,
    SellerGone,
    PersonUnverified,
    /// The tax register does not confirm the seller.
    Channel1Unverified,
    /// The seller changed their identity after handing in.
    IdentityMoved,
    /// Another seller has the badge for this tax code.
    DuplicateTax,
}

impl ReviewError {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NotPending => "not_pending",
            Self::SellerGone => "seller_gone",
            Self::PersonUnverified => "person_unverified",
            Self::Channel1Unverified => "channel1_unverified",
            Self::IdentityMoved => "identity_moved",
            Self::DuplicateTax => "duplicate_tax",
        }
    }
}

/// The newest case, as its own seller sees it.
#[derive(Clone, PartialEq)]
pub struct OwnCase {
    pub id: String,
    pub version: i32,
    pub status: String,
    pub documents: Vec<VerificationDoc>,
    pub submitted_at: Option<DbTime>,
    pub reviewed_at: Option<DbTime>,
    pub note: Option<String>,
}

/// The note is free text about a business: that may not reach a log.
impl fmt::Debug for OwnCase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnCase")
            .field("id", &self.id)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

async fn facts(db: &Db, seller_id: &str) -> Result<Option<VerificationFacts>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT name, "legalName", "legalAddress", "idNumber", "taxCode", "taxCheckedAt", "taxRegisteredName", "taxActive",
                  "verifiedIdentityHash", "verifiedUntil" FROM "Seller" WHERE id = $1"#,
    )
    .bind(seller_id)
    .fetch_optional(db)
    .await?)
}

/// Where the seller stands: the badge as it is now before the status of the newest case.
///
/// # Errors
/// The database's.
pub async fn own_verification_view(db: &Db, seller_id: &str) -> Result<VerificationView, Error> {
    let latest = async {
        let status: Option<String> = sqlx::query_scalar(
            r#"SELECT status FROM "SellerVerification" WHERE "sellerId" = $1 ORDER BY version DESC LIMIT 1"#,
        )
        .bind(seller_id)
        .fetch_optional(db)
        .await?;
        Ok(status)
    };
    let (facts, latest) = tokio::try_join!(facts(db, seller_id), latest)?;
    Ok(facts.map_or(VerificationView::Unverified, |facts| {
        let latest = latest.as_deref().and_then(CaseStatus::parse);
        verification_view(&facts, latest, DbTime::now())
    }))
}

/// The newest case of a seller.
///
/// # Errors
/// The database's.
pub async fn load_own_verification(db: &Db, seller_id: &str) -> Result<Option<OwnCase>, Error> {
    type Row = (
        String,
        i32,
        String,
        Value,
        Option<DbTime>,
        Option<DbTime>,
        Option<String>,
    );
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT id, version, status, documents, "submittedAt", "reviewedAt", note FROM "SellerVerification"
           WHERE "sellerId" = $1 ORDER BY version DESC LIMIT 1"#,
    )
    .bind(seller_id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    Ok(row.map(
        |(id, version, status, documents, submitted_at, reviewed_at, note)| OwnCase {
            id,
            version,
            status,
            documents: parse_verification_docs(&documents),
            submitted_at,
            reviewed_at,
            note,
        },
    ))
}

/// The case that takes papers, a new version where there is none. `None`: a case is under review, or the badge is live. A badge that was
/// lost opens a new version, so nobody is shut out. Call it inside [`Db::run_to_end`].
///
/// # Errors
/// The database's, also when two first uploads at once make the same version.
pub async fn get_or_create_draft(
    db: &Db,
    seller_id: &str,
) -> Result<Option<(String, Vec<VerificationDoc>)>, Error> {
    let latest = load_own_verification(db, seller_id).await?;
    let status = latest.as_ref().map(|case| case.status.as_str());
    if status == Some("pending") {
        return Ok(None);
    }
    let facts = facts(db, seller_id).await?;
    if facts.is_some_and(|facts| is_business_verified(&facts, DbTime::now())) {
        return Ok(None);
    }
    let version = match latest {
        Some(case) if case.status == "draft" => return Ok(Some((case.id, case.documents))),
        Some(case) => case.version.saturating_add(1),
        None => 1,
    };
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "SellerVerification" (id, "sellerId", version, status, documents, "createdAt", "updatedAt")
           VALUES ($1, $2, $3, 'draft', '[]', $4, $4)"#,
    )
    .bind(&id)
    .bind(seller_id)
    .bind(version)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    Ok(Some((id, Vec::new())))
}

/// Adds a stored paper to a draft. `false`: the case takes no more. ⛔ The file is in the bucket already, so after `false` and after an
/// error alike the caller writes a tombstone for it.
///
/// # Errors
/// The database's.
pub async fn append_verification_doc(
    db: &Db,
    case_id: &str,
    doc: VerificationDoc,
) -> Result<bool, Error> {
    let case_id = case_id.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            // The lock makes a second upload wait and then read the list with the first one's paper in it.
            let row: Option<(String, Value)> = sqlx::query_as(
                r#"SELECT status, documents FROM "SellerVerification" WHERE id = $1 FOR UPDATE"#,
            )
            .bind(&case_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(DbError::from)?;
            let Some((_, documents)) = row.filter(|(status, _)| status == "draft") else {
                return Ok(false);
            };
            let mut documents = parse_verification_docs(&documents);
            documents.push(doc);
            sqlx::query(
                r#"UPDATE "SellerVerification" SET documents = $2, "updatedAt" = $3 WHERE id = $1"#,
            )
            .bind(&case_id)
            .bind(serde_json::to_value(documents)?)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
            Ok(true)
        })
    })
    .await
}

/// Whether the case holds a paper at `path`. ⛔ Ask before signing a link: it keeps a path from a form inside its case.
///
/// # Errors
/// The database's.
pub async fn case_has_document(db: &Db, case_id: &str, path: &str) -> Result<bool, Error> {
    let documents: Option<Value> =
        sqlx::query_scalar(r#"SELECT documents FROM "SellerVerification" WHERE id = $1"#)
            .bind(case_id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let documents = documents.map(|documents| parse_verification_docs(&documents));
    Ok(documents.is_some_and(|documents| documents.iter().any(|doc| doc.path == path)))
}

fn filled(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty())
}

/// Stage one before stage two: whether the person behind the shop is verified, where that is asked for.
async fn person_passes(cx: &Cx, owner: Option<Uuid>) -> Result<bool, DbError> {
    let config = KycConfig::new(SITE, &cx.config);
    Ok(!person_before_business_enforced(&config)
        || owner_person_verified(&cx.db, &config, owner).await?)
}

const IDENTITY: &str = r#"name, "legalName", "legalAddress", "idNumber", "taxCode""#;

/// Hands a draft in and fixes the identity it will be judged by.
///
/// # Errors
/// The database's.
pub async fn submit_verification(
    cx: &Cx,
    seller_id: &str,
    consent_version: &str,
) -> Result<Result<(), SubmitError>, Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        identity: SellerIdentity,
        #[sqlx(rename = "ownerId")]
        owner: Option<Uuid>,
    }
    let sql = format!(r#"SELECT {IDENTITY}, "ownerId" FROM "Seller" WHERE id = $1"#);
    let seller: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(seller_id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
    let Some(Row { identity, owner }) = seller else {
        return Ok(Err(SubmitError::NoSeller));
    };
    if !person_passes(cx, owner).await? {
        return Ok(Err(SubmitError::PersonUnverified));
    }
    let needed = [
        &identity.legal_name,
        &identity.legal_address,
        &identity.id_number,
        &identity.tax_code,
    ];
    if !needed.into_iter().all(|text| filled(text.as_deref())) {
        return Ok(Err(SubmitError::MissingLegalFields));
    }
    let hash = seller_identity_hash(&identity);
    let (seller_id, consent_version) = (seller_id.to_owned(), consent_version.to_owned());
    let done: Result<_, DbError> = cx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                // The lock of `append_verification_doc`: a paper is either judged with the case or refused.
                let latest: Option<(String, String, Value)> = sqlx::query_as(
                    r#"SELECT id, status, documents FROM "SellerVerification" WHERE "sellerId" = $1
                       ORDER BY version DESC LIMIT 1 FOR UPDATE"#,
                )
                .bind(&seller_id)
                .fetch_optional(&mut **tx)
                .await?;
                let Some((id, status, documents)) = latest else {
                    return Ok(Err(SubmitError::NothingToSubmit));
                };
                if status != "draft" {
                    return Ok(Err(SubmitError::AlreadyOpen));
                }
                let documents = parse_verification_docs(&documents);
                let has = |kind| documents.iter().any(|doc| doc.kind == kind);
                if !has(VerificationDocKind::Identity) {
                    return Ok(Err(SubmitError::MissingIdentityDoc));
                }
                if !has(VerificationDocKind::Bank) {
                    return Ok(Err(SubmitError::MissingBankDoc));
                }
                let taken: bool = sqlx::query_scalar(
                    r#"SELECT EXISTS (SELECT 1 FROM "Seller"
                       WHERE "taxCode" = $1 AND "verifiedIdentityHash" IS NOT NULL AND id <> $2)"#,
                )
                .bind(&identity.tax_code)
                .bind(&seller_id)
                .fetch_one(&mut **tx)
                .await?;
                if taken {
                    return Ok(Err(SubmitError::DuplicateTax));
                }
                sqlx::query(
                    r#"UPDATE "SellerVerification" SET status = 'pending', "identityHash" = $2, "submittedAt" = $3, "consentAt" = $3,
                         "consentVersion" = $4, "updatedAt" = $3 WHERE id = $1"#,
                )
                .bind(id)
                .bind(hash)
                .bind(DbTime::now())
                .bind(consent_version)
                .execute(&mut **tx)
                .await?;
                Ok(Ok(()))
            })
        })
        .await;
    Ok(done?)
}

fn later(at: DbTime, ms: i64) -> DbTime {
    DbTime::from_millis(at.millis().saturating_add(ms)).unwrap_or(at)
}

/// Approves a pending case and gives the seller the badge for a year. The tax register and the person are looked at again, and the
/// seller's identity must still be the one that was handed in. Call it inside [`Db::run_to_end`]: whoever leaves must not stop the message
/// to the seller.
///
/// # Errors
/// The database's; nothing is saved then.
pub async fn approve_verification(
    cx: &Cx,
    case_id: &str,
    admin_email: &str,
) -> Result<Result<(), ReviewError>, Error> {
    let db = &cx.db;
    let case: Option<(String, String, Option<String>)> = sqlx::query_as(
        r#"SELECT "sellerId", status, "identityHash" FROM "SellerVerification" WHERE id = $1"#,
    )
    .bind(case_id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    let Some((seller_id, status, hash)) = case else {
        return Ok(Err(ReviewError::NotFound));
    };
    if status != "pending" {
        return Ok(Err(ReviewError::NotPending));
    }
    let owner: Option<Option<Uuid>> =
        sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#)
            .bind(&seller_id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let Some(owner) = owner else {
        return Ok(Err(ReviewError::SellerGone));
    };
    if !person_passes(cx, owner).await? {
        return Ok(Err(ReviewError::PersonUnverified));
    }
    let Some(facts) = facts(db, &seller_id).await? else {
        return Ok(Err(ReviewError::SellerGone));
    };
    if channel_1(&facts, DbTime::now()) != TaxVerdict::Verified {
        return Ok(Err(ReviewError::Channel1Unverified));
    }
    let live = seller_identity_hash(&facts.identity);
    let Some(hash) = hash.filter(|hash| *hash == live) else {
        return Ok(Err(ReviewError::IdentityMoved));
    };

    let (now, case, by) = (DbTime::now(), case_id.to_owned(), admin_email.to_owned());
    let seller = seller_id.clone();
    let done: Result<bool, DbError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                let reviewed = sqlx::query(
                    r#"UPDATE "SellerVerification" SET status = 'approved', "reviewedAt" = $2, "reviewedBy" = $3, "retentionUntil" = $4,
                         "updatedAt" = $2 WHERE id = $1 AND status = 'pending'"#,
                )
                .bind(case)
                .bind(now)
                .bind(&by)
                .bind(later(now, VERIFICATION_DOC_RETENTION_MS))
                .execute(&mut **tx)
                .await?;
                if reviewed.rows_affected() == 0 {
                    return Ok(false);
                }
                // One badge for a tax code: the index "Seller_taxCode_verified_key" refuses the second of two approvals at once.
                let stamped = sqlx::query(
                    r#"UPDATE "Seller" SET "verifiedIdentityHash" = $2, "verifiedAt" = $3, "verifiedUntil" = $4, "verifiedBy" = $5
                       WHERE id = $1"#,
                )
                .bind(seller)
                .bind(hash)
                .bind(now)
                .bind(later(now, VERIFICATION_VALIDITY_MS))
                .bind(by)
                .execute(&mut **tx)
                .await?;
                if stamped.rows_affected() == 0 {
                    return Err(sqlx::Error::RowNotFound.into());
                }
                Ok(true)
            })
        })
        .await;
    match done {
        Ok(true) => {}
        Ok(false) => return Ok(Err(ReviewError::NotPending)),
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            return Ok(Err(ReviewError::DuplicateTax));
        }
        Err(error) => return Err(error.into()),
    }
    tell(cx, &seller_id, VerificationOutcome::Approved, None).await;
    Ok(Ok(()))
}

/// What the tax register says of the seller.
#[allow(clippy::cast_precision_loss)]
fn channel_1(facts: &VerificationFacts, now: DbTime) -> TaxVerdict {
    let identity = &facts.identity;
    let facts = TaxFacts {
        tax_code: identity.tax_code.as_deref(),
        checked_at_ms: facts.tax_checked_at.map(|at| at.millis() as f64),
        registered_name: facts.tax_registered_name.as_deref(),
        active: facts.tax_active,
        legal_name: identity.legal_name.as_deref(),
        name: &identity.name,
    };
    tax_verdict(&facts, now.millis() as f64)
}

/// Rejects a pending case with a note for the seller. A badge the seller has stays. Call it inside [`Db::run_to_end`].
///
/// # Errors
/// The database's.
pub async fn reject_verification(
    cx: &Cx,
    case_id: &str,
    admin_email: &str,
    note: &str,
) -> Result<Result<(), ReviewError>, Error> {
    let now = DbTime::now();
    let seller_id: Option<String> = sqlx::query_scalar(
        r#"UPDATE "SellerVerification" SET status = 'rejected', "reviewedAt" = $2, "reviewedBy" = $3, note = $4, "retentionUntil" = $5,
             "updatedAt" = $2 WHERE id = $1 AND status = 'pending' RETURNING "sellerId""#,
    )
    .bind(case_id)
    .bind(now)
    .bind(admin_email)
    .bind(utf16_truncate(note, 1000))
    .bind(later(now, VERIFICATION_DOC_RETENTION_MS))
    .fetch_optional(cx.db.one_write())
    .await
    .map_err(DbError::from)?;
    let Some(seller_id) = seller_id else {
        return Ok(Err(ReviewError::NotPending));
    };
    tell(cx, &seller_id, VerificationOutcome::Rejected, Some(note)).await;
    Ok(Ok(()))
}

/// The three ways a seller hears of a decision.
struct Notice {
    owner: Uuid,
    title: &'static str,
    /// In the app, after sign-in: the only place besides the mail that shows the reviewer's note.
    bell: String,
    push: PushInput,
    mail: Option<MailMessage>,
}

impl Notice {
    /// `None`: a shop without an owner, whom nobody can reach.
    async fn of(
        cx: &Cx,
        seller_id: &str,
        outcome: VerificationOutcome,
        note: Option<&str>,
    ) -> Result<Option<Self>, DbError> {
        let owner: Option<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
            r#"SELECT p.id, p.email, p.locale FROM "Seller" s JOIN "Profile" p ON p.id = s."ownerId" WHERE s.id = $1"#,
        )
        .bind(seller_id)
        .fetch_optional(&cx.db)
        .await?;
        let Some((owner, email, locale)) = owner else {
            return Ok(None);
        };
        let lang = match locale {
            Some(locale) if locale.starts_with("vi") => EmailLang::Vi,
            _ => EmailLang::En,
        };
        // ⛔ The note may name a tax code or an account holder, and a telephone shows a push on its locked screen.
        let (title, bell, push) = match (outcome, lang) {
            (VerificationOutcome::Approved, EmailLang::En) => (
                "Your business is verified",
                "The verified badge is now live on your storefront.",
                "Your storefront is now verified.",
            ),
            (VerificationOutcome::Approved, EmailLang::Vi) => (
                "Doanh nghiệp đã được xác minh",
                "Huy hiệu đã xác minh đang hiển thị trên gian hàng của bạn.",
                "Gian hàng của bạn đã được xác minh.",
            ),
            (VerificationOutcome::Rejected, EmailLang::En) => (
                "Verification needs a change",
                "A specialist asked for a change.",
                "A specialist asked for a change. Open settings to see it.",
            ),
            (VerificationOutcome::Rejected, EmailLang::Vi) => (
                "Xác minh cần chỉnh sửa",
                "Chuyên viên yêu cầu chỉnh sửa.",
                "Chuyên viên yêu cầu chỉnh sửa. Mở cài đặt để xem.",
            ),
        };
        let note = note.filter(|note| !note.is_empty());
        let mail = email.filter(|to| !to.is_empty()).map(|to| {
            let site = SITE.site_name();
            let own = format!("https://{site}");
            let origin = cx.config.get("NEXT_PUBLIC_APP_URL").unwrap_or(&own);
            let mail = render_verification_outcome_email(outcome, note, lang, origin, site);
            MailMessage {
                to,
                subject: mail.subject,
                html: mail.html,
                text: Some(mail.text),
                ..MailMessage::default()
            }
        });
        Ok(Some(Self {
            owner,
            title,
            bell: note.map_or_else(|| bell.to_owned(), |note| utf16_truncate(note, 140)),
            push: PushInput {
                title: PushText::Plain(title.to_owned()),
                body: Some(PushText::Plain(push.to_owned())),
                url: Some(SETTINGS.to_owned()),
                tag: Some(format!("verification-{seller_id}")),
                badge: None,
                silent: None,
                ring: None,
            },
            mail,
        }))
    }

    async fn ring(&self, db: &Db) -> Result<(), sqlx::Error> {
        // Not of type `system`, whose texts the bell translates: this one can be the reviewer's own words.
        sqlx::query(
            r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, "createdAt")
               VALUES ($1, $2, 'verification', $3, $4, $5, $6, $7)"#,
        )
        .bind(cuid())
        .bind(self.owner)
        .bind(self.title)
        .bind(&self.bell)
        .bind(SITE.site_name())
        .bind(SETTINGS)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        Ok(())
    }
}

const SETTINGS: &str = "/dashboard/settings";
const PUSH_LIMIT: Duration = Duration::from_secs(15);
/// The push, then a mail that may try both of our ways to send one.
const DELIVERY_LIMIT: Duration = Duration::from_secs(60);

/// Tells the seller, after the decision is saved. Never fails: the decision stands whether a message goes out or not, and each of the
/// three ways goes on when another one fails.
async fn tell(cx: &Cx, seller_id: &str, outcome: VerificationOutcome, note: Option<&str>) {
    let notice = match Notice::of(cx, seller_id, outcome, note).await {
        Ok(Some(notice)) => notice,
        Ok(None) => return,
        Err(error) => {
            tracing::error!(%error, ?outcome, "[verification] notify");
            return;
        }
    };
    if let Err(error) = notice.ring(&cx.db).await {
        tracing::error!(error = %DbError::from(error), "[verification] bell");
    }
    let own = cx.clone();
    let deliver = async move {
        let Notice {
            owner, push, mail, ..
        } = notice;
        let delivery = PushDelivery::default();
        // A device that is gone is no failure of the review.
        let _ = timeout(
            PUSH_LIMIT,
            send_push_to_profile(&own, owner, push, &delivery),
        )
        .await;
        if let Some(mail) = mail {
            send_mail(&own, &mail).await;
        }
    };
    cx.db
        .spawn_tracked("verification.outcome", DELIVERY_LIMIT, deliver);
}

/// What a run of [`sweep_verification_retention`] did. Anything but `swept` means papers are kept past their day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionSweep {
    pub swept: i64,
    pub failed: i64,
    pub malformed: i64,
    pub skipped_non_terminal: i64,
    pub remaining: i64,
}

/// A row that could not be swept waits this long. Not a full day: the job runs once a day, and the row must be due by then.
const RETRY_MS: i64 = 23 * 60 * 60 * 1000;
/// The rows of a batch where the caller names no other number.
pub const RETENTION_BATCH: i64 = 200;
const MAX_BATCHES: usize = 5;

enum Swept {
    Yes,
    Malformed,
    Failed,
}

/// Deletes the papers of decided cases whose time is over.
///
/// ⛔ A row forgets its papers only after the storage deleted them. A row that fails stays due, 23 hours later, so that it does not stand
/// at the head of the line for ever. Cases without a decision are only counted. A run ends early when the service stops, between two rows;
/// what is left is in `remaining`.
///
/// # Errors
/// The database's, when it does not say which rows are due.
pub async fn sweep_verification_retention(
    cx: &Cx,
    now: DbTime,
    limit: i64,
) -> Result<RetentionSweep, Error> {
    let db = &cx.db;
    let mut sweep = RetentionSweep::default();
    'run: for _ in 0..MAX_BATCHES {
        let due: Vec<(String, Value)> = sqlx::query_as(
            r#"SELECT id, documents FROM "SellerVerification" WHERE "retentionUntil" < $1 AND status IN ('approved', 'rejected')
               ORDER BY "retentionUntil", id LIMIT $2"#,
        )
        .bind(now)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
        let full = i64::try_from(due.len()).is_ok_and(|rows| rows >= limit);
        let mut moved = false;
        for (id, documents) in due {
            if db.is_stopping() {
                break 'run;
            }
            let swept = sweep_case(cx, &id, &documents).await;
            match swept {
                Swept::Yes => sweep.swept += 1,
                Swept::Malformed => sweep.malformed += 1,
                Swept::Failed => sweep.failed += 1,
            }
            let gone = matches!(swept, Swept::Yes) || put_back(db, &id, now).await;
            moved |= gone;
            if !gone && matches!(swept, Swept::Malformed) {
                sweep.failed += 1;
            }
        }
        if !full || !moved {
            break;
        }
    }
    (sweep.remaining, sweep.skipped_non_terminal) = sqlx::query_as(
        r#"SELECT count(*) FILTER (WHERE status IN ('approved', 'rejected')), count(*) FILTER (WHERE status NOT IN ('approved', 'rejected'))
           FROM "SellerVerification" WHERE "retentionUntil" < $1"#,
    )
    .bind(now)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    Ok(sweep)
}

async fn sweep_case(cx: &Cx, id: &str, documents: &Value) -> Swept {
    let docs = parse_verification_docs(documents);
    if documents.as_array().map(Vec::len) != Some(docs.len()) {
        let what = format!("malformed documents column on {id}");
        log("business-verification.retention.malformed", what);
        return Swept::Malformed;
    }
    let paths: Vec<String> = docs.into_iter().map(|doc| doc.path).collect();
    if let Err(error) = remove(cx, &paths).await {
        tracing::error!(
            id,
            error,
            "[business-verification] retention: objects NOT removed, row pushed back for retry"
        );
        return Swept::Failed;
    }
    let cleared = sqlx::query(
        r#"UPDATE "SellerVerification" SET documents = '[]', "retentionUntil" = NULL, "updatedAt" = $2
           WHERE id = $1 AND status IN ('approved', 'rejected')"#,
    )
    .bind(id)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await;
    match cleared {
        Ok(done) if done.rows_affected() == 1 => Swept::Yes,
        Ok(_) => {
            tracing::error!(
                id,
                "[business-verification] retention: row left the decided set under the sweep, pointers not cleared"
            );
            Swept::Failed
        }
        Err(error) => {
            let error = DbError::from(error).to_string();
            log("business-verification.retention.clear", error);
            Swept::Failed
        }
    }
}

async fn remove(cx: &Cx, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let storage = cx.storage.as_ref().ok_or("no login for files")?;
    let removed = remove_verification_docs(storage, paths).await;
    removed.map_err(|error| error.to_string())
}

/// Whether the row left the head of the line.
async fn put_back(db: &Db, id: &str, now: DbTime) -> bool {
    let put = sqlx::query(
        r#"UPDATE "SellerVerification" SET "retentionUntil" = $2, "updatedAt" = $3 WHERE id = $1"#,
    )
    .bind(id)
    .bind(later(now, RETRY_MS))
    .bind(DbTime::now())
    .execute(db.one_write())
    .await
    .and_then(|done| match done.rows_affected() {
        0 => Err(sqlx::Error::RowNotFound),
        _ => Ok(()),
    });
    if let Err(error) = put {
        let error = DbError::from(error).to_string();
        log("business-verification.retention.pushback", error);
        return false;
    }
    true
}

fn log(op: &str, message: String) {
    let error = ErrorInfo {
        name: None,
        message,
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

#[cfg(test)]
#[path = "business_verification_service_tests.rs"]
mod tests;
