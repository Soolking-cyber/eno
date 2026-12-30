//! `src/lib/handle.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! Public @handles: one namespace for people and storefronts (table `Handle`, the name is the key).

use std::collections::HashSet;

use eno_base::handle_format::{HandleError, random_below, slugify_handle, validate_handle};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::storefront_host::subdomain_key;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbErrorKind;
use eno_db::DbTime;
use eno_db::sqlx::{self, Row};
use js_compat::text::{to_lower_case, trim, utf16_truncate};
use serde_json::{Map, Value};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub enum HandleOwner {
    Profile(Uuid),
    Seller(String),
}

/// `log_error` has no body yet (unit `shared:lib#29`): the tests put their own here.
#[derive(Clone, Copy)]
struct Rules {
    log: fn(ErrorInfo, Map<String, Value>),
}

const REAL: Rules = Rules { log: log_error };

/// The handle that `raw` asks for, if it may be one.
pub fn wanted_handle(raw: &str) -> Result<String, HandleError> {
    let lowered = to_lower_case(trim(raw));
    let h = lowered.strip_prefix('@').unwrap_or(&lowered).to_owned();
    validate_handle(&h)?;
    Ok(h)
}

/// Claims (or changes to) `raw` for one owner and frees the owner's previous name, in one transaction.
/// `Taken` also means that another handle has its subdomain key.
pub async fn claim_handle(db: &Db, owner: &HandleOwner, raw: &str) -> Result<String, HandleError> {
    let h = wanted_handle(raw)?;
    let (owner, name) = (owner.clone(), h.clone());
    let done: Result<(), HandleError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                // One claim at a time, as in `claimHandle`: two spellings of one host are two keys of the table.
                sqlx::query("SELECT pg_advisory_xact_lock(hashtext('handle-claim'))")
                    .execute(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
                let existing = held(&mut **tx, &owner).await?;
                if existing.as_deref() == Some(name.as_str()) {
                    return Ok(());
                }
                if let Some(old) = existing {
                    delete(&mut **tx, &old).await?;
                }
                // After the delete, so renaming your own `sdc_store` to `sdcstore` is not a clash with itself.
                if !keys_taken(&mut **tx, &[subdomain_key(&name)]).await?.is_empty() {
                    return Err(HandleError::Taken);
                }
                let (profile, seller) = match owner {
                    HandleOwner::Profile(id) => (Some(id), None),
                    HandleOwner::Seller(id) => (None, Some(id)),
                };
                sqlx::query(
                    r#"INSERT INTO "Handle" ("handle", "profileId", "sellerId", "createdAt") VALUES ($1, $2, $3, $4)"#,
                )
                .bind(name)
                .bind(profile)
                .bind(seller)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                Ok(())
            })
        })
        .await;
    match done {
        Ok(()) => Ok(h),
        Err(HandleError::Db(e)) if e.kind() == DbErrorKind::UniqueViolation => {
            Err(HandleError::Taken)
        }
        Err(e) => Err(e),
    }
}

/// `(handle, profile_id, seller_id)` of every handle that shares `h`'s subdomain key.
pub async fn subdomain_key_holders(
    db: &Db,
    h: &str,
) -> Result<Vec<(String, Option<String>, Option<String>)>, DbError> {
    let rows = sqlx::query(
        r#"SELECT "handle", "profileId"::text AS "profileId", "sellerId" FROM "Handle" WHERE replace("handle", '_', '') = $1"#,
    )
    .bind(subdomain_key(h))
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get("handle")?,
                r.try_get("profileId")?,
                r.try_get("sellerId")?,
            ))
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(DbError::from)
}

/// Claims a handle for an owner that has none. Never fails; `true` when the owner has one.
pub async fn auto_claim_handle(db: &Db, owner: &HandleOwner, base: Option<&str>) -> bool {
    auto_with(REAL, db, owner, base).await
}

/// One handle per account: it lives on the shop. Never fails.
pub async fn consolidate_seller_handle(
    db: &Db,
    seller_id: &str,
    name: Option<&str>,
    profile: Option<Uuid>,
) {
    consolidate_with(REAL, db, seller_id, name, profile).await;
}

/// Business to individual: frees the shop's handle and restores a personal one. Never fails.
pub async fn revert_to_personal_handle(
    db: &Db,
    profile: Uuid,
    seller_id: Option<&str>,
    display: Option<&str>,
) {
    revert_with(REAL, db, profile, seller_id, display).await;
}

async fn keys_taken<'e, E>(executor: E, keys: &[String]) -> Result<HashSet<String>, DbError>
where
    E: sqlx::PgExecutor<'e>,
{
    if keys.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = sqlx::query(
        r#"SELECT DISTINCT replace("handle", '_', '') AS "key" FROM "Handle" WHERE replace("handle", '_', '') = ANY($1)"#,
    )
    .bind(keys)
    .fetch_all(executor)
    .await?;
    rows.iter()
        .map(|r| r.try_get::<String, _>("key").map_err(DbError::from))
        .collect()
}

/// The first free variant of `base`: base, base1 … base98, then `base_<4 random digits>`.
async fn unique(db: &Db, base: &str) -> Result<String, DbError> {
    let b = slugify_handle(Some(base));
    let stem = utf16_truncate(&b, 28);
    let candidates: Vec<String> = std::iter::once(b.clone())
        .chain((1..=98).map(|i| format!("{stem}{i}")))
        .filter(|c| validate_handle(c).is_ok())
        .collect();
    let mut seen = HashSet::new();
    let keys: Vec<String> = candidates
        .iter()
        .map(|c| subdomain_key(c))
        .filter(|k| seen.insert(k.clone()))
        .collect();
    let taken = keys_taken(db, &keys).await?;
    if let Some(free) = candidates
        .iter()
        .find(|c| !taken.contains(&subdomain_key(c)))
    {
        return Ok(free.clone());
    }
    Ok(format!(
        "{}_{}",
        utf16_truncate(&b, 25),
        1000 + random_below(9000)
    ))
}

/// The owner's own handle. Takes an executor so the transaction and the pool share it.
async fn held<'e, E>(executor: E, owner: &HandleOwner) -> Result<Option<String>, DbError>
where
    E: sqlx::PgExecutor<'e>,
{
    let query = match owner {
        HandleOwner::Profile(id) => {
            sqlx::query_scalar(r#"SELECT "handle" FROM "Handle" WHERE "profileId" = $1"#).bind(*id)
        }
        HandleOwner::Seller(id) => {
            sqlx::query_scalar(r#"SELECT "handle" FROM "Handle" WHERE "sellerId" = $1"#)
                .bind(id.clone())
        }
    };
    Ok(query.fetch_optional(executor).await?)
}

/// Prisma's `delete`: a row that is not there is an error.
async fn delete<'e, E>(executor: E, handle: &str) -> Result<(), DbError>
where
    E: sqlx::PgExecutor<'e>,
{
    let done = sqlx::query(r#"DELETE FROM "Handle" WHERE "handle" = $1"#)
        .bind(handle)
        .execute(executor)
        .await?;
    if done.rows_affected() == 0 {
        return Err(DbError::from(sqlx::Error::RowNotFound));
    }
    Ok(())
}

fn owner_context(owner: &HandleOwner) -> String {
    match owner {
        HandleOwner::Profile(id) => format!("profileId={id}"),
        HandleOwner::Seller(id) => format!("sellerId={id}"),
    }
}

fn swallowed(rules: Rules, op: &str, e: &DbError) {
    let mut ctx = Map::new();
    ctx.insert("op".to_owned(), Value::from(op));
    (rules.log)(
        ErrorInfo {
            name: None,
            message: e.to_string(),
            stack: None,
        },
        ctx,
    );
}

async fn auto_with(rules: Rules, db: &Db, owner: &HandleOwner, base: Option<&str>) -> bool {
    let tried: Result<bool, HandleError> = async {
        if held(db, owner).await?.is_some() {
            return Ok(true);
        }
        let base = base.filter(|b| !b.is_empty()).unwrap_or("user");
        for _ in 0..2 {
            let candidate = unique(db, base).await?;
            match claim_handle(db, owner, &candidate).await {
                Ok(_) => return Ok(true),
                Err(HandleError::Taken) => {} // lost the race: regenerate once
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    }
    .await;
    tried.unwrap_or_else(|e| {
        tracing::error!(owner = %owner_context(owner), error = %e, "[handle] auto-claim failed");
        false
    })
}

async fn consolidate_with(
    rules: Rules,
    db: &Db,
    seller_id: &str,
    name: Option<&str>,
    profile: Option<Uuid>,
) {
    let tried: Result<(), DbError> = async {
        let shop = HandleOwner::Seller(seller_id.to_owned());
        let shop_handle = held(db, &shop).await?;
        let profile_handle = match profile {
            Some(id) => held(db, &HandleOwner::Profile(id)).await?,
            None => None,
        };
        // The shop has its handle: the profile must not hold one too.
        if shop_handle.is_some() {
            release(rules, db, profile_handle, "handle.releaseProfile").await;
            return Ok(());
        }
        // The profile's handle is already the shop name's: move that row.
        let desired = slugify_handle(name);
        if profile_handle.as_deref() == Some(desired.as_str()) {
            let done = sqlx::query(
                r#"UPDATE "Handle" SET "profileId" = NULL, "sellerId" = $1 WHERE "handle" = $2"#,
            )
            .bind(seller_id)
            .bind(&desired)
            .execute(db.one_write())
            .await?;
            if done.rows_affected() == 0 {
                return Err(DbError::from(sqlx::Error::RowNotFound));
            }
            return Ok(());
        }
        // Claim first, then release, so a failure never leaves the account with no handle.
        if auto_with(rules, db, &shop, name).await {
            release(rules, db, profile_handle, "handle.releaseProfile").await;
        }
        Ok(())
    }
    .await;
    if let Err(e) = tried {
        tracing::error!(seller_id, ?profile, error = %e, "[handle] consolidate failed");
    }
}

/// Deletes a handle that may be there; a failure is logged and swallowed.
async fn release(rules: Rules, db: &Db, handle: Option<String>, op: &str) {
    if let Some(handle) = handle
        && let Err(e) = delete(db.one_write(), &handle).await
    {
        swallowed(rules, op, &e);
    }
}

async fn revert_with(
    rules: Rules,
    db: &Db,
    profile: Uuid,
    seller_id: Option<&str>,
    display: Option<&str>,
) {
    let tried: Result<(), DbError> = async {
        if let Some(seller) = seller_id.filter(|s| !s.is_empty()) {
            let shop = held(db, &HandleOwner::Seller(seller.to_owned())).await?;
            release(rules, db, shop, "handle.releaseShop").await;
        }
        let owner = HandleOwner::Profile(profile);
        if held(db, &owner).await?.is_none() {
            auto_with(rules, db, &owner, display).await;
        }
        Ok(())
    }
    .await;
    if let Err(e) = tried {
        tracing::error!(%profile, ?seller_id, error = %e, "[handle] revert-to-personal failed");
    }
}

#[cfg(test)]
#[path = "handle/tests.rs"]
mod tests;
