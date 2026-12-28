//! `src/lib/tiktok-consent-record.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! Did the visitor agree to a card that named TikTok? The audit log says so, not the cookie alone.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::{HeaderMap, header};
use eno_base::{
    consent_value::{CONSENT_COPY_VERSION, CONSENT_V2_KEY, cookie_from_header, parse_consent_v2},
    log::{ErrorInfo, log_error},
};
use eno_db::{Db, DbError, DbTime};
use serde_json::{Map, Value};
use tokio::time::timeout;

use crate::tiktok_consent::{ConsentRecordRow, records_name_tiktok};

pub const RECORD_WAIT: Duration = Duration::from_millis(800);
/// With more rows than this the one that switched advertising on may be missing: no.
pub const RECORD_ROWS_MAX: usize = 100;

/// Asks nothing without a consent cookie. A log that takes too long is a no, and says so in the log.
///
/// # Errors
/// The database's. The caller reports nothing to TikTok then.
pub async fn consent_record_names_tiktok(db: &Db, h: &HeaderMap) -> Result<bool, DbError> {
    // Bytes above 0x7F are Latin-1 letters and several cookie headers are one list, as in `server_consent_at`.
    let cookies: Vec<String> = h
        .get_all(header::COOKIE)
        .iter()
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    let cookie = cookie_from_header(Some(&cookies.join("; ")), CONSENT_V2_KEY);
    let Some(stored) = parse_consent_v2(cookie.as_deref()) else {
        return Ok(false);
    };
    let Ok(rows) = timeout(RECORD_WAIT, newest_records(db, &stored.cid)).await else {
        let wait = RECORD_WAIT.as_millis();
        let error = ErrorInfo {
            name: Some("Error".to_owned()),
            message: format!("consent record lookup exceeded {wait} ms"),
            stack: None,
        };
        let op = Value::from("tiktok.consentRecord.timeout");
        log_error(error, Map::from_iter([("op".to_owned(), op)]));
        return Ok(false);
    };
    let mut rows = rows?;
    if rows.len() > RECORD_ROWS_MAX {
        return Ok(false);
    }
    rows.reverse();
    Ok(records_name_tiktok(&rows, stored.ts, CONSENT_COPY_VERSION))
}

async fn newest_records(db: &Db, cid: &str) -> Result<Vec<ConsentRecordRow>, DbError> {
    // As text, so that a detail nobody can read is a no and not a failed question: a number too large for a double, which JavaScript takes.
    let rows: Vec<(String, DbTime)> = sqlx::query_as(
        r#"SELECT detail::text, "occurredAt" FROM compliance_audit
            WHERE "subjectType" = 'consent' AND "subjectId" = $1 AND action = 'consent.recorded'
            ORDER BY "occurredAt" DESC, id DESC LIMIT $2"#,
    )
    .bind(cid)
    .bind(i64::try_from(RECORD_ROWS_MAX + 1).unwrap_or(i64::MAX))
    .fetch_all(db)
    .await?;
    let row = |(detail, at): (String, DbTime)| ConsentRecordRow {
        detail: js_compat::json::parse(&detail).unwrap_or_default(),
        recorded_at_s: Some(at.millis().div_euclid(1000)),
    };
    Ok(rows.into_iter().map(row).collect())
}

#[cfg(test)]
#[path = "tiktok_consent_record_tests.rs"]
mod tests;
