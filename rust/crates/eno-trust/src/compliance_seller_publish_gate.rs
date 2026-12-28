//! `src/lib/compliance/seller-publish-gate.ts` and `seller-publish-decision.ts`; unit `shared:lib/compliance#2`, note
//! `shared-lib_compliance-2.md`.
//!
//! May the person behind this shop publish right now? Asked by everything that puts a listing in front of buyers. While the switch is off
//! the answer is yes, without a question to the database.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::compliance_account_state::identity_gate_enforced;
use eno_base::publish_guard::{PublishBlockCode, PublishBlocked};
use eno_core::accesstrade_removal::ACCESSTRADE_SOURCED_SELLERS;
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, PgExecutor, Postgres, QueryBuilder};
use eno_db::{DbError, DbTime};
use eno_rules::identity::{self, Poster, Refusal};
use uuid::Uuid;

use crate::compliance_identity_holds::{refresh_public_surfaces, release_identity_holds};
use crate::compliance_publish_block_response::IdentityCode;
use crate::compliance_recompute_verification::verification_status_for_decision;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Refused(IdentityCode),
}

/// Its name in the TypeScript.
pub type SellerPublishDecision = Decision;

impl From<identity::Decision> for Decision {
    fn from(decision: identity::Decision) -> Self {
        match decision {
            identity::Decision::Allowed => Self::Allowed,
            identity::Decision::Refused(refusal) => Self::Refused(match refusal {
                Refusal::SignInRequired => IdentityCode::SignInRequired,
                Refusal::Unverified => IdentityCode::Unverified,
                Refusal::Pending => IdentityCode::Pending,
                Refusal::Expired => IdentityCode::Expired,
                Refusal::Suspended => IdentityCode::Suspended,
            }),
        }
    }
}

/// What can be said without the owner's status. `guest_create`: somebody signed out is posting; a shop without an owner that is no guest's is
/// one of our own imports. None: read the status and ask [`decide_owned`].
#[must_use]
pub fn decide_before_status(
    enforced: bool,
    owner: Option<&str>,
    guest_create: bool,
) -> Option<Decision> {
    let poster = match owner {
        Some(owner) if !owner.is_empty() => Poster::Owner,
        _ if guest_create => Poster::Guest,
        _ => Poster::Platform,
    };
    identity::before_status(enforced, poster).map(Decision::from)
}

#[must_use]
pub fn decide_owned(status: &str, created_ms: Option<i64>, now_ms: i64) -> Decision {
    identity::owned(status, created_ms, now_ms).into()
}

/// Without the time an older account still has.
#[must_use]
pub fn decision_for_status(status: &str) -> Decision {
    decide_owned(status, None, 0)
}

fn enforced(ctx: &Cx) -> bool {
    identity_gate_enforced(ctx.config.get("IDENTITY_GATE_ENFORCED"))
}

/// `now`: the moment the caller judges by; none is this one.
pub async fn seller_publish_decision(
    ctx: &Cx,
    owner: Option<Uuid>,
    guest_create: bool,
    now: Option<DbTime>,
) -> Result<Decision, DbError> {
    let now = now.unwrap_or_else(DbTime::now);
    let Some(owner) = owner.filter(|_| enforced(ctx)) else {
        let early = decide_before_status(enforced(ctx), None, guest_create);
        return Ok(early.unwrap_or(Decision::Refused(IdentityCode::Unverified)));
    };
    let created: Option<DbTime> =
        sqlx::query_scalar(r#"SELECT "createdAt" FROM "Profile" WHERE id = $1"#)
            .bind(owner)
            .fetch_optional(&ctx.db)
            .await?;
    let status = verification_status_for_decision(&ctx.db, owner, now).await?;
    Ok(decide_owned(
        status.as_str(),
        created.map(DbTime::millis),
        now.millis(),
    ))
}

#[derive(Debug)]
pub enum PublishError {
    /// For the seller to read.
    Blocked(PublishBlocked),
    Db(DbError),
}

impl From<DbError> for PublishError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

pub async fn assert_seller_may_publish(
    ctx: &Cx,
    owner: Option<Uuid>,
    guest_create: bool,
    now: Option<DbTime>,
) -> Result<(), PublishError> {
    match seller_publish_decision(ctx, owner, guest_create, now).await? {
        Decision::Allowed => Ok(()),
        Decision::Refused(code) => Err(PublishError::Blocked(PublishBlocked {
            code: PublishBlockCode::of_identity(code),
            detail: None,
        })),
    }
}

/// The listings with their owners, in the order of the listings' ids; `held`: only those that wait for an identity.
async fn owners_of(ctx: &Cx, ids: &[String], held: bool) -> Result<Vec<(String, Uuid)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT l.id, s."ownerId" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
            WHERE l.id = ANY($1) AND s."ownerId" IS NOT NULL AND (NOT $2 OR l."identityHold") ORDER BY l.id"#,
    )
    .bind(ids)
    .bind(held)
    .fetch_all(&ctx.db)
    .await?)
}

fn distinct(rows: &[(String, Uuid)]) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    let owners = rows.iter().map(|(_, owner)| *owner);
    owners.filter(|owner| seen.insert(*owner)).collect()
}

/// The listings whose owner may publish and those whose owner may not, each in the caller's order. An id nobody has counts as allowed.
pub async fn partition_by_identity_gate(
    ctx: &Cx,
    ids: &[String],
    now: DbTime,
) -> Result<(Vec<String>, Vec<String>), DbError> {
    if !enforced(ctx) || ids.is_empty() {
        return Ok((ids.to_vec(), Vec::new()));
    }
    let rows = owners_of(ctx, ids, false).await?;
    let mut refused = HashSet::new();
    for owner in distinct(&rows) {
        if seller_publish_decision(ctx, Some(owner), false, Some(now)).await? != Decision::Allowed {
            refused.insert(owner);
        }
    }
    let held: HashSet<&str> = rows
        .iter()
        .filter(|(_, owner)| refused.contains(owner))
        .map(|(id, _)| id.as_str())
        .collect();
    Ok(ids
        .iter()
        .cloned()
        .partition(|id| !held.contains(id.as_str())))
}

/// After listings were held back: an owner who was verified in between has them released at once. Answers how many no longer wait; a failure
/// is written down and counts as none, the next recompute releases them.
pub async fn settle_holds(ctx: &Cx, ids: &[String], at: Option<DbTime>) -> usize {
    if ids.is_empty() || !enforced(ctx) {
        return 0;
    }
    match settle(ctx, ids, at.unwrap_or_else(DbTime::now)).await {
        Ok(0) => 0,
        Ok(released) => {
            tracing::warn!(
                released,
                "[identity-gate] hold raced a verification — released on re-check"
            );
            released
        }
        Err(error) => {
            tracing::error!(op = "identityGate.settleHolds", %error, "identity gate");
            0
        }
    }
}

async fn settle(ctx: &Cx, ids: &[String], now: DbTime) -> Result<usize, Error> {
    let rows = owners_of(ctx, ids, true).await?;
    let mut freed: Vec<&str> = Vec::new();
    for owner in distinct(&rows) {
        if seller_publish_decision(ctx, Some(owner), false, Some(now)).await? != Decision::Allowed {
            continue;
        }
        release_identity_holds(ctx, owner).await?;
        freed.extend(rows.iter().filter(|r| r.1 == owner).map(|r| r.0.as_str()));
    }
    if freed.is_empty() {
        return Ok(0);
    }
    let still: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Listing" WHERE id = ANY($1) AND "identityHold""#,
    )
    .bind(&freed)
    .fetch_one(&ctx.db)
    .await
    .map_err(DbError::from)?;
    Ok(freed
        .len()
        .saturating_sub(usize::try_from(still).unwrap_or(0)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match<'a> {
    Id(&'a str),
    Phone(&'a str),
}

/// What the new owner's account already knows about the shop. None: the column stays as it is.
#[derive(Clone, Default)]
pub struct SellerClaimData {
    pub name: Option<String>,
    pub legal_name: Option<String>,
    pub legal_address: Option<String>,
    pub id_number: Option<String>,
    pub identity_updated_at: Option<DbTime>,
}

/// It names a person: not for a log.
impl std::fmt::Debug for SellerClaimData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SellerClaimData").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Claimed {
    pub claimed: bool,
    /// How many of its listings now wait for the owner's identity.
    pub held: usize,
}

/// One statement, so of two people who claim the same shop one gets it. The shops whose goods we sell for a partner cannot be claimed.
async fn take<'e>(
    db: impl PgExecutor<'e>,
    m: Match<'_>,
    owner: Uuid,
    data: &SellerClaimData,
    at: DbTime,
) -> Result<bool, DbError> {
    let mut write = QueryBuilder::<Postgres>::new(r#"UPDATE "Seller" SET "claimedAt" = "#);
    write.push_bind(at);
    write.push(r#", "ownerId" = "#).push_bind(owner);
    let texts = [
        (r#", name = "#, &data.name),
        (r#", "legalName" = "#, &data.legal_name),
        (r#", "legalAddress" = "#, &data.legal_address),
        (r#", "idNumber" = "#, &data.id_number),
    ];
    for (column, value) in texts {
        if let Some(value) = value {
            write.push(column).push_bind(value.as_str());
        }
    }
    if let Some(at) = data.identity_updated_at {
        write.push(r#", "identityUpdatedAt" = "#).push_bind(at);
    }
    let ours: Vec<&str> = ACCESSTRADE_SOURCED_SELLERS.iter().map(|s| s.0).collect();
    write.push(r#" WHERE "ownerId" IS NULL AND id <> ALL("#);
    write.push_bind(ours);
    match m {
        Match::Id(id) => write.push(") AND id = ").push_bind(id.to_owned()),
        Match::Phone(phone) => write.push(") AND phone = ").push_bind(phone.to_owned()),
    };
    Ok(write.build().execute(db).await?.rows_affected() > 0)
}

/// A guest's shop becomes the account's. If that account may not publish yet, the shop's public listings are held back in the same
/// transaction: a claim must not be a way around the check.
pub async fn claim_guest_storefront(
    ctx: &Cx,
    m: Match<'_>,
    owner: Uuid,
    data: SellerClaimData,
    now: Option<DbTime>,
) -> Result<Claimed, DbError> {
    let at = DbTime::now();
    let code = match seller_publish_decision(ctx, Some(owner), false, now).await? {
        Decision::Allowed => {
            let claimed = take(ctx.db.one_write(), m, owner, &data, at).await?;
            return Ok(Claimed { claimed, held: 0 });
        }
        Decision::Refused(code) => code,
    };
    let (is_id, key) = match m {
        Match::Id(id) => (true, id.to_owned()),
        Match::Phone(phone) => (false, phone.to_owned()),
    };
    let taken: Result<Option<Vec<String>>, DbError> = ctx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                let m = if is_id { Match::Id(&key) } else { Match::Phone(&key) };
                if !take(&mut **tx, m, owner, &data, at).await? {
                    return Ok(None);
                }
                let held = sqlx::query_scalar(
                    r#"UPDATE "Listing" l SET verified = false, "identityHold" = true, "updatedAt" = $2 FROM "Seller" s
                        WHERE s."ownerId" = $1 AND l."sellerId" = s.id AND l.status = 'active' AND l.verified RETURNING l.id"#,
                )
                .bind(owner)
                .bind(DbTime::now())
                .fetch_all(&mut **tx)
                .await?;
                Ok(Some(held))
            })
        })
        .await;
    let ids = match taken? {
        None => return Ok(Claimed::default()),
        Some(ids) => ids,
    };
    if ids.is_empty() {
        return Ok(Claimed {
            claimed: true,
            held: 0,
        });
    }
    refresh_public_surfaces(ctx, ids.clone());
    let held = ids.len().saturating_sub(settle_holds(ctx, &ids, now).await);
    tracing::warn!(%owner, code = code.as_str(), held, "[identity-gate] claim held listings");
    Ok(Claimed {
        claimed: true,
        held,
    })
}

#[cfg(test)]
#[path = "compliance_2_tests.rs"]
mod tests;
