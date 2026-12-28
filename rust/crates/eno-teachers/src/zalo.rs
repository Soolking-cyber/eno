//! `src/lib/teachers/zalo.ts`; unit `shared:lib/teachers#11`, note `shared-lib_teachers-11.md`.
//!
//! "Zalo for urgent cover": the one way a school gets a teacher's number without the teacher answering first. A teacher with cover
//! lessons on may switch a number on; a business account may see it, a few a day, and the teacher is told each time.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::contact::zalo_href;
use eno_base::enforcement_machine::blocks_messaging;
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_base::teachers_constants::{
    HOME_HIDDEN_TEACHER_LISTING_IDS, TEACHER_LISTING_TYPE, TeacherDmNext, TeacherDmTier,
};
use eno_base::teachers_cover::COVER_CONSENT_VERSION;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, LockKey, Tx, TxOptions, cuid, sqlx};
use eno_send::teachers_zalo_rules::{
    COVER_ZALO_NOTICE_VERSION, ZALO_REVEAL_PER_TEACHER_UNVERIFIED, ZALO_REVEAL_POOL,
    normalize_vn_mobile,
};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::enforcement::get_enforcement;
use eno_trust::user_blocks::is_blocked_between;
use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::dm_lock::teacher_dm_lock;
use crate::dm_quota::{PoolSecret, pool_key_for, teacher_dm_tier, vn_day_window};

/// `ZALO_REVEAL_LIMITS` of `zalo-rules.ts`: new teachers' numbers a day, below business verification and with it.
const LIMIT_SCHOOL: i64 = 1;
const LIMIT_VERIFIED: i64 = 20;

/// The bell a teacher gets for each new disclosure.
const SEEN_TYPE: &str = "teacher_zalo_seen";
const SEEN_URL: &str = "/teachers/cover-zalo";
/// Stored as written, in both languages: it names the school, so it is never machine translated.
const SEEN_TITLE: &str = "Một trường đã xem số Zalo của bạn · A school saw your Zalo number";
const NO_NAME: &str = "A school (no name given)";

/// The name is the account's own words, so it is quoted: it must read as an account called that, never as eno speaking.
fn seen_body(school: &str) -> String {
    format!(
        "Tài khoản trường “{school}” đã xem số Zalo dạy thay khẩn của bạn. · The school account “{school}” saw your Zalo number for urgent cover."
    )
}

/// `maxWait: 5_000, timeout: 10_000`.
fn tx_options() -> TxOptions {
    TxOptions {
        wait: Duration::from_secs(5),
        ..TxOptions::limit(Duration::from_secs(10))
    }
}

/// How many of the schools that saw the number the page lists.
const SEEN_BY_SHOWN: i64 = 100;
/// At most this many reveals in flight in one process: each holds a transaction's connection while it reads through the pool.
const REVEAL_SLOTS: usize = 3;
const SWEEP_PAGE: i64 = 200;
const SWEEP_PAGES: i64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZaloTier {
    School,
    Verified,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZaloReason {
    BusinessOnly,
    Suspended,
    Revoked,
    Limit,
    Pool,
    TeacherCap,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZaloStanding {
    /// The teacher offers Zalo for urgent cover right now, to this viewer.
    pub available: bool,
    /// This viewer already saw the current grant.
    pub revealed: bool,
    pub tier: ZaloTier,
    pub limit: i64,
    pub used: i64,
    pub remaining: i64,
    pub reset_at: String,
    /// Why the next new reveal would be refused.
    pub reason: Option<ZaloReason>,
    /// What lifts the cap.
    pub next: Option<TeacherDmNext>,
}

/// The page's compare-and-set base: the profile it was read from, and the stamps.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverZaloBase {
    pub profile: Option<String>,
    pub at: Option<DbTime>,
    pub withdrawn_at: Option<DbTime>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeenBy {
    pub name: String,
    pub at: DbTime,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverZaloState {
    pub has_profile: bool,
    /// Cover is on under today's cover notice.
    pub cover_on: bool,
    pub on: bool,
    pub zalo: Option<String>,
    /// Granted under an older notice: off for schools until switched on again.
    pub stale: bool,
    pub base: CoverZaloBase,
    pub phone_suggestion: Option<String>,
    pub notice_version: &'static str,
    /// The latest first.
    pub seen_by: Vec<SeenBy>,
    pub seen_by_total: i64,
}

#[derive(Debug)]
pub enum SaveZaloError {
    /// The page showed an older notice: reload.
    NoticeChanged,
    /// Changed in another window.
    Changed,
    /// Not a Vietnamese mobile number.
    InvalidZalo,
    /// Cover lessons are not on.
    CoverOff,
    Db(DbError),
}

impl SaveZaloError {
    /// The message of the TypeScript error.
    #[must_use]
    pub const fn message(&self) -> Option<&'static str> {
        match self {
            Self::NoticeChanged => Some("zalo_notice_changed"),
            Self::Changed => Some("zalo_changed"),
            Self::InvalidZalo => Some("zalo_invalid:zalo"),
            Self::CoverOff => Some("zalo_invalid:cover"),
            Self::Db(_) => None,
        }
    }
}

impl From<DbError> for SaveZaloError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for SaveZaloError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// What a cover save tells [`withdraw_zalo_for_cover_off`].
#[derive(Clone, Copy, Debug)]
pub struct WithdrawZalo<'a> {
    pub profile_id: Uuid,
    pub teacher_profile_id: &'a str,
    /// What the save leaves `coverOpen` at.
    pub cover_open: bool,
    pub actor_ip: Option<&'a str>,
    /// The daily sweep: the log says eno did it.
    pub by_sweep: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RevealResult {
    Ok {
        #[serde(serialize_with = "yes")]
        ok: (),
        zalo: String,
        href: String,
        standing: ZaloStanding,
    },
    Refused {
        #[serde(serialize_with = "no")]
        ok: (),
        reason: ZaloReason,
        standing: ZaloStanding,
    },
}

fn yes<S: serde::Serializer>((): &(), s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(true)
}

fn no<S: serde::Serializer>((): &(), s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepZalo {
    pub pool_keys_erased: u64,
    pub counts_deleted: u64,
    pub numbers_deleted: u64,
}

/// The reveals in flight. One for the whole process.
#[derive(Clone, Debug, Default)]
pub struct RevealSlots(Arc<AtomicUsize>);

/// A place taken; dropping it gives it back.
struct Slot(Arc<AtomicUsize>);

impl RevealSlots {
    fn take(&self) -> Option<Slot> {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < REVEAL_SLOTS).then_some(n + 1)
            })
            .ok()
            .map(|_| Slot(Arc::clone(&self.0)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

// The teacher's own.

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Own {
    id: String,
    cover_open: bool,
    cover_consent_version: Option<String>,
    phone: Option<String>,
    cover_zalo: Option<String>,
    cover_zalo_at: Option<DbTime>,
    cover_zalo_version: Option<String>,
    cover_zalo_withdrawn_at: Option<DbTime>,
}

async fn own_row(on: impl PgExecutor<'_>, profile: Uuid) -> Result<Option<Own>, sqlx::Error> {
    sqlx::query_as(
        r#"SELECT t."id", t."coverOpen", t."coverConsentVersion", p."phone", p."coverZalo", p."coverZaloAt", p."coverZaloVersion",
                  p."coverZaloWithdrawnAt"
           FROM "TeacherProfile" t LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t."id"
           WHERE t."profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(on)
    .await
}

fn cover_is_on(open: bool, consent: Option<&str>) -> bool {
    open && consent == Some(COVER_CONSENT_VERSION)
}

fn has_text(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.is_empty())
}

/// The teacher's own Zalo state. Never cached.
pub async fn read_cover_zalo(db: &Db, profile: Uuid) -> Result<CoverZaloState, DbError> {
    let tp = own_row(db, profile).await?;
    let (mut seen, mut total) = (Vec::new(), 0);
    if let Some(tp) = &tp {
        let rows: Vec<(String, DbTime)> = sqlx::query_as(
            r#"SELECT "viewerName", "revealedAt" FROM "TeacherZaloReveal" WHERE "teacherProfileId" = $1
               ORDER BY "revealedAt" DESC, "id" LIMIT $2"#,
        )
        .bind(&tp.id)
        .bind(SEEN_BY_SHOWN)
        .fetch_all(db)
        .await?;
        seen = rows
            .into_iter()
            .map(|(name, at)| SeenBy { name, at })
            .collect();
        total = sqlx::query_scalar(
            r#"SELECT count(*) FROM "TeacherZaloReveal" WHERE "teacherProfileId" = $1"#,
        )
        .bind(&tp.id)
        .fetch_one(db)
        .await?;
    }
    let p = tp.as_ref();
    let zalo = p.and_then(|p| p.cover_zalo.clone());
    let on = has_text(zalo.as_deref());
    Ok(CoverZaloState {
        has_profile: p.is_some(),
        cover_on: p.is_some_and(|p| cover_is_on(p.cover_open, p.cover_consent_version.as_deref())),
        on,
        stale: on
            && p.and_then(|p| p.cover_zalo_version.as_deref()) != Some(COVER_ZALO_NOTICE_VERSION),
        base: CoverZaloBase {
            profile: p.map(|p| p.id.clone()),
            at: p.and_then(|p| p.cover_zalo_at),
            withdrawn_at: p.and_then(|p| p.cover_zalo_withdrawn_at),
        },
        phone_suggestion: p
            .and_then(|p| p.phone.as_deref())
            .and_then(normalize_vn_mobile),
        zalo,
        notice_version: COVER_ZALO_NOTICE_VERSION,
        seen_by: seen,
        seen_by_total: total,
    })
}

/// `sameStamp`: what the page sent is the stored instant. A text in a form `Date.parse` only guesses at is a mismatch.
fn same_stamp(sent: Option<&Value>, stored: Option<DbTime>) -> bool {
    match (sent, stored) {
        (None | Some(Value::Null), stored) => stored.is_none(),
        (Some(Value::String(sent)), Some(stored)) => {
            js_compat::date::parse(sent).is_ok_and(|ms| ms == stored.millis() as f64)
        }
        _ => false,
    }
}

/// The teacher's switch. `raw`: `{on: true, zalo, zaloNotice, base: {profile, at, withdrawnAt}}` or `{on: false}`. Without a profile
/// the state comes back with `has_profile` false.
pub async fn save_cover_zalo(
    db: &Db,
    profile: Uuid,
    raw: &Value,
    actor_ip: Option<&str>,
) -> Result<CoverZaloState, SaveZaloError> {
    let on = raw.get("on") == Some(&Value::Bool(true));
    let mut zalo = None;
    if on {
        if raw.get("zaloNotice").and_then(Value::as_str) != Some(COVER_ZALO_NOTICE_VERSION) {
            return Err(SaveZaloError::NoticeChanged);
        }
        let number = raw
            .get("zalo")
            .and_then(Value::as_str)
            .and_then(normalize_vn_mobile);
        zalo = Some(number.ok_or(SaveZaloError::InvalidZalo)?);
    }
    let base = raw.get("base").cloned().unwrap_or(Value::Null);
    let ip = actor_ip.map(str::to_owned);
    let saved = db
        .transaction_with(tx_options(), move |tx| {
            Box::pin(async move { save_in_tx(tx, profile, zalo, &base, ip.as_deref()).await })
        })
        .await?;
    let mut state = read_cover_zalo(db, profile).await?;
    if !saved {
        state.has_profile = false;
    }
    Ok(state)
}

/// `zalo`: the number to switch on, `None` to switch off. `false`: there is no profile.
async fn save_in_tx(
    tx: &mut Tx<'_>,
    profile: Uuid,
    zalo: Option<String>,
    base: &Value,
    actor_ip: Option<&str>,
) -> Result<bool, SaveZaloError> {
    // The teacher's own lock: every profile and cover save takes it, and so does a reveal.
    tx.lock(&LockKey::text(format!("teacher:{profile}")))
        .await?;
    let Some(tp) = own_row(&mut **tx, profile).await? else {
        return Ok(false);
    };
    let now = DbTime::now();
    let Some(zalo) = zalo else {
        // Off is never refused: the number is deleted and the withdrawal stamped.
        if !has_text(tp.cover_zalo.as_deref()) {
            return Ok(true);
        }
        sqlx::query(
            r#"UPDATE "TeacherPrivate" SET "coverZalo" = NULL, "coverZaloWithdrawnAt" = $2, "updatedAt" = $2
               WHERE "teacherProfileId" = $1"#,
        )
        .bind(&tp.id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        let detail = json!({"teacherProfileId": tp.id, "reason": "teacher"});
        audit(tx, profile, actor_ip, "teacher.zalo.off", &detail, false).await?;
        return Ok(true);
    };
    // Compare and set: what the page loaded is still stored, on the same profile.
    if base.get("profile").and_then(Value::as_str) != Some(tp.id.as_str())
        || !same_stamp(base.get("at"), tp.cover_zalo_at)
        || !same_stamp(base.get("withdrawnAt"), tp.cover_zalo_withdrawn_at)
    {
        return Err(SaveZaloError::Changed);
    }
    if !cover_is_on(tp.cover_open, tp.cover_consent_version.as_deref()) {
        return Err(SaveZaloError::CoverOff);
    }
    if tp.cover_zalo.as_deref() == Some(zalo.as_str())
        && tp.cover_zalo_version.as_deref() == Some(COVER_ZALO_NOTICE_VERSION)
    {
        return Ok(true);
    }
    let action = if has_text(tp.cover_zalo.as_deref()) {
        "teacher.zalo.changed"
    } else {
        "teacher.zalo.on"
    };
    // Every grant a new instant: a reveal is told apart by this stamp.
    let grant_at = match tp.cover_zalo_at {
        Some(at) if at >= now => DbTime::from_millis(at.millis() + 1).unwrap_or(now),
        _ => now,
    };
    sqlx::query(
        r#"INSERT INTO "TeacherPrivate" ("teacherProfileId", "coverZalo", "coverZaloAt", "coverZaloVersion", "updatedAt")
           VALUES ($1, $2, $3, $4, $5)
           ON CONFLICT ("teacherProfileId") DO UPDATE SET "coverZalo" = excluded."coverZalo", "coverZaloAt" = excluded."coverZaloAt",
               "coverZaloVersion" = excluded."coverZaloVersion", "updatedAt" = excluded."updatedAt""#,
    )
    .bind(&tp.id)
    .bind(&zalo)
    .bind(grant_at)
    .bind(COVER_ZALO_NOTICE_VERSION)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let detail = json!({"teacherProfileId": tp.id, "notice": COVER_ZALO_NOTICE_VERSION});
    audit(tx, profile, actor_ip, action, &detail, false).await?;
    Ok(true)
}

/// Cover off deletes the number: called inside every save that writes the cover columns, under its `teacher:` lock. `true`: a number
/// was there and is gone.
pub async fn withdraw_zalo_for_cover_off(
    tx: &mut Tx<'_>,
    a: WithdrawZalo<'_>,
) -> Result<bool, DbError> {
    if a.cover_open {
        return Ok(false);
    }
    // updatedAt: as TypeScript, whose raw statement leaves it alone.
    let cleared = sqlx::query(
        r#"UPDATE "TeacherPrivate" SET "coverZalo" = NULL, "coverZaloWithdrawnAt" = $2
           WHERE "teacherProfileId" = $1 AND "coverZalo" IS NOT NULL"#,
    )
    .bind(a.teacher_profile_id)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if cleared != 1 {
        return Ok(false);
    }
    note_cover_off(
        tx,
        a.profile_id,
        a.teacher_profile_id,
        a.actor_ip,
        a.by_sweep,
    )
    .await?;
    Ok(true)
}

async fn note_cover_off(
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    teacher_profile_id: &str,
    actor_ip: Option<&str>,
    by_sweep: bool,
) -> Result<(), DbError> {
    let reason = if by_sweep {
        "sweep_cover_off"
    } else {
        "cover_off"
    };
    let detail = json!({"teacherProfileId": teacher_profile_id, "reason": reason});
    let action = "teacher.zalo.off";
    audit(tx, profile_id, actor_ip, action, &detail, by_sweep).await
}

/// A row of the compliance log, never with the number. A log busy for 2 s fails the save. The wait is put back afterwards: this can run
/// in the middle of a cover save.
async fn audit(
    tx: &mut Tx<'_>,
    profile: Uuid,
    actor_ip: Option<&str>,
    action: &str,
    detail: &Value,
    system: bool,
) -> Result<(), DbError> {
    let was: String = sqlx::query_scalar("SELECT current_setting('lock_timeout') AS was")
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("SELECT set_config('lock_timeout', '2000ms', true)")
        .execute(&mut **tx)
        .await?;
    let profile = profile.to_string();
    append_audit(
        tx,
        AuditInput {
            actor_type: if system {
                ActorType::System
            } else {
                ActorType::User
            },
            actor_id: (!system).then_some(profile.as_str()),
            actor_ip,
            action,
            subject_type: SubjectType::Profile,
            subject_id: &profile,
            detail,
            legal_basis: None::<LegalBasisKey>,
        },
    )
    .await?;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(was)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// The school's side.

/// The teacher behind a listing, when it offers Zalo for urgent cover right now.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TargetRow {
    id: String,
    profile_id: Uuid,
    cover_open: bool,
    cover_consent_version: Option<String>,
    cover_zalo: Option<String>,
    cover_zalo_at: Option<DbTime>,
    cover_zalo_version: Option<String>,
}

struct Target {
    teacher_profile_id: String,
    teacher_account_id: Uuid,
    zalo: String,
    grant_at: DbTime,
}

async fn target_of(
    on: impl PgExecutor<'_>,
    listing_id: &str,
) -> Result<Option<Target>, sqlx::Error> {
    if HOME_HIDDEN_TEACHER_LISTING_IDS.contains(&listing_id) {
        return Ok(None);
    }
    let row: Option<TargetRow> = sqlx::query_as(
        r#"SELECT t."id", t."profileId", t."coverOpen", t."coverConsentVersion", p."coverZalo", p."coverZaloAt", p."coverZaloVersion"
           FROM "TeacherProfile" t
           JOIN "Listing" l ON l."id" = t."listingId"
           LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t."id"
           WHERE t."listingId" = $1 AND t."status" = 'live' AND l."status" = 'active' AND l."verified" AND l."listingType" = $2
           LIMIT 1"#,
    )
    .bind(listing_id)
    .bind(TEACHER_LISTING_TYPE)
    .fetch_optional(on)
    .await?;
    Ok(row.and_then(|row| {
        if !cover_is_on(row.cover_open, row.cover_consent_version.as_deref())
            || row.cover_zalo_version.as_deref() != Some(COVER_ZALO_NOTICE_VERSION)
        {
            return None;
        }
        Some(Target {
            zalo: row.cover_zalo.filter(|z| !z.is_empty())?,
            grant_at: row.cover_zalo_at?,
            teacher_profile_id: row.id,
            teacher_account_id: row.profile_id,
        })
    }))
}

/// Who is asking.
struct Viewer {
    tier: ZaloTier,
    limit: i64,
    next: Option<TeacherDmNext>,
    reason: Option<ZaloReason>,
    name: String,
    pooled: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Asker {
    account_type: Option<String>,
    email: Option<String>,
    business_name: Option<String>,
    shop_name: Option<String>,
}

/// The business's name: its storefront's, else the one given at business onboarding, never the person's display name.
fn school_name(shop: Option<&str>, business: Option<&str>) -> String {
    let own = [shop, business]
        .into_iter()
        .flatten()
        .find(|name| !name.is_empty())
        .unwrap_or_default();
    // As `slice(0, 80)` and then stored: half of a split character is U+FFFD.
    let name = utf16_truncate(trim(own), 80);
    if name.is_empty() {
        NO_NAME.to_owned()
    } else {
        name
    }
}

/// Every read goes through the pool, also under the reveal's locks.
async fn viewer_of(db: &Db, viewer: Uuid, now: DbTime) -> Result<Viewer, DbError> {
    let row: Option<Asker> = sqlx::query_as(
        r#"SELECT p."accountType", p."email", p."businessName", s."name" AS "shopName"
           FROM "Profile" p LEFT JOIN "Seller" s ON s."ownerId" = p."id" WHERE p."id" = $1"#,
    )
    .bind(viewer)
    .fetch_optional(db)
    .await?;
    let row = row.as_ref();
    let name = school_name(
        row.and_then(|r| r.shop_name.as_deref()),
        row.and_then(|r| r.business_name.as_deref()),
    );
    let none = |reason, next, name| Viewer {
        tier: ZaloTier::None,
        limit: 0,
        next,
        reason: Some(reason),
        name,
        pooled: false,
    };
    // A review seat never sees a teacher's number, business or not.
    if is_review_seat_email(row.and_then(|r| r.email.as_deref())) {
        return Ok(none(
            ZaloReason::BusinessOnly,
            Some(TeacherDmNext::None),
            name,
        ));
    }
    if row.and_then(|r| r.account_type.as_deref()) != Some("business") {
        let next = Some(TeacherDmNext::SwitchToBusiness);
        return Ok(none(ZaloReason::BusinessOnly, next, name));
    }
    if blocks_messaging(get_enforcement(db, viewer).await?.0) {
        return Ok(none(ZaloReason::Suspended, None, name));
    }
    let t = teacher_dm_tier(db, viewer, now).await?;
    let school = |next| Viewer {
        tier: ZaloTier::School,
        limit: LIMIT_SCHOOL,
        next: Some(next),
        reason: None,
        name: name.clone(),
        pooled: true,
    };
    Ok(match t.tier {
        TeacherDmTier::Revoked => none(ZaloReason::Revoked, Some(TeacherDmNext::None), name),
        TeacherDmTier::Business => Viewer {
            tier: ZaloTier::Verified,
            limit: LIMIT_VERIFIED,
            next: Some(TeacherDmNext::Tomorrow),
            reason: None,
            name,
            pooled: false,
        },
        // Below business verification: identity first, then the business.
        TeacherDmTier::Identity => school(t.next),
        TeacherDmTier::Unverified => school(if t.next == TeacherDmNext::AddPhone {
            TeacherDmNext::VerifyIdentity
        } else {
            t.next
        }),
    })
}

#[derive(Clone, Copy, Default, sqlx::FromRow)]
struct Counts {
    used: i64,
    pool: i64,
    teacher: i64,
    seen: bool,
}

async fn counts_of(
    on: impl PgExecutor<'_>,
    viewer: Uuid,
    target: Option<&Target>,
    day: &str,
    pool_key: &str,
) -> Result<Counts, sqlx::Error> {
    // Without a target the two counts of it compare with NULL and are zero.
    sqlx::query_as(
        r#"SELECT
             (SELECT count(*) FROM "TeacherZaloReveal" WHERE "viewerProfileId" = $1 AND "day" = $2) AS used,
             (SELECT count(*) FROM "TeacherZaloReveal" WHERE "poolKey" = $3 AND "day" = $2) AS pool,
             (SELECT count(*) FROM "TeacherZaloReveal" WHERE "teacherProfileId" = $4 AND "day" = $2 AND "poolKey" IS NOT NULL) AS teacher,
             EXISTS (SELECT 1 FROM "TeacherZaloReveal" WHERE "viewerProfileId" = $1 AND "teacherProfileId" = $4 AND "grantAt" = $5) AS seen"#,
    )
    .bind(viewer)
    .bind(day)
    .bind(pool_key)
    .bind(target.map(|t| t.teacher_profile_id.as_str()))
    .bind(target.map(|t| t.grant_at))
    .fetch_one(on)
    .await
}

fn refusal(v: &Viewer, c: Counts) -> Option<ZaloReason> {
    if v.reason.is_some() {
        v.reason
    } else if c.seen {
        None
    } else if c.used >= v.limit {
        Some(ZaloReason::Limit)
    } else if v.pooled && c.pool >= ZALO_REVEAL_POOL {
        Some(ZaloReason::Pool)
    } else if v.pooled && c.teacher >= ZALO_REVEAL_PER_TEACHER_UNVERIFIED {
        Some(ZaloReason::TeacherCap)
    } else {
        None
    }
}

fn standing_of(v: &Viewer, c: Counts, available: bool, reset_at: DbTime) -> ZaloStanding {
    let reason = if available { refusal(v, c) } else { v.reason };
    ZaloStanding {
        available,
        revealed: available && c.seen,
        tier: v.tier,
        limit: v.limit,
        used: c.used,
        remaining: (v.limit - c.used).max(0),
        reset_at: reset_at.to_string(),
        reason,
        next: reason.and(v.next),
    }
}

fn pool_key(cx: &Cx, ip: Option<&str>, day: &str) -> String {
    pool_key_for(&PoolSecret::new(&cx.config), ip, day)
}

/// May this viewer be shown the Zalo button for this teacher, and what would a tap do? Never the number.
pub async fn zalo_standing(
    cx: &Cx,
    viewer: Uuid,
    listing_id: &str,
    ip: Option<&str>,
    now: DbTime,
) -> Result<ZaloStanding, DbError> {
    let window = vn_day_window(now);
    let (v, target) = tokio::join!(
        viewer_of(&cx.db, viewer, now),
        target_of(&cx.db, listing_id)
    );
    let (v, target) = (v?, target?);
    let blocked = match &target {
        Some(t) => {
            t.teacher_account_id == viewer
                || is_blocked_between(cx, Some(viewer), Some(t.teacher_account_id)).await?
        }
        None => false,
    };
    // No oracle: an account that may not reveal learns nothing about whether this teacher offers Zalo.
    let live = target.filter(|_| !blocked && v.reason.is_none());
    let key = pool_key(cx, ip, &window.day);
    let c = counts_of(&cx.db, viewer, live.as_ref(), &window.day, &key).await?;
    Ok(standing_of(&v, c, live.is_some(), window.reset_at))
}

/// Shows the teacher's number to this viewer, or refuses and says why. `None`: no teacher here offers it to this viewer, one answer for
/// all causes.
pub async fn reveal_zalo(
    cx: &Cx,
    slots: &RevealSlots,
    viewer: Uuid,
    listing_id: &str,
    ip: Option<&str>,
    now: DbTime,
) -> Result<Option<RevealResult>, DbError> {
    let window = vn_day_window(now);
    let key = pool_key(cx, ip, &window.day);
    let Some(pre) = target_of(&cx.db, listing_id).await? else {
        return Ok(None);
    };
    if pre.teacher_account_id == viewer
        || viewer_of(&cx.db, viewer, now).await?.reason.is_some()
        || is_blocked_between(cx, Some(viewer), Some(pre.teacher_account_id)).await?
    {
        return Ok(None);
    }
    let Some(slot) = slots.take() else {
        let v = viewer_of(&cx.db, viewer, now).await?;
        return Ok(Some(RevealResult::Refused {
            ok: (),
            reason: ZaloReason::Busy,
            standing: standing_of(&v, Counts::default(), true, window.reset_at),
        }));
    };
    let ask = Ask {
        cx: cx.clone(),
        viewer,
        listing_id: listing_id.to_owned(),
        teacher_account_id: pre.teacher_account_id,
        day: window.day,
        pool_key: key,
        reset_at: window.reset_at,
        now,
    };
    // The place goes back when the transaction has ended, also when the visitor has left.
    cx.db
        .run_to_end(async move {
            let db = ask.cx.db.clone();
            let result = db
                .transaction_with(tx_options(), move |tx| {
                    Box::pin(async move { reveal_in_tx(tx, ask).await })
                })
                .await;
            drop(slot);
            result
        })
        .await
}

struct Ask {
    cx: Cx,
    viewer: Uuid,
    listing_id: String,
    /// The teacher found before the transaction.
    teacher_account_id: Uuid,
    day: String,
    pool_key: String,
    reset_at: DbTime,
    now: DbTime,
}

async fn reveal_in_tx(tx: &mut Tx<'_>, a: Ask) -> Result<Option<RevealResult>, DbError> {
    teacher_dm_lock(tx, a.viewer).await?;
    // Who is asking, read again under the viewer's lock: a revocation takes it too.
    let v = viewer_of(&a.cx.db, a.viewer, a.now).await?;
    if v.reason.is_some() {
        return Ok(None);
    }
    if v.pooled {
        tx.lock(&LockKey::text(format!("teacher-zalo-pool:{}", a.pool_key)))
            .await?;
    }
    tx.lock(&LockKey::text(format!("teacher:{}", a.teacher_account_id)))
        .await?;
    // The day, after the locks: a wait across midnight must not count on yesterday's quota.
    if vn_day_window(DbTime::now()).day != a.day {
        return Ok(Some(RevealResult::Refused {
            ok: (),
            reason: ZaloReason::Busy,
            standing: standing_of(&v, Counts::default(), true, a.reset_at),
        }));
    }
    let Some(target) = target_of(&mut **tx, &a.listing_id)
        .await?
        .filter(|t| t.teacher_account_id == a.teacher_account_id)
    else {
        return Ok(None);
    };
    if is_blocked_between(&a.cx, Some(a.viewer), Some(target.teacher_account_id)).await? {
        return Ok(None);
    }
    let c = counts_of(&mut **tx, a.viewer, Some(&target), &a.day, &a.pool_key).await?;
    if let Some(reason) = refusal(&v, c) {
        return Ok(Some(RevealResult::Refused {
            ok: (),
            reason,
            standing: standing_of(&v, c, true, a.reset_at),
        }));
    }
    let mut after = c;
    if !c.seen {
        sqlx::query(
            r#"INSERT INTO "TeacherZaloReveal" ("id", "viewerProfileId", "viewerName", "teacherProfileId", "grantAt", "day", "poolKey",
                   "revealedAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        )
        .bind(cuid())
        .bind(a.viewer)
        .bind(&v.name)
        .bind(&target.teacher_profile_id)
        .bind(target.grant_at)
        .bind(&a.day)
        .bind(v.pooled.then_some(a.pool_key.as_str()))
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "url", "read", "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, false, $7)"#,
        )
        .bind(cuid())
        .bind(target.teacher_account_id)
        .bind(SEEN_TYPE)
        .bind(SEEN_TITLE)
        .bind(seen_body(&v.name))
        .bind(SEEN_URL)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        let shared = i64::from(v.pooled);
        after = Counts {
            used: c.used + 1,
            pool: c.pool + shared,
            teacher: c.teacher + shared,
            seen: true,
        };
    }
    Ok(Some(RevealResult::Ok {
        ok: (),
        href: zalo_href(&target.zalo),
        standing: standing_of(&v, after, true, a.reset_at),
        zalo: target.zalo,
    }))
}

// Retention: the daily sweep.

/// A connection's code is erased the day after, as is the count of a school whose teacher deleted the profile; a number whose cover is
/// off is deleted. A number under an older notice stays while cover is on.
pub async fn sweep_zalo(db: &Db, now: DbTime) -> Result<SweepZalo, DbError> {
    let today = vn_day_window(now).day;
    let pool_keys_erased = erase_view_keys(db.one_write(), &today).await?;
    let counts_deleted = drop_orphan_views(db.one_write(), &today).await?;
    let mut numbers_deleted = 0;
    // A page that clears none ends it: a row that stays is one whose cover was switched on meanwhile.
    for _ in 0..SWEEP_PAGES {
        let off = numbers_to_drop(db, SWEEP_PAGE).await?;
        let page = off.len();
        let mut cleared = 0;
        for (teacher_profile_id, profile_id) in off {
            let done = db
                .transaction_with(tx_options(), move |tx| {
                    Box::pin(async move { sweep_one(tx, profile_id, &teacher_profile_id).await })
                })
                .await?;
            cleared += u64::from(done);
        }
        numbers_deleted += cleared;
        if i64::try_from(page).unwrap_or(SWEEP_PAGE) < SWEEP_PAGE || cleared == 0 {
            break;
        }
    }
    Ok(SweepZalo {
        pool_keys_erased,
        counts_deleted,
        numbers_deleted,
    })
}

/// The counts of a sweep now, in a transaction that the caller takes back. The numbers are counted, not erased: each would also write an
/// audit row, and wait for the lock of all of them.
pub async fn rehearse_zalo(tx: &mut Tx<'_>, now: DbTime) -> Result<SweepZalo, DbError> {
    let today = vn_day_window(now).day;
    let most = SWEEP_PAGE * SWEEP_PAGES;
    Ok(SweepZalo {
        pool_keys_erased: erase_view_keys(&mut **tx, &today).await?,
        counts_deleted: drop_orphan_views(&mut **tx, &today).await?,
        numbers_deleted: numbers_to_drop(&mut **tx, most).await?.len() as u64,
    })
}

// The rows are behind functions of scripts/rust-login-timers.sql: the service's login reads neither a number nor who looked at one.

async fn erase_view_keys(e: impl PgExecutor<'_>, today: &str) -> Result<u64, DbError> {
    let erased: i64 = sqlx::query_scalar("SELECT erase_cover_view_keys($1)")
        .bind(today)
        .fetch_one(e)
        .await?;
    Ok(erased.unsigned_abs())
}

async fn drop_orphan_views(e: impl PgExecutor<'_>, today: &str) -> Result<u64, DbError> {
    let gone: i64 = sqlx::query_scalar("SELECT drop_orphan_cover_views($1)")
        .bind(today)
        .fetch_one(e)
        .await?;
    Ok(gone.unsigned_abs())
}

async fn numbers_to_drop(
    e: impl PgExecutor<'_>,
    most: i64,
) -> Result<Vec<(String, Uuid)>, DbError> {
    let off = sqlx::query_as("SELECT teacher, account FROM cover_numbers_to_drop($1)");
    Ok(off.bind(most).fetch_all(e).await?)
}

/// Under the teacher's lock the function asks once more whether the cover is off.
async fn sweep_one(
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    teacher_profile_id: &str,
) -> Result<bool, DbError> {
    tx.lock(&LockKey::text(format!("teacher:{profile_id}")))
        .await?;
    let cleared: bool = sqlx::query_scalar("SELECT drop_cover_number($1)")
        .bind(teacher_profile_id)
        .fetch_one(&mut **tx)
        .await?;
    if cleared {
        note_cover_off(tx, profile_id, teacher_profile_id, None, true).await?;
    }
    Ok(cleared)
}

#[cfg(test)]
#[path = "zalo_tests.rs"]
mod tests;
