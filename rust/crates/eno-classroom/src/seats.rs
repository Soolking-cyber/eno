//! `src/lib/classroom/seats.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.
//!
//! A teacher's seats: what may be saved on one, and the roster of all of them. A seat is always looked up through its teacher.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::publish_guard::PublishBlockCode;
use eno_db::{Db, DbError, DbTime};
use eno_teachers::text_screen::teacher_text_refusal;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::backgrounds::Background;
use crate::backgrounds_upload::{ok_room_ids, room_of};
use crate::constants::{LIMITS, Level, SESSION_MINUTES, Strictness};
use crate::invite_code::invite_code_from;
use crate::limits::{AgeBand, Kind, age_band, ict_week_start};
use crate::persona::clean_text;

const SEAT_NAME_MAX: usize = 60;
const FOCUS_NOTE_MAX: usize = 500;
const DAY_MS: i64 = 86_400_000;

/// A seat as it is stored, in any status.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct EnrollmentRow {
    pub id: String,
    pub avatar_id: String,
    pub learner_id: Option<String>,
    pub seat_name: String,
    pub invite_code: Option<String>,
    pub invite_expires_at: Option<DbTime>,
    pub status: String,
    pub level: String,
    pub session_minutes: i32,
    pub sessions_per_week: i32,
    pub strictness: String,
    pub focus_note: String,
    pub focus_items: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatSettings {
    pub seat_name: String,
    pub level: Level,
    pub session_minutes: i32,
    pub sessions_per_week: i32,
    pub strictness: Strictness,
    pub focus_note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SeatRefusal {
    SeatNameRequired,
    BadRequest,
    Publish(PublishBlockCode),
}

/// What may be saved. A key that is there is checked, `null` too; one that is not keeps the `current` value, or gets the usual one.
///
/// # Errors
/// The code the page reads.
pub fn validate_seat_settings(
    raw: &Map<String, Value>,
    current: Option<&SeatSettings>,
) -> Result<SeatSettings, SeatRefusal> {
    let seat_name = match raw.get("seatName") {
        Some(name) => clean_text(name, SEAT_NAME_MAX).replace('\n', " "),
        None => current.map_or_else(String::new, |c| c.seat_name.clone()),
    };
    if seat_name.is_empty() {
        return Err(SeatRefusal::SeatNameRequired);
    }
    let level = match raw.get("level") {
        Some(level) => level.as_str().and_then(Level::of),
        None => Some(current.map_or(Level::A2, |c| c.level)),
    };
    let session_minutes = match raw.get("sessionMinutes") {
        Some(minutes) => one_of(minutes, SESSION_MINUTES),
        None => Some(current.map_or(10, |c| c.session_minutes)),
    };
    let sessions_per_week = match raw.get("sessionsPerWeek") {
        Some(n) => one_of(n, 1..=LIMITS.sessions_per_week_max as i32),
        None => Some(current.map_or(3, |c| c.sessions_per_week)),
    };
    let strictness = match raw.get("strictness") {
        Some(strictness) => strictness.as_str().and_then(Strictness::of),
        None => Some(current.map_or(Strictness::Balanced, |c| c.strictness)),
    };
    let focus_note = match raw.get("focusNote") {
        Some(note) => clean_text(note, FOCUS_NOTE_MAX),
        None => current.map_or_else(String::new, |c| c.focus_note.clone()),
    };
    let (Some(level), Some(session_minutes), Some(sessions_per_week), Some(strictness)) =
        (level, session_minutes, sessions_per_week, strictness)
    else {
        return Err(SeatRefusal::BadRequest);
    };
    for text in [&seat_name, &focus_note] {
        if let Some(code) = teacher_text_refusal("bio", Some(text)) {
            return Err(SeatRefusal::Publish(code));
        }
    }
    Ok(SeatSettings {
        seat_name,
        level,
        session_minutes,
        sessions_per_week,
        strictness,
        focus_note,
    })
}

/// The number, if it is one of these: `10.0` is 10, as in JavaScript.
fn one_of(value: &Value, allowed: impl IntoIterator<Item = i32>) -> Option<i32> {
    let value = value.as_f64()?;
    allowed.into_iter().find(|&n| f64::from(n) == value)
}

#[derive(Clone, Debug)]
pub struct NewInvite {
    pub invite_code: String,
    pub invite_expires_at: DbTime,
}

#[must_use]
pub fn new_invite(now: DbTime) -> NewInvite {
    let expires = now.millis() + LIMITS.invite_days * DAY_MS;
    NewInvite {
        // The system generator fails only before the machine has any entropy, and a code must not be guessable then.
        invite_code: invite_code_from(|bytes| while getrandom::fill(bytes).is_err() {}),
        invite_expires_at: DbTime::from_millis(expires).unwrap_or(now),
    }
}

/// Where a student stands this week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatProgress {
    /// Not joined, or never spoke in a session.
    NotStarted,
    OnTrack,
    /// Fewer sessions than are due by today, Monday being day 1 in Vietnam.
    Behind,
    /// Spoke last `LIMITS.inactive_days` or more ago.
    Inactive,
    Paused,
}

#[must_use]
pub fn progress_of(
    status: &str,
    last_spoke_at: Option<DbTime>,
    sessions_this_week: i64,
    sessions_per_week: i32,
    now: DbTime,
) -> SeatProgress {
    if status == "paused" {
        return SeatProgress::Paused;
    }
    let Some(spoke) = last_spoke_at.filter(|_| status == "active") else {
        return SeatProgress::NotStarted;
    };
    if now.millis() - spoke.millis() >= LIMITS.inactive_days * DAY_MS {
        return SeatProgress::Inactive;
    }
    let days_gone = (now.millis() - ict_week_start(now).millis()) / DAY_MS + 1;
    let due = i64::from(sessions_per_week) * days_gone.min(7) / 7;
    if sessions_this_week < due {
        SeatProgress::Behind
    } else {
        SeatProgress::OnTrack
    }
}

/// A seat on the teacher's roster.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterSeat {
    pub id: String,
    pub status: String,
    pub seat_name: String,
    pub tutor: RosterTutor,
    pub progress: SeatProgress,
    /// Of this week's sessions the learner spoke in.
    pub minutes_this_week: i64,
    pub minutes_target: i64,
    pub settings: SeatSettings,
    pub learner: Option<RosterLearner>,
    pub invite: Option<RosterInvite>,
    /// The start of the newest session, spoken in or not.
    pub last_practice_at: Option<DbTime>,
    pub sessions_this_week: i64,
    pub unseen_reports: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterTutor {
    pub id: String,
    pub name: String,
    pub look: String,
    pub library_avatar_id: Option<String>,
    pub background: Background,
    pub background_thumb_url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterLearner {
    pub display_name: String,
    pub kind: String,
    pub band: AgeBand,
}

/// Only while it can still be used.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterInvite {
    pub code: String,
    pub expires_at: DbTime,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct RosterRow {
    #[sqlx(flatten)]
    seat: EnrollmentRow,
    display_name: Option<String>,
    kind: Option<String>,
    birth_year: Option<i32>,
    tutor_name: String,
    look: String,
    library_avatar_id: Option<String>,
    traits: Value,
    background_id: Option<String>,
    week: i64,
    week_seconds: i64,
    unseen: i64,
    spoke_at: Option<DbTime>,
    started_at: Option<DbTime>,
}

/// The seats of all the teacher's tutors, archived ones too, but for the removed seats; the oldest first.
///
/// # Errors
/// The database did not answer.
pub async fn list_seats(
    db: &Db,
    teacher_profile_id: &str,
    now: DbTime,
) -> Result<Vec<RosterSeat>, DbError> {
    let rows: Vec<RosterRow> = sqlx::query_as(
        r#"SELECT e.id, e."avatarId", e."learnerId", e."seatName", e."inviteCode", e."inviteExpiresAt", e.status, e.level,
                  e."sessionMinutes", e."sessionsPerWeek", e.strictness, e."focusNote", e."focusItems",
                  l."displayName", l.kind, l."birthYear",
                  a.name AS "tutorName", a.look, a."libraryAvatarId", a.traits, a."backgroundId",
                  s.week, s."weekSeconds", s.unseen, s."spokeAt", s."startedAt"
           FROM "ClassroomEnrollment" e
           JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
           LEFT JOIN "ClassroomLearner" l ON l.id = e."learnerId"
           CROSS JOIN LATERAL (
             SELECT count(*) FILTER (WHERE s."turnCount" > 0 AND s."startedAt" >= $2) AS week,
                    coalesce(sum(s."usedSeconds") FILTER (WHERE s."turnCount" > 0 AND s."startedAt" >= $2), 0) AS "weekSeconds",
                    count(*) FILTER (WHERE s."feedbackStatus" = 'ready' AND f."sessionId" IS NOT NULL AND f."teacherSeenAt" IS NULL) AS unseen,
                    max(s."startedAt") FILTER (WHERE s."turnCount" > 0) AS "spokeAt",
                    max(s."startedAt") AS "startedAt"
             FROM "ClassroomSession" s
             LEFT JOIN "ClassroomFeedback" f ON f."sessionId" = s.id
             WHERE s."enrollmentId" = e.id
           ) s
           WHERE a."teacherProfileId" = $1 AND e.status <> 'removed'
           ORDER BY e."createdAt", e.id"#,
    )
    .bind(teacher_profile_id)
    .bind(ict_week_start(now))
    .fetch_all(db)
    .await?;
    let ok = ok_room_ids(db, rows.iter().map(|row| row.background_id.clone())).await?;
    let seat = |row: RosterRow| {
        let settings = settings_of(&row.seat);
        let room = room_of(&row.traits, row.background_id.as_deref(), &ok);
        let seat = row.seat;
        let open = seat.status == "invited";
        let code = seat.invite_code.filter(|code| open && !code.is_empty());
        let expires = seat.invite_expires_at.filter(|at| *at > now);
        RosterSeat {
            tutor: RosterTutor {
                id: seat.avatar_id,
                name: row.tutor_name,
                look: row.look,
                library_avatar_id: row.library_avatar_id,
                background: room.background,
                background_thumb_url: room.background_thumb_url,
            },
            progress: progress_of(
                &seat.status,
                row.spoke_at,
                row.week,
                seat.sessions_per_week,
                now,
            ),
            // Rounded half up.
            minutes_this_week: (row.week_seconds + 30) / 60,
            minutes_target: i64::from(seat.session_minutes) * i64::from(seat.sessions_per_week),
            settings,
            learner: row
                .display_name
                .zip(row.kind)
                .map(|(display_name, kind)| RosterLearner {
                    display_name,
                    band: age_band(Kind::from_db(&kind), row.birth_year, now),
                    kind,
                }),
            invite: code
                .zip(expires)
                .map(|(code, expires_at)| RosterInvite { code, expires_at }),
            last_practice_at: row.started_at,
            sessions_this_week: row.week,
            unseen_reports: row.unseen,
            id: seat.id,
            status: seat.status,
            seat_name: seat.seat_name,
        }
    };
    Ok(rows.into_iter().map(seat).collect())
}

/// The settings of a stored seat. A word or a length this build does not know becomes the usual one.
#[must_use]
pub fn settings_of(row: &EnrollmentRow) -> SeatSettings {
    let known = SESSION_MINUTES.contains(&row.session_minutes);
    SeatSettings {
        seat_name: row.seat_name.clone(),
        level: Level::of(&row.level).unwrap_or(Level::A2),
        session_minutes: if known { row.session_minutes } else { 10 },
        sessions_per_week: row.sessions_per_week,
        strictness: Strictness::of(&row.strictness).unwrap_or(Strictness::Balanced),
        focus_note: row.focus_note.clone(),
    }
}

/// The teacher's own seat, removed ones too.
///
/// # Errors
/// The database did not answer.
pub async fn seat_of_teacher(
    db: &Db,
    seat_id: &str,
    teacher_profile_id: &str,
) -> Result<Option<EnrollmentRow>, DbError> {
    if seat_id.contains('\0') {
        return Ok(None);
    }
    let seat = sqlx::query_as(
        r#"SELECT e.id, e."avatarId", e."learnerId", e."seatName", e."inviteCode", e."inviteExpiresAt", e.status, e.level,
                  e."sessionMinutes", e."sessionsPerWeek", e.strictness, e."focusNote", e."focusItems"
           FROM "ClassroomEnrollment" e JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
           WHERE e.id = $1 AND a."teacherProfileId" = $2"#,
    )
    .bind(seat_id)
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await?;
    Ok(seat)
}

#[cfg(test)]
#[path = "seats_tests.rs"]
pub(crate) mod tests;
