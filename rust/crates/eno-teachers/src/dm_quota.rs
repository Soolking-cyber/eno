//! `src/lib/teachers/dm-quota.ts`; unit `shared:lib/teachers#2`, note `shared-lib_teachers-2.md`.
//!
//! How many new teachers an account may write to on one day of Vietnam, and how often it may write to one who has not answered.
//!
//! The rung is worked out on every request: 0 for a revoked identity, 3 unverified, 10 with a live identity check, 30 with a verified
//! business on top. What counts is the threads that exist, so a refused try costs nothing and hiding a thread wins nothing. While sign-in
//! by phone is off, the unverified accounts on one connection also share [`TEACHER_DM_IP_POOL`] new threads a day.
//!
//! ⛔ [`teacher_dm_standing`] and [`may_write_to_teacher`] are early answers. What holds is [`open_teacher_thread`] and [`TeacherThread::hold`],
//! which decide under a lock.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use eno_base::auth_policy::PHONE_OTP_ENABLED;
use eno_base::business_verification::{
    CaseStatus, VerificationFacts, VerificationView, is_business_verified, verification_view,
};
use eno_base::compliance_account_state::VerificationStatus;
use eno_base::ip_key::ipv6_prefix64;
use eno_base::log::log_info;
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_base::signup_prompt::vn_day;
use eno_base::teachers_constants::{
    TEACHER_DM_IP_POOL, TEACHER_LISTING_TYPE, TEACHER_UNANSWERED_MAX, TeacherDmNext, TeacherDmTier,
};
use eno_core::cx::Config;
use eno_db::{Db, DbError, DbErrorKind, DbTime, LockKey, Tx, TxOptions, cuid};
use eno_guard::{ErrorCode, Json, code};
use eno_messages::messages::SendError;
use eno_trust::compliance_recompute_verification::verification_status_for_decision;
use hmac::{Hmac, KeyInit, Mac};
use js_compat::text::{to_lower_case, trim};
use js_compat::value::to_number;
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::dm_lock::teacher_dm_lock;

const DAY_MS: i64 = 86_400_000;
const VIETNAM_MS: i64 = 7 * 3_600_000;
/// The pool's key is of one day, and nobody reads yesterday's.
const POOL_TTL_SEC: i32 = 2 * 86_400;
const OPEN_LIMIT: Duration = Duration::from_secs(15);

/// Why nothing is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DmReason {
    Limit,
    /// The connection's shared pool is empty.
    Pool,
    Phone,
    Revoked,
}

/// A rung of the ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierInfo {
    pub tier: TeacherDmTier,
    pub limit: i64,
    /// What raises the limit.
    pub next: TeacherDmNext,
    pub next_limit: Option<i64>,
    /// Nothing until a phone number is confirmed.
    pub needs_phone: bool,
    /// The connection's pool counts too.
    pub pooled: bool,
}

/// A revoked identity, or a login of an app store's reviewer: nothing, and no way up.
const REVOKED: TierInfo = TierInfo {
    tier: TeacherDmTier::Revoked,
    limit: TeacherDmTier::Revoked.limit(),
    next: TeacherDmNext::None,
    next_limit: None,
    needs_phone: false,
    pooled: false,
};

/// Where an account stands today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub info: TierInfo,
    pub used: i64,
    pub remaining: i64,
    pub reset_at: DbTime,
    /// `None` while something is left.
    pub reason: Option<DmReason>,
    /// The thread there is already with this teacher.
    pub thread_id: Option<String>,
}

impl Standing {
    #[must_use]
    pub fn has_thread(&self) -> bool {
        self.thread_id.is_some()
    }
}

/// A calendar day in Vietnam, from `start` to before `reset_at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayWindow {
    /// `YYYY-MM-DD`
    pub day: String,
    pub start: DbTime,
    pub reset_at: DbTime,
}

#[must_use]
pub fn vn_day_window(now: DbTime) -> DayWindow {
    let start = (now.millis() + VIETNAM_MS).div_euclid(DAY_MS) * DAY_MS - VIETNAM_MS;
    let at = |ms| DbTime::from_millis(ms).unwrap_or(now);
    DayWindow {
        day: vn_day(now.millis()),
        start: at(start),
        reset_at: at(start + DAY_MS),
    }
}

/// The secret under which addresses are hashed. There are so few IPv4 addresses that a plain hash is undone by trying them all.
#[derive(Clone)]
pub struct PoolSecret(Option<Hmac<Sha256>>);

/// It holds a secret, which must not reach a log.
impl fmt::Debug for PoolSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PoolSecret")
    }
}

impl PoolSecret {
    /// `IDENTITY_HASH_PEPPER` or, without it, `SUPABASE_SECRET_KEY`. With neither the hash is a plain one and the pool still works.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let key = config
            .get("IDENTITY_HASH_PEPPER")
            .or_else(|| config.get("SUPABASE_SECRET_KEY"));
        Self(key.and_then(|key| Hmac::new_from_slice(key.as_bytes()).ok()))
    }

    /// The first 32 hex digits.
    fn digest(&self, text: &str) -> String {
        let hex = |bytes: &[u8]| bytes.iter().take(16).map(|b| format!("{b:02x}")).collect();
        match &self.0 {
            Some(key) => {
                let mut mac = key.clone();
                mac.update(text.as_bytes());
                hex(&mac.finalize().into_bytes())
            }
            None => hex(&Sha256::digest(text)),
        }
    }
}

/// `^(?:::ffff:)?(\d{1,3}(?:\.\d{1,3}){3})$`: the IPv4 address, also one in IPv6 dress.
fn ipv4(address: &str) -> Option<&str> {
    let plain = address.strip_prefix("::ffff:").unwrap_or(address);
    let number = |part: &str| {
        (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    (plain.split('.').count() == 4 && plain.split('.').all(number)).then_some(plain)
}

/// The `kv_store` key of a connection's pool. An IPv6 subscriber has a whole /64, so that is the connection. ⛔ A visitor
/// without an address has a pool too.
#[must_use]
pub fn pool_key_for(keys: &PoolSecret, ip: Option<&str>, day: &str) -> String {
    let address = to_lower_case(trim(ip.unwrap_or_default()));
    let address = address.strip_prefix('[').unwrap_or(&address);
    let address = address.strip_suffix(']').unwrap_or(address);
    let unit = if address.is_empty() {
        "unknown".to_owned()
    } else if let Some(v4) = ipv4(address) {
        v4.to_owned()
    } else if address.contains(':') {
        ipv6_prefix64(address)
    } else {
        address.to_owned()
    };
    let digest = keys.digest(&format!("teacher-dm-pool:{day}:{unit}"));
    format!("teacher-dm-ip:{day}:{digest}")
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Account {
    account_type: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Shop {
    id: String,
    #[sqlx(flatten)]
    facts: VerificationFacts,
}

/// The account's rung now.
pub async fn teacher_dm_tier(db: &Db, profile: Uuid, now: DbTime) -> Result<TierInfo, DbError> {
    let identity = verification_status_for_decision(db, profile, now).await?;
    tier_with(db, profile, identity, PHONE_OTP_ENABLED).await
}

async fn tier_with(
    db: &Db,
    profile: Uuid,
    identity: VerificationStatus,
    phone_otp: bool,
) -> Result<TierInfo, DbError> {
    if identity == VerificationStatus::Revoked {
        return Ok(REVOKED);
    }
    let account: Option<Account> =
        sqlx::query_as(r#"SELECT "accountType", "email", "phone" FROM "Profile" WHERE "id" = $1"#)
            .bind(profile)
            .fetch_optional(db)
            .await?;
    let (kind, email, phone) =
        account.map_or((None, None, None), |a| (a.account_type, a.email, a.phone));
    // ⛔ An app store's reviewer never reaches a teacher.
    if is_review_seat_email(email.as_deref()) {
        return Ok(REVOKED);
    }
    if identity != VerificationStatus::Verified {
        let needs_phone = phone_otp && phone.is_none_or(|phone| phone.is_empty());
        return Ok(unverified(identity, needs_phone, !phone_otp));
    }
    let next = if kind.as_deref() == Some("business") {
        match business_view(db, profile).await? {
            Some(VerificationView::Verified) => {
                return Ok(TierInfo {
                    tier: TeacherDmTier::Business,
                    limit: TeacherDmTier::Business.limit(),
                    next: TeacherDmNext::Tomorrow,
                    ..REVOKED
                });
            }
            Some(VerificationView::Pending) => TeacherDmNext::BusinessPending,
            Some(VerificationView::Expired) => TeacherDmNext::RenewBusiness,
            _ => TeacherDmNext::VerifyBusiness,
        }
    } else {
        TeacherDmNext::SwitchToBusiness
    };
    Ok(TierInfo {
        tier: TeacherDmTier::Identity,
        limit: TeacherDmTier::Identity.limit(),
        next,
        next_limit: Some(TeacherDmTier::Business.limit()),
        ..REVOKED
    })
}

fn unverified(identity: VerificationStatus, needs_phone: bool, pooled: bool) -> TierInfo {
    let limit = TeacherDmTier::Unverified.limit();
    let next = match identity {
        _ if needs_phone => TeacherDmNext::AddPhone,
        VerificationStatus::Pending => TeacherDmNext::IdentityPending,
        VerificationStatus::Expired => TeacherDmNext::RenewIdentity,
        _ => TeacherDmNext::VerifyIdentity,
    };
    TierInfo {
        tier: TeacherDmTier::Unverified,
        limit: if needs_phone { 0 } else { limit },
        next,
        next_limit: Some(if needs_phone {
            limit
        } else {
            TeacherDmTier::Identity.limit()
        }),
        needs_phone,
        pooled,
    }
}

/// How the badge of the account's shop stands, by our own clock as in TypeScript. `None` without a shop.
async fn business_view(db: &Db, owner: Uuid) -> Result<Option<VerificationView>, DbError> {
    let shop: Option<Shop> = sqlx::query_as(
        r#"SELECT "id", "name", "legalName", "legalAddress", "idNumber", "taxCode", "taxCheckedAt", "taxRegisteredName", "taxActive",
                  "verifiedIdentityHash", "verifiedUntil"
           FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await?;
    let Some(Shop { id, facts }) = shop else {
        return Ok(None);
    };
    if is_business_verified(&facts, DbTime::now()) {
        return Ok(Some(VerificationView::Verified));
    }
    let latest: Option<String> = sqlx::query_scalar(
        r#"SELECT "status" FROM "SellerVerification" WHERE "sellerId" = $1 ORDER BY "version" DESC LIMIT 1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    let latest = latest.as_deref().and_then(CaseStatus::parse);
    Ok(Some(verification_view(&facts, latest, DbTime::now())))
}

/// One teacher is one teacher listing.
async fn threads_opened_since<'e>(
    ex: impl PgExecutor<'e>,
    buyer: Uuid,
    since: DbTime,
) -> Result<i64, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT count(DISTINCT c."listingId") FROM "Conversation" c JOIN "Listing" l ON l."id" = c."listingId"
           WHERE c."buyerProfileId" = $1 AND c."createdAt" >= $2 AND l."listingType" = $3"#,
    )
    .bind(buyer)
    .bind(since)
    .bind(TEACHER_LISTING_TYPE)
    .fetch_one(ex)
    .await?)
}

async fn thread_of<'e>(
    ex: impl PgExecutor<'e>,
    listing: &str,
    buyer: Uuid,
) -> Result<Option<String>, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT "id" FROM "Conversation" WHERE "listingId" = $1 AND "buyerProfileId" = $2"#,
    )
    .bind(listing)
    .bind(buyer)
    .fetch_optional(ex)
    .await?)
}

fn standing(
    info: TierInfo,
    used: i64,
    pool_used: i64,
    reset_at: DbTime,
    thread_id: Option<String>,
) -> Standing {
    let own = (info.limit - used).max(0);
    let remaining = if info.pooled {
        own.min(TEACHER_DM_IP_POOL.saturating_sub(pool_used).max(0))
    } else {
        own
    };
    let reason = if remaining > 0 {
        None
    } else if info.tier == TeacherDmTier::Revoked {
        Some(DmReason::Revoked)
    } else if info.needs_phone {
        Some(DmReason::Phone)
    } else if own == 0 {
        Some(DmReason::Limit)
    } else {
        Some(DmReason::Pool)
    };
    Standing {
        info,
        used,
        remaining,
        reset_at,
        reason,
        thread_id,
    }
}

/// The counter as JavaScript's `Number` reads it; anything without a number is 0.
fn pool_count(value: Option<&Value>) -> i64 {
    let number = value.map_or(0.0, |value| to_number(Some(value)));
    if number.is_finite() {
        #[allow(clippy::cast_possible_truncation)]
        let whole = number as i64;
        whole
    } else {
        0
    }
}

/// The standing of a revoked account, for a route that refuses an app store's reviewer without reading anything.
#[must_use]
pub fn revoked_standing(now: DbTime) -> Standing {
    standing(REVOKED, 0, 0, vn_day_window(now).reset_at, None)
}

/// What the profile page shows and the early check of a route refuses on.
pub async fn teacher_dm_standing(
    db: &Db,
    keys: &PoolSecret,
    profile: Uuid,
    ip: Option<&str>,
    listing: Option<&str>,
    now: DbTime,
) -> Result<Standing, DbError> {
    let tier = teacher_dm_tier(db, profile, now);
    standing_with(db, keys, profile, ip, listing, now, tier).await
}

async fn standing_with(
    db: &Db,
    keys: &PoolSecret,
    profile: Uuid,
    ip: Option<&str>,
    listing: Option<&str>,
    now: DbTime,
    tier: impl Future<Output = Result<TierInfo, DbError>>,
) -> Result<Standing, DbError> {
    let window = vn_day_window(now);
    let (tier, used) = tokio::try_join!(tier, threads_opened_since(db, profile, window.start))?;
    // ⛔ After the count, never beside it: a thread that lands between the two would be counted and not found, and a double tap at the last
    // place would be refused.
    let thread = match listing.filter(|id| !id.is_empty()) {
        Some(listing) => thread_of(db, listing, profile).await?,
        None => None,
    };
    let pool_used = if tier.pooled {
        let key = pool_key_for(keys, ip, &window.day);
        pool_count(db.kv().get::<Value>(&key).await?.as_ref())
    } else {
        0
    };
    Ok(standing(tier, used, pool_used, window.reset_at, thread))
}

/// Who wants to write to which teacher.
#[derive(Clone, Debug)]
pub struct OpenThread {
    pub profile: Uuid,
    pub listing_id: String,
    pub seller_id: String,
    pub seller_profile: Option<Uuid>,
    pub ip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Another request made it first, or it was there.
    Existing(String),
    Created(String),
    /// Nothing was written.
    Refused(Standing),
}

/// Makes the thread, or finds the one that is there. Under the account's lock the day is counted again, so two taps at once cannot pass
/// the limit.
///
/// The rung is read before the transaction, which would otherwise hold one connection and wait for another.
pub async fn open_teacher_thread(
    db: &Db,
    keys: &PoolSecret,
    a: OpenThread,
) -> Result<Opened, DbError> {
    let tier = teacher_dm_tier(db, a.profile, DbTime::now()).await?;
    open_with(db, keys, a, tier, DbTime::now).await
}

async fn open_with(
    db: &Db,
    keys: &PoolSecret,
    a: OpenThread,
    tier: TierInfo,
    clock: impl Fn() -> DbTime + Send + Sync + 'static,
) -> Result<Opened, DbError> {
    let (keys, listing, buyer) = (keys.clone(), a.listing_id.clone(), a.profile);
    let opened = db
        .transaction_with(TxOptions::limit(OPEN_LIMIT), move |tx| {
            Box::pin(async move { open_locked(tx, &keys, &a, tier, &clock).await })
        })
        .await;
    match opened {
        // Somebody made it without this lock: it is the same thread.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            let winner = thread_of(db, &listing, buyer).await?;
            winner.map(Opened::Existing).ok_or(error)
        }
        opened => opened,
    }
}

async fn open_locked(
    tx: &mut Tx<'_>,
    keys: &PoolSecret,
    a: &OpenThread,
    tier: TierInfo,
    clock: &(impl Fn() -> DbTime + Send),
) -> Result<Opened, DbError> {
    teacher_dm_lock(tx, a.profile).await?;
    // Read under the lock: a request that waited past midnight belongs to the new day, like the row it writes.
    let now = clock();
    let window = vn_day_window(now);
    if let Some(id) = thread_of(&mut **tx, &a.listing_id, a.profile).await? {
        return Ok(Opened::Existing(id));
    }
    let used = threads_opened_since(&mut **tx, a.profile, window.start).await?;
    // ⛔ A revocation takes this lock too, so one that came after the rung was read is seen here. Other changes may wait for the next request.
    if tier.tier != TeacherDmTier::Revoked {
        let revoked: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "identity_verifications" WHERE "profileId" = $1 AND "status" = 'revoked')"#,
        )
        .bind(a.profile)
        .fetch_one(&mut **tx)
        .await?;
        if revoked {
            return Ok(Opened::Refused(standing(
                REVOKED,
                used,
                0,
                window.reset_at,
                None,
            )));
        }
    }
    let key = tier
        .pooled
        .then(|| pool_key_for(keys, a.ip.as_deref(), &window.day));
    let mut pool_used = 0;
    if let Some(key) = &key {
        // Other accounts share it. Always after the account's lock.
        tx.lock(&LockKey::text(key)).await?;
        let value: Option<sqlx::types::Json<Value>> = sqlx::query_scalar("SELECT kv_get($1)")
            .bind(key)
            .fetch_one(&mut **tx)
            .await?;
        pool_used = pool_count(value.as_deref());
    }
    let standing = standing(tier, used, pool_used, window.reset_at, None);
    if standing.remaining <= 0 {
        return Ok(Opened::Refused(standing));
    }
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "Conversation" ("id", "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $6)"#,
    )
    .bind(&id)
    .bind(&a.listing_id)
    .bind(a.profile)
    .bind(&a.seller_id)
    .bind(a.seller_profile)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    if let Some(key) = &key {
        sqlx::query("SELECT kv_incrby($1, 1::bigint, $2)")
            .bind(key)
            .bind(POOL_TTL_SEC)
            .execute(&mut **tx)
            .await?;
    }
    Ok(Opened::Created(id))
}

const THREAD_CAP: &str = "teacher_thread_cap";
/// Does not compile without the code in `errors.json`.
const _: ErrorCode = code!("teacher_thread_cap");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefusalBody {
    error: &'static str,
    tier: TeacherDmTier,
    limit: i64,
    used: i64,
    remaining: i64,
    reset_at: DbTime,
    next: TeacherDmNext,
    next_limit: Option<i64>,
    reason: Option<DmReason>,
}

/// A refusal's body: 429 until midnight in Vietnam, 403 for a revoked identity, for which waiting changes nothing.
#[must_use]
pub fn teacher_dm_refusal(s: &Standing, now: DbTime) -> Response {
    let revoked = s.info.tier == TeacherDmTier::Revoked;
    let mut facts = Map::new();
    facts.insert("op".to_owned(), "teachers.dm_quota.refused".into());
    for (name, value) in [
        ("tier", serde_json::to_value(s.info.tier)),
        ("reason", serde_json::to_value(s.reason)),
        ("next", serde_json::to_value(s.info.next)),
    ] {
        facts.insert(name.to_owned(), value.unwrap_or_default());
    }
    log_info("teacher dm refused", facts);
    let body = RefusalBody {
        error: THREAD_CAP,
        tier: s.info.tier,
        limit: s.info.limit,
        used: s.used,
        remaining: 0,
        reset_at: s.reset_at,
        next: s.info.next,
        next_limit: s.info.next_limit,
        reason: s.reason,
    };
    let status = if revoked {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::TOO_MANY_REQUESTS
    };
    let mut answer = (status, Json(body)).into_response();
    let headers = answer.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if !revoked && s.reason != Some(DmReason::Phone) {
        let wait = s.reset_at.millis() - now.millis();
        let seconds = -(-wait).div_euclid(1000);
        headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds.max(1)));
    }
    answer
}

/// What the newest message says about an opener that is about to go into a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenerCheck {
    /// No message yet: this one is the first contact.
    pub empty: bool,
    /// The teacher has written nothing, and the newest message is this very text: a second tap.
    pub repeat: bool,
}

/// `text`: `None` for an offer, which is never a repeat.
pub async fn opener_against(
    db: &Db,
    convo: &str,
    writer: Uuid,
    teacher: Option<Uuid>,
    text: Option<&str>,
) -> Result<OpenerCheck, DbError> {
    let same: Option<bool> = sqlx::query_scalar(
        r#"SELECT coalesce("senderProfileId" = $2 AND "deletedAt" IS NULL AND "body" = $3, false)
           FROM "Message" WHERE "conversationId" = $1 ORDER BY "createdAt" DESC, "id" DESC LIMIT 1"#,
    )
    .bind(convo)
    .bind(writer)
    .bind(text)
    .fetch_optional(db)
    .await?;
    let repeat = match teacher {
        Some(teacher) if same == Some(true) => !has_written(db, convo, teacher).await?,
        _ => same == Some(true),
    };
    Ok(OpenerCheck {
        empty: same.is_none(),
        repeat,
    })
}

async fn has_written(db: &Db, convo: &str, profile: Uuid) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $2)"#,
    )
    .bind(convo)
    .bind(profile)
    .fetch_one(db)
    .await?)
}

/// Whether the teacher has answered, or fewer than [`TEACHER_UNANSWERED_MAX`] messages were sent. One taken back counts too.
pub async fn may_write_to_teacher(
    db: &Db,
    convo: &str,
    buyer: Uuid,
    teacher: Option<Uuid>,
) -> Result<bool, DbError> {
    let Some(teacher) = teacher else {
        return Ok(true);
    };
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $2)
               OR (SELECT count(*) FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $3) < $4"#,
    )
    .bind(convo)
    .bind(teacher)
    .bind(buyer)
    .bind(TEACHER_UNANSWERED_MAX)
    .fetch_one(db)
    .await?)
}

#[derive(Clone)]
pub struct TeacherGuard {
    pub buyer: Uuid,
    pub teacher: Uuid,
    /// The text of an opener, which is not sent twice in a row.
    pub repeat_of: Option<String>,
}

/// The text is a private message.
impl fmt::Debug for TeacherGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeacherGuard").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardRefusal {
    /// The teacher has not answered, and the last allowed message is sent.
    Cap,
    /// The opener is the newest message already. This one goes before `Cap`.
    Repeat,
}

/// The rule of [`may_write_to_teacher`] once more, in the message's own transaction and before its INSERT. The lock makes messages into
/// one thread wait for each other, so each sees the one before.
pub async fn check_teacher_guard(
    tx: &mut Tx<'_>,
    convo: &str,
    g: &TeacherGuard,
) -> Result<Option<GuardRefusal>, DbError> {
    tx.lock(&LockKey::text(format!("teacher-unanswered:{convo}")))
        .await?;
    let (answered, sent, same): (bool, i64, bool) = sqlx::query_as(
        r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $2),
                  (SELECT count(*) FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $3),
                  coalesce((SELECT m."senderProfileId" = $3 AND m."deletedAt" IS NULL AND m."body" = $4 FROM "Message" m
                            WHERE m."conversationId" = $1 ORDER BY m."createdAt" DESC, m."id" DESC LIMIT 1), false)"#,
    )
    .bind(convo)
    .bind(g.teacher)
    .bind(g.buyer)
    .bind(g.repeat_of.as_deref())
    .fetch_one(&mut **tx)
    .await?;
    Ok(if answered {
        None
    } else if same {
        Some(GuardRefusal::Repeat)
    } else {
        (sent >= TEACHER_UNANSWERED_MAX).then_some(GuardRefusal::Cap)
    })
}

/// How a guarded send can fail: the `E` of `insert_message_with`.
#[derive(Debug)]
pub enum GuardedSend {
    /// By the guard. Nothing was written.
    Refused(GuardRefusal),
    Failed(SendError),
}

impl From<SendError> for GuardedSend {
    fn from(error: SendError) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for GuardedSend {
    fn from(error: DbError) -> Self {
        Self::Failed(SendError::Db(error))
    }
}

/// A thread and what holds for a message into it. Without a guard there is no teacher behind the listing, and no rule.
#[derive(Clone, Debug)]
pub struct TeacherThread {
    pub conversation_id: String,
    pub guard: Option<TeacherGuard>,
}

impl TeacherThread {
    /// ⛔ First in the message's transaction; other writes follow it.
    pub async fn hold(&self, tx: &mut Tx<'_>) -> Result<(), GuardedSend> {
        let Some(guard) = &self.guard else {
            return Ok(());
        };
        match check_teacher_guard(tx, &self.conversation_id, guard).await? {
            Some(refusal) => Err(GuardedSend::Refused(refusal)),
            None => Ok(()),
        }
    }
}

/// Sends into a teacher's thread. `send` gets the thread back and calls [`TeacherThread::hold`] in `before` of `insert_message_with`.
/// Only the guard's own refusal is the inner `Err`; every other failure is the send's, also one after the commit.
pub async fn send_to_teacher_guarded<T, F, Sent>(
    thread: TeacherThread,
    send: F,
) -> Result<Result<T, GuardRefusal>, SendError>
where
    F: FnOnce(TeacherThread) -> Sent,
    Sent: Future<Output = Result<T, GuardedSend>>,
{
    match send(thread).await {
        Ok(sent) => Ok(Ok(sent)),
        Err(GuardedSend::Refused(refusal)) => Ok(Err(refusal)),
        Err(GuardedSend::Failed(error)) => Err(error),
    }
}

#[cfg(test)]
#[path = "teachers_2_db.rs"]
pub(crate) mod teachers_2_db;
#[cfg(test)]
#[path = "dm_quota_tests.rs"]
mod tests;
