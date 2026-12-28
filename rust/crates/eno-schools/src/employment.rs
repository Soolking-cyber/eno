//! `src/lib/schools/employment.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! Proof of employment behind a review: a LinkedIn profile URL a moderator looks at, kept for good only as an HMAC.
//! Nothing here tells one teacher about another, and LinkedIn is never fetched.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use aws_lc_rs::{hkdf, hmac, rand};
use eno_base::schools_constants::{
    EXPIRED_PROOF_REASON, ORPHAN_REVIEW_DAYS, REVIEWS_NEED_PROOF, VOTE_LOG_KEEP_DAYS,
};
use eno_core::cx::{Config, Cx, Error};
use eno_db::{Db, DbError, DbTime, Tx, TxOptions, sqlx};
use js_compat::{
    text::{is_space, nfc, to_lower_case, trim, utf16_len},
    url::{decode_component, encode_component},
};
use serde::Serialize;
use sqlx::PgExecutor;
use url::Url;
use uuid::Uuid;

const SECRET: &str = "SCHOOL_PROOF_SECRET";
const MISSING: &str = "school-proof: SCHOOL_PROOF_SECRET is not set (32+ characters)";

fn secret(config: &Config) -> Option<&str> {
    config.get(SECRET).filter(|s| utf16_len(s) >= 32)
}

/// Whether proofs can be taken at all.
#[must_use]
pub fn proof_configured(config: &Config) -> bool {
    secret(config).is_some()
}

struct Sha256Key;

impl hkdf::KeyType for Sha256Key {
    fn len(&self) -> usize {
        32
    }
}

/// The hex HMAC of `message` under the key derived from the secret. No fallback key: it fails closed.
fn mac(config: &Config, message: &str) -> Result<String, Error> {
    let missing = || Error::Other(MISSING.to_owned());
    let secret = secret(config).ok_or_else(missing)?;
    let mut key = [0_u8; 32];
    hkdf::Salt::new(hkdf::HKDF_SHA256, b"eno-school-proof-v1")
        .extract(secret.as_bytes())
        .expand(&[b"school-employment"], Sha256Key)
        .and_then(|okm| okm.fill(&mut key))
        .map_err(|_| Error::Other("school-proof: the key could not be derived".to_owned()))?;
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &key), message.as_bytes());
    Ok(tag.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

fn fingerprint(config: &Config) -> Result<String, Error> {
    mac(config, "eno-school-proof-key-check")
}

/// The HMAC of a normalised `LinkedIn` slug: what identifies a profile without storing it in the ledger.
///
/// # Errors
/// The secret is not set.
pub fn proof_hash(config: &Config, kind: &str, value: &str) -> Result<String, Error> {
    mac(config, &format!("{kind}:{value}"))
}

/// Only a match is remembered: a mismatch is asked again, so a fix takes effect without a restart.
static KEY_MATCHED: AtomicBool = AtomicBool::new(false);

/// Drop the memo, for the tests.
pub fn forget_proof_key_check() {
    KEY_MATCHED.store(false, Ordering::Relaxed);
}

async fn recorded_fingerprint(db: &Db) -> Result<Option<String>, DbError> {
    Ok(
        sqlx::query_scalar(r#"select fingerprint from "SchoolProofKeyCheck" where id = 1"#)
            .fetch_optional(db)
            .await?,
    )
}

/// Records this key's fingerprint if none is recorded, and answers the recorded one.
async fn record(db: &Db, fingerprint: &str) -> Result<Option<String>, DbError> {
    if let Some(recorded) = recorded_fingerprint(db).await? {
        return Ok(Some(recorded));
    }
    let insert = sqlx::query(
        r#"insert into "SchoolProofKeyCheck" (id, fingerprint, "createdAt") values (1, $1, $2)"#,
    )
    .bind(fingerprint)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await;
    match insert.map_err(DbError::from) {
        Ok(_) => Ok(Some(fingerprint.to_owned())),
        // Two processes recording at the same moment: the second reads what the first wrote.
        Err(error) if error.sqlstate().as_deref() == Some("23505") => {
            recorded_fingerprint(db).await
        }
        Err(error) => Err(error),
    }
}

/// Every process of the site must hash with one key. The first to use one records its fingerprint; another key
/// refuses to prove anything.
///
/// # Errors
/// The secret is not set, or a query failed.
pub async fn proof_key_matches(cx: &Cx) -> Result<bool, Error> {
    key_matches(&cx.db, &cx.config).await
}

async fn key_matches(db: &Db, config: &Config) -> Result<bool, Error> {
    if KEY_MATCHED.load(Ordering::Relaxed) {
        return Ok(true);
    }
    let ours = fingerprint(config)?;
    let recorded = record(db, &ours).await?;
    if recorded.is_none() {
        return Err(Error::Other(
            "school-proof: the key check row is gone".to_owned(),
        ));
    }
    if recorded.as_deref() == Some(ours.as_str()) {
        KEY_MATCHED.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    tracing::error!(
        "[school-proof] SCHOOL_PROOF_SECRET differs from the key already recorded for this database: proofs are refused until the editions share one key."
    );
    Ok(false)
}

/// Read only, for a GET: false only when a fingerprint made with another key is recorded.
///
/// # Errors
/// A query failed, or a row is recorded and the secret is not set.
pub async fn proof_key_may_match(cx: &Cx) -> Result<bool, Error> {
    key_may_match(&cx.db, &cx.config).await
}

async fn key_may_match(db: &Db, config: &Config) -> Result<bool, Error> {
    if KEY_MATCHED.load(Ordering::Relaxed) {
        return Ok(true);
    }
    match recorded_fingerprint(db).await? {
        None => Ok(true),
        Some(recorded) => Ok(recorded == fingerprint(config)?),
    }
}

/// What claiming a profile answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Claim {
    Ok,
    /// Someone else's, or an erased account's.
    Taken,
    /// A moderator rejected it once, and no new account brings it back.
    Rejected,
}

/// Claim a proved profile for this account, inside the caller's transaction.
///
/// A select and then a plain insert, so that a concurrent loser gets the unique violation and the route answers
/// `review_changed_reload` as it does today.
///
/// # Errors
/// A query failed, the unique violation included.
pub async fn claim_proof_key(
    tx: &mut Tx<'_>,
    hash: &str,
    profile_id: Uuid,
) -> Result<Claim, DbError> {
    let row: Option<(Option<Uuid>, Option<DbTime>)> = sqlx::query_as(
        r#"select "profileId", "rejectedAt" from "SchoolProofKey" where kind = 'linkedin' and hash = $1"#,
    )
    .bind(hash)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((owner, rejected_at)) = row else {
        sqlx::query(
            r#"insert into "SchoolProofKey" (kind, hash, "profileId", at) values ('linkedin', $1, $2, $3)"#,
        )
        .bind(hash)
        .bind(profile_id)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        return Ok(Claim::Ok);
    };
    Ok(if rejected_at.is_some() {
        Claim::Rejected
    } else if owner == Some(profile_id) {
        Claim::Ok
    } else {
        Claim::Taken
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LinkedIn {
    pub slug: String,
    pub url: String,
}

/// `text` begins with `prefix`, ASCII letters in either case.
fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// A profile URL in its canonical form. Only a personal profile (`/in/<slug>`) on a linkedin.com host; the query,
/// the fragment and anything after the slug are dropped.
#[must_use]
pub fn normalise_linked_in(raw: &str) -> Option<LinkedIn> {
    let t = trim(raw);
    let full = if ["http://", "https://"]
        .iter()
        .any(|scheme| starts_with_ignore_case(t, scheme))
    {
        t.to_owned()
    } else {
        format!("https://{t}")
    };
    let url = Url::parse(&full).ok()?;
    let host = url.host_str()?.to_lowercase();
    if !matches!(url.scheme(), "https" | "http")
        || (host != "linkedin.com" && !host.ends_with(".linkedin.com"))
    {
        return None;
    }
    let path = url.path();
    if !starts_with_ignore_case(path, "/in/") {
        return None;
    }
    let part = path.get(4..)?.split('/').next().filter(|p| !p.is_empty())?;
    let slug = to_lower_case(&nfc(&decode_component(part)?));
    if !(3..=100).contains(&utf16_len(&slug))
        || slug.chars().any(|c| is_space(c) || "/?#".contains(c))
    {
        return None;
    }
    // A member-id link names the same person as their public address: accepting both would prove two accounts.
    let member_id = ["acoaa", "acwaa"].iter().any(|head| {
        slug.strip_prefix(head).is_some_and(|rest| {
            rest.len() >= 20
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    });
    if member_id {
        return None;
    }
    let url = format!("https://www.linkedin.com/in/{}/", encode_component(&slug));
    Some(LinkedIn { slug, url })
}

const ALPHABET: &[u8; 31] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// The code a teacher puts on their profile, `xxxx-xxxx`. Opaque on purpose.
///
/// # Errors
/// The system's random generator failed.
pub fn new_challenge() -> Result<String, Error> {
    let mut code = String::with_capacity(9);
    while code.len() < 9 {
        if code.len() == 4 {
            code.push('-');
            continue;
        }
        let mut byte = [0_u8];
        rand::fill(&mut byte)
            .map_err(|_| Error::Other("school-proof: no random bytes".to_owned()))?;
        // 248 = 8 x 31: the bytes above it would make some characters likelier.
        if byte[0] < 248
            && let Some(&c) = ALPHABET.get(usize::from(byte[0] % 31))
        {
            code.push(char::from(c));
        }
    }
    Ok(code)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepCounts {
    pub erased: u64,
    pub expired: u64,
    pub reviews: u64,
    pub vote_events: u64,
}

/// The retention promise, kept by the daily job. Not one transaction. `school_ids` narrows it, for tests only.
///
/// # Errors
/// A query failed, or the list of schools is there and empty (TypeScript refuses it too, before any statement).
pub async fn sweep_proof_retention(
    cx: &Cx,
    now: DbTime,
    school_ids: Option<&[String]>,
) -> Result<SweepCounts, Error> {
    sweep(&cx.db, REVIEWS_NEED_PROOF, now, school_ids).await
}

/// The counts of a sweep now, of which nothing stays. Not while reviews need a proof: those two steps are not in it.
///
/// # Errors
/// A query failed.
pub async fn rehearse_proof_retention(cx: &Cx, now: DbTime) -> Result<SweepCounts, Error> {
    if REVIEWS_NEED_PROOF {
        return Err(Error::Other(
            "school-proof: the reviews are not rehearsed".to_owned(),
        ));
    }
    let limit = TxOptions::limit(Duration::from_secs(60));
    let run = cx.db.rehearse(limit, move |tx| {
        Box::pin(async move {
            Ok(SweepCounts {
                expired: close_late(&mut **tx, now, None).await?,
                erased: erase_links(&mut **tx, now, None).await?,
                reviews: 0,
                vote_events: prune_votes(&mut **tx, now, None).await?,
            })
        })
    });
    run.await
}

fn days_before(now: DbTime, days: i64) -> Result<DbTime, Error> {
    DbTime::from_millis(now.millis() - days * 86_400_000)
        .ok_or_else(|| Error::Other("school-proof: the time is out of range".to_owned()))
}

// Links and votes are behind functions of scripts/rust-login-timers.sql: the service's login reads neither.

async fn close_late(
    e: impl PgExecutor<'_>,
    now: DbTime,
    school_ids: Option<&[String]>,
) -> Result<u64, Error> {
    let closed: i64 = sqlx::query_scalar("SELECT close_late_school_proofs($1, $2, $3)")
        .bind(now)
        .bind(EXPIRED_PROOF_REASON)
        .bind(school_ids)
        .fetch_one(e)
        .await
        .map_err(DbError::from)?;
    Ok(closed.unsigned_abs())
}

async fn erase_links(
    e: impl PgExecutor<'_>,
    now: DbTime,
    school_ids: Option<&[String]>,
) -> Result<u64, Error> {
    let erased: i64 = sqlx::query_scalar("SELECT erase_school_proof_links($1, $2)")
        .bind(now)
        .bind(school_ids)
        .fetch_one(e)
        .await
        .map_err(DbError::from)?;
    Ok(erased.unsigned_abs())
}

/// Only superseded events of the vote log: each account's newest per school stays, unless it is a withdrawal.
async fn prune_votes(
    e: impl PgExecutor<'_>,
    now: DbTime,
    school_ids: Option<&[String]>,
) -> Result<u64, Error> {
    let pruned: i64 = sqlx::query_scalar("SELECT prune_school_votes($1, $2)")
        .bind(days_before(now, VOTE_LOG_KEEP_DAYS)?)
        .bind(school_ids)
        .fetch_one(e)
        .await
        .map_err(DbError::from)?;
    Ok(pruned.unsigned_abs())
}

async fn sweep(
    db: &Db,
    reviews_need_proof: bool,
    now: DbTime,
    school_ids: Option<&[String]>,
) -> Result<SweepCounts, Error> {
    if school_ids.is_some_and(<[String]>::is_empty) {
        return Err(Error::Other("an empty list of schools".to_owned()));
    }
    let expired = close_late(db.one_write(), now, school_ids).await?;
    let erased = erase_links(db.one_write(), now, school_ids).await?;
    // A review its writer can no longer publish is not kept for good. Never one under an open report; the proof
    // rows are locked and one being changed is skipped. Not while reviews need no proof: all of them would go.
    let mut reviews = 0;
    if reviews_need_proof {
        let cutoff = days_before(now, ORPHAN_REVIEW_DAYS)?;
        reviews += sqlx::query(
            r#"with gone as (
 select e."profileId", e."schoolId" from "SchoolEmployment" e
  where e.status in ('rejected', 'withdrawn') and e."decidedAt" < $1
  for update skip locked)
delete from "SchoolReview" r using gone e
 where e."profileId" = r."profileId" and e."schoolId" = r."schoolId"
  and not exists (select 1 from "SchoolReport" rp where rp."reviewId" = r.id and rp.status = 'open')
  and ($2::text[] is null or r."schoolId" = any($2))"#,
        )
        .bind(cutoff)
        .bind(school_ids)
        .execute(db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
        // And one with no proof row at all, measured from its last change.
        reviews += sqlx::query(
            r#"delete from "SchoolReview" r
 where not exists (select 1 from "SchoolEmployment" e where e."profileId" = r."profileId" and e."schoolId" = r."schoolId")
  and r."updatedAt" < $1
  and not exists (select 1 from "SchoolReport" rp where rp."reviewId" = r.id and rp.status = 'open')
  and ($2::text[] is null or r."schoolId" = any($2))"#,
        )
        .bind(cutoff)
        .bind(school_ids)
        .execute(db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
    }
    let vote_events = prune_votes(db.one_write(), now, school_ids).await?;
    Ok(SweepCounts {
        erased,
        expired,
        reviews,
        vote_events,
    })
}

#[cfg(test)]
#[path = "employment_tests.rs"]
pub(crate) mod tests;
