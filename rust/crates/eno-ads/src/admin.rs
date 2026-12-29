//! `src/lib/ads/admin.ts`; unit `area:admin-ads#1`, note `area-admin-ads-1.md`.
//!
//! eno takes an ad down for good. In one transaction the creative is `removed`, its runs end, and the audit row says so; then this process
//! forgets the ads it served, and our copy of the picture is deleted.
//!
//! ⛔ No money goes back by itself. What each run did not use is answered to the admin and stands in the audit row, for a refund by hand.
//! `settled: false` is a payment not confirmed yet: should it come, the run never starts and all of it is the refund.
//!
//! What the two routes under `/api/admin/ads/` share stands here as well ([`admins_only`]).
//!
//! Where it differs from TypeScript: the refunds are in the order of their ids, and an amount that is no plain number is always an error (`BigInt`
//! also reads "" and `0x10`).
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    extract::Request,
    response::{IntoResponse, Response},
};
#[cfg(not(test))]
use eno_base::log::log_error;
use eno_base::{compliance_legal_basis::LegalBasisKey, log::ErrorInfo};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{DbError, DbTime, Tx, sqlx};
use eno_guard::{ApiError, ClientIp};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    bank_periods::{BANK_AWAITING, BANK_CANCELLED},
    book::{AdError, AdTarget, ad_lock_key},
    creative_review::remove_ad_image,
    currency::{AdCurrency, ad_currency},
    stats::{BadAmount, spend_atomic},
    x402_config::usdc_text,
};

// The tests look at the lines.
#[cfg(test)]
use tests::stand_in::log_error;

const ACTIVE: &str = "active";

/// A run that is reported when its creative goes.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    /// In the run's own currency: see [`crate::currency`].
    pub amount: String,
    pub asset: String,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankAction {
    Paid,
    Cancel,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveAnswer {
    pub ok: bool,
    pub already_removed: bool,
    pub refunds: Vec<RemovedAd>,
}

/// What one run was paid and did not use: in whole đồng, or USDC as text.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RemovedAd {
    Vnd {
        #[serde(rename = "adId")]
        ad_id: String,
        paid_vnd: i64,
        unused_vnd: i64,
        settled: bool,
    },
    Usdc {
        #[serde(rename = "adId")]
        ad_id: String,
        paid_usdc: String,
        unused_usdc: String,
        settled: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Removed {
    pub already_removed: bool,
    pub refunds: Vec<RemovedAd>,
}

/// `None`: no such creative. `admin` is the address of who decided. `now` is the time of the click, older than the wait for the lock.
/// `cleared`: the ads that the server remembers are out of date (`invalidateAdServeCache`). It goes on when its caller leaves.
///
/// # Errors
/// Those of the database, and an amount that is no number. Nothing is changed then.
pub async fn remove_ad_creative(
    cx: &Cx,
    creative_id: &str,
    admin: &str,
    reason: &str,
    now: DbTime,
    cleared: impl FnOnce() + Send + 'static,
) -> Result<Option<Removed>, AdError> {
    let (cx, db) = (cx.clone(), cx.db.clone());
    let (id, admin, reason) = (creative_id.to_owned(), admin.to_owned(), reason.to_owned());
    db.run_to_end(async move {
        let done = cx.db.transaction(move |tx| {
            Box::pin(async move { take_down(tx, &id, &admin, &reason, now).await })
        });
        let Some((removed, picture)) = done.await? else {
            return Ok(None);
        };
        // ⛔ Not before the commit: another request would read the old ads again.
        cleared();
        if !picture.is_empty() {
            remove_ad_image(&cx, &picture).await;
        }
        Ok(Some(removed))
    })
    .await
}

/// The rows. Also gives the address of the picture that is left to delete, or "".
async fn take_down(
    tx: &mut Tx<'_>,
    id: &str,
    admin: &str,
    reason: &str,
    now: DbTime,
) -> Result<Option<(Removed, String)>, AdError> {
    // ⛔ The lock that activation takes: a payment that settles at this moment starts its ad before this, and it ends below, or after it, and
    // finds the creative removed.
    tx.lock(&ad_lock_key(&AdTarget::Creative(id.to_owned())))
        .await?;
    let found: Option<(String, String)> =
        sqlx::query_as(r#"SELECT "sellerId", "imageUrl" FROM "AdCreative" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    let Some((seller_id, picture)) = found else {
        return Ok(None);
    };
    // ⛔ This write first: of two admins at once only one changes the row, so there are never two audit rows or the same refund twice.
    let won = sqlx::query(
        r#"UPDATE "AdCreative" SET status = 'removed', "removedAt" = $2, "removedReason" = $3, "imageUrl" = '', "updatedAt" = $4
           WHERE id = $1 AND status <> 'removed'"#,
    )
    .bind(id)
    .bind(now)
    .bind(reason)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    if won.rows_affected() == 0 {
        let removed = Removed {
            already_removed: true,
            refunds: Vec::new(),
        };
        return Ok(Some((removed, String::new())));
    }
    // Read before the runs are cut, which then look used up.
    let runs: Vec<Run> = sqlx::query_as(
        r#"SELECT id, amount, asset, "startsAt", "endsAt", status FROM "ListingAd"
           WHERE "creativeId" = $1 AND ((status = 'active' AND "endsAt" > $2) OR status IN ('pending', 'unknown', 'review')) ORDER BY id"#,
    )
    .bind(id)
    .bind(now)
    .fetch_all(&mut **tx)
    .await?;
    let refunds = runs.iter().map(|run| refund_of(run, now.millis()));
    let refunds: Vec<RemovedAd> = refunds
        .collect::<Result<_, _>>()
        .map_err(|error| AdError::Other(error.to_string()))?;
    // An order that awaits its transfer can never run now: its code stops asking for money.
    sqlx::query(
        r#"UPDATE "ListingAd" SET status = $3, "failReason" = 'creative_removed', "updatedAt" = $4 WHERE "creativeId" = $1 AND status = $2"#,
    )
    .bind(id)
    .bind(BANK_AWAITING)
    .bind(BANK_CANCELLED)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    // A run under way ends now; one that waits behind it ends at its own start, and TypeScript leaves the `updatedAt` of that one alone.
    sqlx::query(
        r#"UPDATE "ListingAd" SET "endsAt" = $2, "updatedAt" = $3
           WHERE "creativeId" = $1 AND status = 'active' AND "startsAt" <= $2 AND "endsAt" > $2"#,
    )
    .bind(id)
    .bind(now)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    // updatedAt: as TypeScript, whose raw statement leaves it alone.
    sqlx::query(
        r#"UPDATE "ListingAd" SET "endsAt" = "startsAt" WHERE "creativeId" = $1 AND status = 'active' AND "startsAt" > $2"#,
    )
    .bind(id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let detail = json!({ "creativeId": id, "reason": reason, "refunds": refunds });
    let row = AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(admin),
        actor_ip: None,
        action: "ad.creative.removed",
        subject_type: SubjectType::Seller,
        subject_id: &seller_id,
        detail: &detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    };
    append_audit(tx, row).await?;
    let removed = Removed {
        already_removed: false,
        refunds,
    };
    Ok(Some((removed, picture)))
}

/// The unused part is rounded up, because [`spend_atomic`] rounds down.
///
/// # Errors
/// When the amount is no whole number. ⛔ Never read as 0.
pub fn refund_of(run: &Run, now_ms: i64) -> Result<RemovedAd, BadAmount> {
    let settled = run.status == ACTIVE;
    let paid: i128 = run.amount.parse().map_err(|_| BadAmount)?;
    let spent = if settled {
        spend_atomic(&run.amount, &run.status, run.starts_at, run.ends_at, now_ms)?
    } else {
        0
    };
    let unused = paid - spent;
    let ad_id = run.id.clone();
    Ok(match ad_currency(&run.asset) {
        AdCurrency::Vnd => RemovedAd::Vnd {
            ad_id,
            paid_vnd: paid.try_into().map_err(|_| BadAmount)?,
            unused_vnd: unused.try_into().map_err(|_| BadAmount)?,
            settled,
        },
        AdCurrency::Usdc => RemovedAd::Usdc {
            ad_id,
            paid_usdc: usdc_text(&run.amount).map_err(|_| BadAmount)?,
            unused_usdc: usdc_text(&unused.to_string()).map_err(|_| BadAmount)?,
            settled,
        },
    })
}

/// One of each route: the sign-in's client is made at the first request.
pub(crate) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// `route({ auth: 'admin' })`: admins by their cookies only, and the check comes before anything reads the body. `work` gets the admin's
/// address and goes on when the admin leaves: money is settled there.
pub(crate) async fn admins_only<F>(
    cx: Cx,
    auth: &Auth,
    path: &'static str,
    request: Request,
    work: impl FnOnce(Cx, String, Request) -> F,
) -> Response
where
    F: Future<Output = Result<Response, ApiError>> + Send + 'static,
{
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(path, &"no sign-in with these settings").into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => {
            let work = work(cx.clone(), admin, request);
            let done = cx
                .db
                .run_to_end(async move { Ok::<_, DbError>(work.await) });
            let done = done.await.unwrap_or_else(|e| Err(unhandled(path, &e)));
            done.into_response()
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// What `route()` does with an error nobody caught.
pub(crate) fn unhandled(path: &str, error: &dyn Display) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [
        ("op", "route.unhandled"),
        ("path", path),
        ("method", "POST"),
    ];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
