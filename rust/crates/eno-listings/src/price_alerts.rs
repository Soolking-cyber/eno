//! `src/lib/price-alerts.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! The switch "tell me when a saved listing gets cheaper". The newest line of an account in the audit chain is both the state and the proof
//! of consent: when it was given, and under which words.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_db::Db;
use eno_db::DbError;
use eno_db::TxOptions;
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use serde_json::{Value, json};
use sqlx::PgExecutor;

use crate::price_drop::PRICE_ALERT_NOTICE_VERSION;

pub const PRICE_ALERTS_ON: &str = "saved.price_alerts.on";
pub const PRICE_ALERTS_OFF: &str = "saved.price_alerts.off";

#[derive(Debug)]
pub enum PriceAlertError {
    /// The words beside the switch are not those the visitor saw. Nothing was written.
    NoticeChanged,
    Db(DbError),
}

impl From<DbError> for PriceAlertError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

#[derive(sqlx::FromRow)]
struct Switch {
    action: String,
    detail: Value,
}

impl Switch {
    /// By id, the order of the chain: the time in the row is the clock of an app.
    async fn latest(db: impl PgExecutor<'_>, profile: &str) -> Result<Option<Self>, DbError> {
        Ok(sqlx::query_as(
            r#"SELECT action, detail FROM compliance_audit
               WHERE "subjectType" = 'profile' AND "subjectId" = $1 AND action IN ($2, $3) ORDER BY id DESC LIMIT 1"#,
        )
        .bind(profile)
        .bind(PRICE_ALERTS_ON)
        .bind(PRICE_ALERTS_OFF)
        .fetch_optional(db)
        .await?)
    }

    /// An ON under older words counts for nothing, but an OFF still takes it back.
    fn is_on(&self) -> bool {
        let notice = self.detail.get("notice").and_then(Value::as_str);
        self.action == PRICE_ALERTS_ON && notice == Some(PRICE_ALERT_NOTICE_VERSION)
    }
}

/// # Errors
/// Those of the database.
pub async fn read_price_alerts(db: &Db, profile: &str) -> Result<bool, DbError> {
    let last = Switch::latest(db, profile).await?;
    Ok(last.is_some_and(|last| last.is_on()))
}

/// Turns the switch and answers how it stands. `shown`: the version of the words the visitor saw, only asked for an ON.
///
/// ⛔ The account's own lock comes before the read, or an OFF beside an ON gets lost. The lock of the whole chain comes after it, in
/// `append_audit`, and only when there is a line to write.
///
/// # Errors
/// [`PriceAlertError::NoticeChanged`], or those of the database.
pub async fn set_price_alerts(
    db: &Db,
    profile: &str,
    on: bool,
    shown: Option<&str>,
) -> Result<bool, PriceAlertError> {
    if on && shown != Some(PRICE_ALERT_NOTICE_VERSION) {
        return Err(PriceAlertError::NoticeChanged);
    }
    let options = TxOptions {
        wait: Duration::from_secs(5),
        ..TxOptions::limit(Duration::from_secs(10))
    };
    let profile = profile.to_owned();
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            sqlx::query("SELECT set_config('lock_timeout', '3000ms', true)")
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
            sqlx::query(
                "SELECT pg_advisory_xact_lock(hashtext('saved.price_alerts'), hashtext($1))",
            )
            .bind(&profile)
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
            let last = Switch::latest(&mut **tx, &profile).await?;
            let stands = if on {
                last.is_some_and(|last| last.is_on())
            } else {
                last.is_none_or(|last| last.action != PRICE_ALERTS_ON)
            };
            if stands {
                return Ok(on);
            }
            let (action, detail) = if on {
                (
                    PRICE_ALERTS_ON,
                    json!({ "notice": PRICE_ALERT_NOTICE_VERSION }),
                )
            } else {
                (PRICE_ALERTS_OFF, json!({}))
            };
            let row = AuditInput {
                actor_type: ActorType::User,
                actor_id: Some(&profile),
                actor_ip: None,
                action,
                subject_type: SubjectType::Profile,
                subject_id: &profile,
                detail: &detail,
                legal_basis: None,
            };
            append_audit(tx, row).await?;
            Ok(on)
        })
    })
    .await
}

/// Who saved this listing and has the switch on, the newest first. Ask when the message goes out: an OFF counts at once.
///
/// # Errors
/// Those of the database.
pub async fn price_alert_savers(db: &Db, listing: &str, take: i64) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT s."profileId"::text FROM "SavedListing" s
           JOIN LATERAL (SELECT a.action, a.detail FROM compliance_audit a
             WHERE a."subjectType" = 'profile' AND a."subjectId" = s."profileId"::text AND a.action IN ($2, $3)
             ORDER BY a.id DESC LIMIT 1) c ON TRUE
           WHERE s."listingId" = $1 AND c.action = $2 AND c.detail->>'notice' = $4
           ORDER BY s."createdAt" DESC, s."profileId" LIMIT $5"#,
    )
    .bind(listing)
    .bind(PRICE_ALERTS_ON)
    .bind(PRICE_ALERTS_OFF)
    .bind(PRICE_ALERT_NOTICE_VERSION)
    .bind(take)
    .fetch_all(db)
    .await?)
}

#[cfg(test)]
#[path = "price_alerts_tests.rs"]
mod tests;
