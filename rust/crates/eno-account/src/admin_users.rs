//! `src/lib/admin-users.ts`; unit `area:admin-users#1`, note `area-admin-users-1.md`.
//!
//! The Users console: any account, and everything the site knows about it, and the revocation of an identity.
//!
//! ⛔ Nothing here asks who is asking: only a route behind the admin gate may call it. It gives the address and the number an operator
//! searches by. It never reads the name on a document, its hash or its evidence, and never signs the address of a file.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::compliance_account_state::VerificationStatus;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_teachers::dm_lock::teacher_dm_lock;
use eno_trust::{
    compliance_audit::{ActorType, AuditInput, SubjectType, append_audit},
    compliance_identity_effects::SiteEffects,
    compliance_recompute_verification::recompute_verification,
};
use js_compat::text::{is_space, trim, utf16_truncate};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

/// Rows of one page.
const PAGE: usize = 50;
/// In UTF-16 units, as `slice` counts.
const QUERY_MAX: usize = 120;
const REASON_MAX: usize = 500;
/// The statuses an admin can take back.
const REVOCABLE: [&str; 2] = ["verified", "expired"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdminUserFilter {
    #[default]
    All,
    PendingIdentity,
    Verified,
    Enforced,
    Sellers,
}

impl AdminUserFilter {
    /// Any other text is `all`.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        match text {
            "pending_identity" => Self::PendingIdentity,
            "verified" => Self::Verified,
            "enforced" => Self::Enforced,
            "sellers" => Self::Sellers,
            _ => Self::All,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::PendingIdentity => "pending_identity",
            Self::Verified => "verified",
            Self::Enforced => "enforced",
            Self::Sellers => "sellers",
        }
    }
}

/// An id as the site writes it, in small or capital letters: `Uuid` alone also reads other forms.
#[must_use]
pub fn account_id(text: &str) -> Option<Uuid> {
    let hyphens = [8, 13, 18, 23];
    let written = text.len() == 36 && hyphens.iter().all(|&at| text.as_bytes()[at] == b'-');
    written.then(|| Uuid::try_parse(text).ok()).flatten()
}

// ---- The list

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserPage {
    pub rows: Vec<AdminUserRow>,
    pub next_cursor: Option<Uuid>,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct AdminUserRow {
    pub id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub phone: Option<String>,
    pub created_at: DbTime,
    pub last_seen_at: Option<DbTime>,
    pub verification_status: String,
    pub verification_tier: Option<String>,
    pub enforcement_state: String,
    pub trust_score: i32,
    pub trust_tier: String,
    #[sqlx(skip)]
    pub seller: Option<RowSeller>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowSeller {
    pub id: String,
    pub name: String,
    pub verified_seller: bool,
    /// In any status.
    pub listings: i64,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Found {
    #[sqlx(flatten)]
    row: AdminUserRow,
    seller_id: Option<String>,
    seller_name: Option<String>,
    verified_seller: Option<bool>,
    listings: i64,
}

impl From<Found> for AdminUserRow {
    fn from(found: Found) -> Self {
        let seller = found.seller_id.zip(found.seller_name);
        let seller = seller.zip(found.verified_seller);
        let listings = found.listings;
        Self {
            seller: seller.map(|((id, name), verified_seller)| RowSeller {
                id,
                name,
                verified_seller,
                listings,
            }),
            ..found.row
        }
    }
}

/// The newest accounts first, fifty at a time. `q` is looked for in the address, the name, the number and the shop's name, or is an id.
///
/// ⚠️ As in TypeScript: `%`, `_` and `\` in `q` keep their meaning in a pattern. And the row of the cursor is skipped by its place, so when it
/// no longer fits the filter, the page begins one row late; when it is gone, the page is empty.
///
/// # Errors
/// The database's.
pub async fn search_admin_users(
    db: &Db,
    q: &str,
    filter: AdminUserFilter,
    cursor: Option<&str>,
) -> Result<AdminUserPage, DbError> {
    // Postgres refuses the character, so nothing has it.
    let q = utf16_truncate(trim(q), QUERY_MAX);
    if q.contains('\0') {
        return Ok(AdminUserPage {
            rows: Vec::new(),
            next_cursor: None,
        });
    }
    let digits: String = q.chars().filter(|c| !is_space(*c)).collect();
    let found: Vec<Found> = sqlx::query_as(
        r#"SELECT p.id, p.email, p."displayName", p.phone, p."createdAt", p."lastSeenAt", p."verificationStatus", p."verificationTier",
                  p."enforcementState", p."trustScore", p."trustTier",
                  s.id AS "sellerId", s.name AS "sellerName", s."verifiedSeller",
                  (SELECT count(*) FROM "Listing" l WHERE l."sellerId" = s.id) AS listings
             FROM "Profile" p LEFT JOIN "Seller" s ON s."ownerId" = p.id LEFT JOIN "Profile" c ON c.id = $5
            WHERE ($1::text IS NULL OR p.id = $3 OR p.email ILIKE $1 OR p."displayName" ILIKE $1 OR p.phone LIKE $2 OR s.name ILIKE $1)
              AND CASE $4 WHEN 'pending_identity' THEN p."verificationStatus" = 'pending'
                          WHEN 'verified' THEN p."verificationStatus" = 'verified'
                          WHEN 'enforced' THEN p."enforcementState" <> 'good_standing'
                          WHEN 'sellers' THEN s.id IS NOT NULL
                          ELSE true END
              AND ($5::uuid IS NULL OR p."createdAt" < c."createdAt" OR (p."createdAt" = c."createdAt" AND p.id >= c.id))
            ORDER BY p."createdAt" DESC, p.id LIMIT $6 OFFSET CASE WHEN $5 IS NULL THEN 0 ELSE 1 END"#,
    )
    .bind((!q.is_empty()).then(|| format!("%{q}%")))
    .bind(format!("%{digits}%"))
    .bind(account_id(&q))
    .bind(filter.as_str())
    .bind(cursor.and_then(account_id))
    .bind(PAGE as i64 + 1)
    .fetch_all(db)
    .await?;
    let more = found.len() > PAGE;
    let rows: Vec<AdminUserRow> = found.into_iter().take(PAGE).map(Into::into).collect();
    Ok(AdminUserPage {
        next_cursor: rows.last().filter(|_| more).map(|row| row.id),
        rows,
    })
}

// ---- One account

#[derive(Debug, Serialize)]
pub struct AdminUserDetail {
    pub profile: AccountProfile,
    pub seller: Option<AccountSeller>,
    pub identity: Vec<IdentityCheck>,
    pub reports: ReportCounts,
    pub enforcement: Vec<EnforcementStep>,
    pub audit: Vec<AuditLine>,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct AccountProfile {
    pub id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub phone: Option<String>,
    pub locale: Option<String>,
    pub account_type: Option<String>,
    pub business_name: Option<String>,
    pub created_at: DbTime,
    pub last_seen_at: Option<DbTime>,
    pub tos_accepted_at: Option<DbTime>,
    pub trust_score: i32,
    pub trust_tier: String,
    pub false_report_strikes: i32,
    pub enforcement_state: String,
    pub enforcement_until: Option<DbTime>,
    pub verification_status: String,
    pub verification_tier: Option<String>,
    pub verification_method: Option<String>,
    pub verified_at: Option<DbTime>,
    pub document_expires_at: Option<DbTime>,
    pub compliance_flag: Option<String>,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct AccountSeller {
    pub id: String,
    pub name: String,
    pub verified: bool,
    pub verified_seller: bool,
    pub official_partner: bool,
    pub member_since: DbTime,
    pub legal_name: Option<String>,
    pub tax_code: Option<String>,
    pub verified_until: Option<DbTime>,
    #[sqlx(flatten)]
    pub listings: ListingCounts,
    #[sqlx(skip)]
    pub verification_cases: Vec<VerificationCase>,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct ListingCounts {
    pub total: i64,
    pub active: i64,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct VerificationCase {
    pub id: String,
    pub status: String,
    pub submitted_at: Option<DbTime>,
    pub reviewed_at: Option<DbTime>,
    pub reviewed_by: Option<String>,
}

/// ⚠️ The country of residence never without its source: the code that decides on it ignores a country that has none.
#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct IdentityCheck {
    pub id: String,
    pub tier: String,
    pub method: String,
    pub status: String,
    pub submitted_at: DbTime,
    pub decided_at: Option<DbTime>,
    pub decided_by: Option<String>,
    pub reject_reason: Option<String>,
    pub document_expires_at: Option<DbTime>,
    pub nationality: Option<String>,
    pub residence_country: Option<String>,
    pub residence_source: Option<String>,
}

/// Those the person made, and those about the person or the shop.
#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct ReportCounts {
    pub filed: i64,
    pub against: i64,
    pub open_against: i64,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct EnforcementStep {
    pub id: String,
    pub state: String,
    pub reason: String,
    pub status: String,
    pub decided_by: String,
    pub created_at: DbTime,
    pub expires_at: Option<DbTime>,
    pub lifted_at: Option<DbTime>,
    pub admin_note: Option<String>,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct AuditLine {
    pub occurred_at: DbTime,
    pub actor_type: String,
    pub actor_id: Option<String>,
    pub action: String,
}

/// `None`: no such account, or no id at all.
///
/// ⚠️ As in TypeScript: the audit rows are found by the text of `id`, so an id in capital letters shows the account without them.
///
/// # Errors
/// The database's. Without the audit log the rest is still shown.
pub async fn get_admin_user_detail(db: &Db, id: &str) -> Result<Option<AdminUserDetail>, DbError> {
    let Some(profile) = account_id(id) else {
        return Ok(None);
    };
    let found = sqlx::query_as(
        r#"SELECT id, email, "displayName", phone, locale, "accountType", "businessName", "createdAt", "lastSeenAt", "tosAcceptedAt",
                  "trustScore", "trustTier", "falseReportStrikes", "enforcementState", "enforcementUntil", "verificationStatus",
                  "verificationTier", "verificationMethod", "verifiedAt", "documentExpiresAt", "complianceFlag"
             FROM "Profile" WHERE id = $1"#,
    )
    .bind(profile)
    .fetch_optional(db);
    let seller = sqlx::query_as(
        r#"SELECT s.id, s.name, s.verified, s."verifiedSeller", s."officialPartner", s."memberSince", s."legalName", s."taxCode",
                  s."verifiedUntil", l.total, l.active
             FROM "Seller" s,
                  LATERAL (SELECT count(*) AS total, count(*) FILTER (WHERE status = 'active') AS active
                             FROM "Listing" WHERE "sellerId" = s.id) l
            WHERE s."ownerId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(db);
    let reports = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM "Report" WHERE "reporterProfileId" = $1) AS filed, about.*
             FROM (SELECT count(*) AS against, count(*) FILTER (WHERE status = 'open') AS "openAgainst" FROM "Report"
                    WHERE "targetProfileId" = $1 OR "targetSellerId" = (SELECT id FROM "Seller" WHERE "ownerId" = $1)) about"#,
    )
    .bind(profile)
    .fetch_one(db);
    let (found, seller, reports): (Option<AccountProfile>, Option<AccountSeller>, ReportCounts) =
        tokio::try_join!(found, seller, reports)?;
    let Some(found) = found else {
        return Ok(None);
    };

    let cases = sqlx::query_as(
        r#"SELECT id, status, "submittedAt", "reviewedAt", "reviewedBy" FROM "SellerVerification" WHERE "sellerId" = $1
            ORDER BY "createdAt" DESC, id LIMIT 5"#,
    )
    .bind(seller.as_ref().map(|seller| seller.id.clone()))
    .fetch_all(db);
    let identity = sqlx::query_as(
        r#"SELECT id, tier, method, status, "submittedAt", "decidedAt", "decidedBy", "rejectReason", "documentExpiresAt", nationality,
                  "residenceCountry", "residenceSource"
             FROM identity_verifications WHERE "profileId" = $1 ORDER BY "submittedAt" DESC, id LIMIT 10"#,
    )
    .bind(profile)
    .fetch_all(db);
    let enforcement = sqlx::query_as(
        r#"SELECT id, state, reason, status, "decidedBy", "createdAt", "expiresAt", "liftedAt", "adminNote"
             FROM "EnforcementAction" WHERE "profileId" = $1 ORDER BY "createdAt" DESC, id LIMIT 10"#,
    )
    .bind(profile)
    .fetch_all(db);
    // The switch of the price alerts must not push what matters out of the fifteen.
    let audit = sqlx::query_as(
        r#"SELECT "occurredAt", "actorType", "actorId", action FROM compliance_audit
            WHERE "subjectType" = 'profile' AND "subjectId" = $1 AND action NOT IN ('saved.price_alerts.on', 'saved.price_alerts.off')
            ORDER BY "occurredAt" DESC, id DESC LIMIT 15"#,
    )
    .bind(id)
    .fetch_all(db);
    let audit = async {
        Ok(audit.await.unwrap_or_else(|error| {
            let error = DbError::from(error);
            tracing::warn!(%error, "[admin/users] the audit log could not be read");
            Vec::new()
        }))
    };
    let (cases, identity, enforcement, audit) =
        tokio::try_join!(cases, identity, enforcement, audit)?;
    Ok(Some(AdminUserDetail {
        profile: found,
        seller: seller.map(|seller| AccountSeller {
            verification_cases: cases,
            ..seller
        }),
        identity,
        reports,
        enforcement,
        audit,
    }))
}

// ---- The revocation

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevokeCode {
    NotFound,
    NothingToRevoke,
    IllegalTransition,
}

impl RevokeCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NothingToRevoke => "nothing_to_revoke",
            Self::IllegalTransition => "illegal_transition",
        }
    }
}

/// Takes a person's verification back, which only an admin or an authority may do, and from which the person has no way back alone.
///
/// Every verified or expired check becomes `revoked`. A check that waits is rejected in the same act: approving it from the queue would give
/// the status back without a decision. The profile is set here too, since one without such a check derives no status it may move to. And the
/// audit row is written once, by the call that made the change.
///
/// Call it inside `Db::run_to_end`: what follows from the change runs after the commit.
///
/// # Errors
/// The database's. When the recompute fails, the revocation stands; a second try finishes it.
pub async fn revoke_identity(
    cx: &Cx,
    profile: Uuid,
    admin: &str,
    reason: &str,
    now: DbTime,
) -> Result<Result<VerificationStatus, RevokeCode>, Error> {
    let effects = SiteEffects(cx.db.clone());
    let status: Option<String> =
        sqlx::query_scalar(r#"SELECT "verificationStatus" FROM "Profile" WHERE id = $1"#)
            .bind(profile)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let Some(status) = status else {
        return Ok(Err(RevokeCode::NotFound));
    };
    if !REVOCABLE.contains(&status.as_str()) {
        // Revoked already: a second try is how staff finish one whose trust and enforcement did not follow.
        if status == VerificationStatus::Revoked.as_str() {
            recompute_verification(cx, &effects, profile, now).await?;
        }
        return Ok(Err(RevokeCode::NothingToRevoke));
    }
    let admin = admin.to_owned();
    let reason = utf16_truncate(trim(reason), REASON_MAX);
    let revoked = cx.db.transaction(move |tx| {
        Box::pin(async move {
            // First the lock of the teacher's messages: a thread being opened on the old status is committed before this, and one opened
            // later sees it.
            teacher_dm_lock(tx, profile).await?;
            // Then the profile, before any check: the second of two revocations waits here and finds it revoked. NO KEY: rows that only
            // name the profile do not wait for it.
            let from: Option<String> = sqlx::query_scalar(
                r#"SELECT "verificationStatus" FROM "Profile" WHERE id = $1 FOR NO KEY UPDATE"#,
            )
            .bind(profile)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(from) = from.filter(|from| REVOCABLE.contains(&from.as_str())) else {
                return Ok(false);
            };
            let checks = r#"UPDATE identity_verifications SET status = $3, "decidedAt" = $4, "decidedBy" = $5, "rejectReason" = 'manual'
                             WHERE "profileId" = $1 AND status = ANY($2)"#;
            let taken_back = sqlx::query(checks)
                .bind(profile)
                .bind(REVOCABLE)
                .bind("revoked")
                .bind(now)
                .bind(&admin)
                .execute(&mut **tx)
                .await?;
            sqlx::query(checks)
                .bind(profile)
                .bind(["pending"])
                .bind("rejected")
                .bind(now)
                .bind(&admin)
                .execute(&mut **tx)
                .await?;
            // The tier and the method of the revoked check stay; without a check to name them there is nothing to show.
            sqlx::query(
                r#"UPDATE "Profile" SET "verificationStatus" = 'revoked', "verifiedAt" = NULL, "updatedAt" = $3,
                          "verificationTier" = CASE WHEN $2 THEN "verificationTier" END,
                          "verificationMethod" = CASE WHEN $2 THEN "verificationMethod" END
                    WHERE id = $1"#,
            )
            .bind(profile)
            .bind(taken_back.rows_affected() > 0)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            append_audit(
                tx,
                AuditInput {
                    actor_type: ActorType::Admin,
                    actor_id: Some(&admin),
                    actor_ip: None,
                    action: "identity.revoked",
                    subject_type: SubjectType::Profile,
                    subject_id: &profile.to_string(),
                    detail: &json!({ "reason": reason, "from": from }),
                    legal_basis: None,
                },
            )
            .await?;
            Ok::<_, DbError>(true)
        })
    });
    let revoked = revoked.await?;
    // What follows from it: trust, enforcement, pages. Without a check it derives another status and leaves `revoked` standing.
    let now_is = recompute_verification(cx, &effects, profile, now).await?;
    if !revoked {
        return Ok(Err(RevokeCode::NothingToRevoke));
    }
    if now_is.illegal_transition.is_some() && now_is.status != VerificationStatus::Revoked {
        return Ok(Err(RevokeCode::IllegalTransition));
    }
    Ok(Ok(now_is.status))
}
