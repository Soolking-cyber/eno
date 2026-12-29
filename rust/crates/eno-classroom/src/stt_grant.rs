//! `src/lib/classroom/stt-grant.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.
//!
//! The key with which the page streams the learner's speech to Soniox. ⛔ The speech goes there before any turn is sent, so everything a turn
//! asks is asked here too, though in another order: a caller hears `session_over` before `seat_inactive`, and the switch comes last.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::http::StatusCode;
#[cfg(not(test))]
use eno_base::log::log_warn;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, Window, sqlx};
use eno_guard::{ApiError, ErrorCode, code};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::config::classroom_open_for;
use crate::constants::LIMITS;
use crate::notices::{TEACHER_VIEW_NOTICE_VERSION, practice_consent_current};
use crate::session_turn::band_of;
#[cfg(test)]
use crate::session_turn::tests::log_warn;
use crate::soniox::{SonioxConfig, SttSettings, mint_stt_key, soniox_config, stt_settings_for};

/// A session that may still be heard.
#[derive(Clone, Debug)]
pub struct HeardSession {
    pub ends_at: DbTime,
    pub plan_snapshot: Value,
}

/// The answer the page reads, in this order.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SttGrant {
    pub api_key: String,
    pub url: &'static str,
    pub model: String,
    pub settings: SttSettings,
    pub language_hints: [&'static str; 2],
}

/// Its secret must not reach a log.
impl std::fmt::Debug for SttGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SttGrant").finish_non_exhaustive()
    }
}

/// In an hour. Each opens a socket that we pay for; a reload or a phone's network needs another one, a script must not get dozens. A key that
/// could not be made counts too.
pub const STT_KEYS_PER_SESSION: i32 = 12;

const fn conflict(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::CONFLICT)
}

const fn no_ears() -> ApiError {
    let code = code!("speech_unavailable");
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE)
}

/// A key for one socket of a live session. Run it inside `run_to_end`: it is counted before it is made.
///
/// # Errors
/// The refusal the page reads.
pub async fn stt_grant(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<SttGrant, ApiError> {
    let ears = soniox_config(&app.config);
    grant(app, ears, session_id, account_id, now).await
}

pub(crate) async fn grant(
    app: &Cx,
    ears: Option<SonioxConfig>,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<SttGrant, ApiError> {
    let cfg = ears.ok_or(no_ears())?;
    let session = stt_allowed(app, session_id, account_id, now).await?;
    let hour = Window::hours(1);
    let count = app.db.rate_limit_strict(
        "classroom-stt-session",
        session_id,
        STT_KEYS_PER_SESSION,
        hour,
    );
    if !count.await.success {
        // Not 503: on that one the page would ask again.
        let code = code!("stt_keys_spent");
        return Err(ApiError::new(code, StatusCode::TOO_MANY_REQUESTS));
    }
    // A minute to open the socket; what it hears ends with the session's grace.
    let left = (session.ends_at.millis() - now.millis()) as f64 / 1000.0;
    let longest = left + LIMITS.deadline_grace_seconds as f64;
    let api_key = mint_stt_key(app, &cfg, 60.0, longest)
        .await
        .map_err(|error| {
            let status = Map::from_iter([("status".to_owned(), json!(error.status))]);
            let message =
                "[classroom] soniox key failed — nothing can hear the learner until it is back";
            log_warn(message, status);
            no_ears()
        })?;
    Ok(SttGrant {
        api_key,
        url: cfg.ws,
        model: cfg.model,
        settings: stt_settings_for(band_of(&session.plan_snapshot)),
        // The learner may ask for help in Vietnamese. English first: it is what is practised.
        language_hints: ["en", "vi"],
    })
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    status: String,
    ends_at: DbTime,
    tester_id: Option<Uuid>,
    learner_id: Option<String>,
    plan_snapshot: Value,
    /// None: a teacher tries a tutor.
    owner_id: Option<Uuid>,
    withdrawn_at: Option<DbTime>,
    practice_consent_version: Option<String>,
    teacher_view_consent_version: Option<String>,
    seat_status: Option<String>,
    seat_learner_id: Option<String>,
    teacher_account_id: Uuid,
}

impl Row {
    fn refusal(&self, account_id: Uuid, now: DbTime) -> Option<ApiError> {
        if self.tester_id != Some(account_id) && self.owner_id != Some(account_id) {
            return Some(unknown());
        }
        let grace = LIMITS.deadline_grace_seconds * 1000;
        if self.status != "live" || now.millis() > self.ends_at.millis() + grace {
            return Some(conflict(code!("session_over")));
        }
        if let Some(seat) = &self.seat_status
            && (seat != "active"
                || self.seat_learner_id != self.learner_id
                || self.withdrawn_at.is_some())
        {
            return Some(conflict(code!("seat_inactive")));
        }
        let agreed = practice_consent_current(self.practice_consent_version.as_deref())
            && self.teacher_view_consent_version.as_deref() == Some(TEACHER_VIEW_NOTICE_VERSION);
        // Its owner is never empty: without one there is no learner.
        let asks_again = self.owner_id.is_some() && !agreed;
        asks_again.then_some(conflict(code!("consent_required")))
    }
}

const fn unknown() -> ApiError {
    ApiError::new(code!("session_not_found"), StatusCode::NOT_FOUND)
}

/// May this session still be heard live? The page asks every minute while its socket is open, and closes it on a refusal: a withdrawal, a
/// removed seat, the switch turned off.
///
/// # Errors
/// The refusal the page reads.
pub async fn stt_allowed(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<HeardSession, ApiError> {
    let fault = |error: DbError| ApiError::from(Error::from(error));
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT s.status, s."endsAt", s."testerId", s."learnerId", s."planSnapshot",
                  l."ownerId", l."withdrawnAt", l."practiceConsentVersion", l."teacherViewConsentVersion",
                  e.status AS "seatStatus", e."learnerId" AS "seatLearnerId", t."profileId" AS "teacherAccountId"
           FROM "ClassroomSession" s
           JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
           JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
           LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
           LEFT JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId"
           WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(&app.db)
    .await
    .map_err(|error| fault(error.into()))?;
    let row = row.ok_or(unknown())?;
    if let Some(refusal) = row.refusal(account_id, now) {
        return Err(refusal);
    }
    let (open, _) = classroom_open_for(app, row.teacher_account_id, true)
        .await
        .map_err(fault)?;
    if !open {
        let code = code!("classroom_closed");
        return Err(ApiError::new(code, StatusCode::FORBIDDEN));
    }
    Ok(HeardSession {
        ends_at: row.ends_at,
        plan_snapshot: row.plan_snapshot,
    })
}
