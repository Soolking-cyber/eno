//! `src/lib/classroom/report.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! A session's report and transcript as one viewer may see them. The teacher's note, the safety flag and everything of a flagged exchange
//! stay on the teacher's side: if a child spoke of harm at home, the account holder may be who they spoke of. What a learner said with a
//! phone number or a handle in it is masked for the teacher.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::http::StatusCode;
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use eno_core::cx::Error;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, code};
use indexmap::IndexMap;
use js_compat::json::as_javascript;
use js_compat::text::to_lower_case;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::constants::words;
use crate::limits::{ict_week_start, streak_window_start, weeks_in_a_row};

/// How many earlier reports [`previous_scores`] looks through.
const PREVIOUS_SCAN: i64 = 30;
/// How long after a lesson ends its report still opens with the celebration.
const CELEBRATE_WITHIN_MS: i64 = 15 * 60_000;
const HEARD_AS_MAX: usize = 6;

words! {
    /// The learner's account holder, the seat's teacher, or the teacher who ran a test.
    Viewer { Learner = "learner", Teacher = "teacher", Tester = "tester" }
}

/// A session with what its report is made of. No `Debug`: it holds what a child said.
#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ViewedSession {
    pub id: String,
    pub tester_id: Option<Uuid>,
    pub learner_id: Option<String>,
    pub avatar_id: String,
    pub avatar_name: String,
    #[sqlx(flatten)]
    pub teacher: ViewedTeacher,
    pub started_at: DbTime,
    pub ended_at: Option<DbTime>,
    pub status: String,
    pub feedback_status: String,
    pub learner_speech_ms: i32,
    /// None for a teacher's test.
    #[sqlx(skip)]
    pub seat: Option<ViewedSeat>,
    #[sqlx(skip)]
    pub learner: Option<ViewedLearner>,
    #[sqlx(skip)]
    pub feedback: Option<StoredFeedback>,
    /// The answered ones, and those that failed with a flag, in their order.
    #[sqlx(skip)]
    pub turns: Vec<ViewedTurn>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ViewedTeacher {
    pub profile_id: Uuid,
    pub full_name: String,
    pub photo_url: Option<String>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ViewedSeat {
    pub id: String,
    pub seat_name: String,
    pub status: String,
    pub avatar_id: String,
    pub learner_id: Option<String>,
    pub sessions_per_week: i32,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ViewedLearner {
    pub owner_id: Uuid,
    pub display_name: String,
    pub withdrawn_at: Option<DbTime>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct StoredFeedback {
    pub summary: String,
    pub summary_vi: String,
    pub wins: Value,
    pub mistakes: Value,
    pub pronunciation: Value,
    pub vocabulary: Value,
    pub scores: Value,
    pub safety_flag: Option<String>,
    pub teacher_note: String,
    pub teacher_seen_at: Option<DbTime>,
    pub learner_seen_at: Option<DbTime>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ViewedTurn {
    pub seq: i32,
    pub learner_text: Option<String>,
    pub reply_text: String,
    pub support_text: Option<String>,
    pub heard_as: Value,
    pub flag: Option<String>,
    pub learner_ms: i32,
}

/// `value && …`: a text that says something.
fn said(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn has_contact(text: &str) -> bool {
    contains_phone_number(text) || contains_contact_info(text)
}

/// A line as the teacher reads it.
fn mask_contact(text: &str) -> &str {
    if has_contact(text) {
        "[contact details hidden]"
    } else {
        text
    }
}

/// The session, and who `account` is to it. A teacher reads it only while the same learner holds the seat: one who leaves takes the
/// teacher's access along at once.
///
/// # Errors
/// `session_not_found`, also for everybody it does not concern.
pub async fn session_for_viewer(
    db: &Db,
    session_id: &str,
    account: Uuid,
) -> Result<(ViewedSession, Viewer), ApiError> {
    let found = find(db, session_id, account).await.map_err(Error::from)?;
    found.ok_or(ApiError::new(
        code!("session_not_found"),
        StatusCode::NOT_FOUND,
    ))
}

async fn find(
    db: &Db,
    session_id: &str,
    account: Uuid,
) -> Result<Option<(ViewedSession, Viewer)>, DbError> {
    // Postgres takes no NUL, so no session has such an id.
    if session_id.contains('\0') {
        return Ok(None);
    }
    let session: Option<ViewedSession> = sqlx::query_as(
        r#"SELECT s.id, s."testerId", s."learnerId", s."avatarId", s."startedAt", s."endedAt", s.status, s."feedbackStatus",
                  s."learnerSpeechMs", a.name AS "avatarName", t."profileId", t."fullName", t."photoUrl"
             FROM "ClassroomSession" s
             JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
             JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
            WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    let Some(mut session) = session else {
        return Ok(None);
    };
    session.seat = sqlx::query_as(
        r#"SELECT e.id, e."seatName", e.status, e."avatarId", e."learnerId", e."sessionsPerWeek"
             FROM "ClassroomSession" s JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId" WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    session.learner = sqlx::query_as(
        r#"SELECT "ownerId", "displayName", "withdrawnAt" FROM "ClassroomLearner" WHERE id = $1"#,
    )
    .bind(&session.learner_id)
    .fetch_optional(db)
    .await?;
    let Some(viewer) = viewer_of(&session, account) else {
        return Ok(None);
    };
    session.feedback = sqlx::query_as(
        r#"SELECT summary, "summaryVi", wins, mistakes, pronunciation, vocabulary, scores, "safetyFlag", "teacherNote", "teacherSeenAt",
                  "learnerSeenAt"
             FROM "ClassroomFeedback" WHERE "sessionId" = $1"#,
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    session.turns = sqlx::query_as(
        r#"SELECT seq, "learnerText", "replyText", "supportText", "heardAs", flag, "learnerMs"
             FROM "ClassroomTurn" WHERE "sessionId" = $1 AND (status = 'ok' OR (status = 'failed' AND flag IS NOT NULL)) ORDER BY seq"#,
    )
    .bind(session_id)
    .fetch_all(db)
    .await?;
    Ok(Some((session, viewer)))
}

/// The session's own learner decides about the family, never the one who holds the seat now.
fn viewer_of(s: &ViewedSession, account: Uuid) -> Option<Viewer> {
    if s.tester_id == Some(account) {
        return Some(Viewer::Tester);
    }
    if s.learner.as_ref().is_some_and(|l| l.owner_id == account) {
        return Some(Viewer::Learner);
    }
    let seat = s.seat.as_ref()?;
    let still_theirs = matches!(seat.status.as_str(), "active" | "paused")
        && seat.learner_id == s.learner_id
        && seat.avatar_id == s.avatar_id
        && s.learner.as_ref().is_none_or(|l| l.withdrawn_at.is_none());
    (s.teacher.profile_id == account && still_theirs).then_some(Viewer::Teacher)
}

/// No `Debug`, as [`ViewedSession`].
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub started_at: DbTime,
    pub ended_at: Option<DbTime>,
    pub status: String,
    pub feedback_status: String,
    pub talk_seconds: i64,
    pub teacher: ReportTeacher,
    pub learner: Option<ReportLearner>,
    pub feedback: Option<ReportFeedback>,
    pub transcript: Vec<Line>,
    pub heard_as: Vec<HeardAs>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportTeacher {
    pub name: String,
    pub photo_url: Option<String>,
    pub avatar_name: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportLearner {
    pub name: String,
    pub seat_id: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFeedback {
    pub summary: String,
    pub summary_vi: String,
    pub wins: Value,
    pub mistakes: Value,
    pub pronunciation: Value,
    pub vocabulary: Value,
    pub scores: Value,
    #[serde(flatten)]
    pub private: Option<Private>,
}

/// What only the teacher's side reads.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Private {
    pub teacher_note: String,
    pub safety_flag: Option<String>,
}

/// One exchange. `flag` only on the teacher's side.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub seq: i64,
    pub learner: Option<String>,
    pub avatar: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_vi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<String>,
}

/// "We heard … did you mean …?"
#[derive(Clone, PartialEq, Serialize)]
pub struct HeardAs {
    pub heard: String,
    pub meant: String,
}

/// The report as this viewer sees it. On the learner's side nothing gives a flagged exchange away: no gap in the numbers, no talk time of
/// it, no numbers on the mistakes.
///
/// # Errors
/// For the learner's side when a stored mistake is `null`, as in TypeScript.
pub fn report_for(s: &ViewedSession, viewer: Viewer) -> Result<Report, Error> {
    let teacher_side = viewer != Viewer::Learner;
    let shown = || {
        let turns = s.turns.iter();
        turns.filter(move |turn| teacher_side || said(turn.flag.as_deref()).is_none())
    };
    // Also for a report that is not ready.
    let mistakes = match &s.feedback {
        Some(f) if !teacher_side => without_turns(&f.mistakes)?,
        Some(f) => f.mistakes.clone(),
        None => Value::Null,
    };
    let speech_ms = if teacher_side {
        i64::from(s.learner_speech_ms)
    } else {
        shown().map(|turn| i64::from(turn.learner_ms)).sum()
    };
    let feedback = s.feedback.as_ref().filter(|_| s.feedback_status == "ready");
    let text = |text: &str| {
        let text = if teacher_side {
            mask_contact(text)
        } else {
            text
        };
        text.to_owned()
    };
    let line = |(seq, turn): (i64, &ViewedTurn)| Line {
        seq: if teacher_side { turn.seq.into() } else { seq },
        learner: turn.learner_text.as_deref().map(text),
        avatar: text(&turn.reply_text),
        avatar_vi: said(turn.support_text.as_deref()).map(text),
        flag: said(turn.flag.as_deref())
            .filter(|_| teacher_side)
            .map(str::to_owned),
    };
    Ok(Report {
        id: s.id.clone(),
        started_at: s.started_at,
        ended_at: s.ended_at,
        status: s.status.clone(),
        feedback_status: s.feedback_status.clone(),
        // `Math.round(ms / 1000)`
        talk_seconds: (speech_ms + 500).div_euclid(1000),
        teacher: ReportTeacher {
            name: s.teacher.full_name.clone(),
            photo_url: s.teacher.photo_url.clone(),
            avatar_name: s.avatar_name.clone(),
        },
        learner: s.seat.as_ref().map(|seat| {
            let own = s.learner.as_ref().map(|learner| &learner.display_name);
            ReportLearner {
                name: own.unwrap_or(&seat.seat_name).clone(),
                seat_id: seat.id.clone(),
            }
        }),
        feedback: feedback.map(|f| ReportFeedback {
            summary: f.summary.clone(),
            summary_vi: f.summary_vi.clone(),
            wins: as_javascript(f.wins.clone()),
            mistakes: as_javascript(mistakes),
            pronunciation: as_javascript(f.pronunciation.clone()),
            vocabulary: as_javascript(f.vocabulary.clone()),
            scores: as_javascript(f.scores.clone()),
            private: teacher_side.then(|| Private {
                teacher_note: f.teacher_note.clone(),
                safety_flag: f.safety_flag.clone(),
            }),
        }),
        transcript: (1..).zip(shown()).map(line).collect(),
        heard_as: heard_as(shown(), teacher_side),
    })
}

/// `mistakes.map(({ turn, ...m }) => m)`; what is no list stays.
fn without_turns(mistakes: &Value) -> Result<Value, Error> {
    let Value::Array(items) = mistakes else {
        return Ok(mistakes.clone());
    };
    let rest = |item: &Value| match item {
        Value::Null => Err(Error::Other("a stored mistake is null".to_owned())),
        Value::Object(mistake) => {
            let mut mistake = mistake.clone();
            mistake.shift_remove("turn");
            Ok(mistake.into())
        }
        // Rows nobody writes: what `...` makes of them.
        Value::Array(items) => Ok(by_index(items.iter().cloned())),
        Value::String(text) => {
            let units = text.encode_utf16();
            Ok(by_index(
                units.map(|unit| String::from_utf16_lossy(&[unit]).into()),
            ))
        }
        Value::Bool(_) | Value::Number(_) => Ok(Map::new().into()),
    };
    items.iter().map(rest).collect()
}

fn by_index(items: impl Iterator<Item = Value>) -> Value {
    let named = (0_usize..).zip(items);
    named.map(|(i, item)| (i.to_string(), item)).collect()
}

/// The tutor's guesses at words misheard: each pair once, at its first place with its last spelling.
fn heard_as<'a>(turns: impl Iterator<Item = &'a ViewedTurn>, teacher_side: bool) -> Vec<HeardAs> {
    let mut pairs = IndexMap::new();
    for item in turns.filter_map(|turn| turn.heard_as.as_array()).flatten() {
        let word = |name| item.get(name).and_then(Value::as_str);
        let (Some(heard), Some(meant)) = (word("heard"), word("meant")) else {
            continue;
        };
        if teacher_side && (has_contact(heard) || has_contact(meant)) {
            continue;
        }
        let key = format!("{}>{}", to_lower_case(heard), to_lower_case(meant));
        let (heard, meant) = (heard.to_owned(), meant.to_owned());
        pairs.insert(key, HeardAs { heard, meant });
    }
    pairs.into_values().take(HEARD_AS_MAX).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Scores {
    pub pronunciation: Option<f64>,
    pub fluency: Option<f64>,
}

/// Each score in the latest earlier session of the same seat and learner that has it. None for a test and for a report that is not ready.
pub async fn previous_scores(db: &Db, s: &ViewedSession) -> Result<Option<Scores>, DbError> {
    let (Some(seat), Some(learner), "ready") = (&s.seat, &s.learner_id, s.feedback_status.as_str())
    else {
        return Ok(None);
    };
    let earlier: Vec<Value> = sqlx::query_scalar(
        r#"SELECT f.scores FROM "ClassroomSession" s JOIN "ClassroomFeedback" f ON f."sessionId" = s.id
            WHERE s."enrollmentId" = $1 AND s."learnerId" = $2 AND s."startedAt" < $3 AND s."feedbackStatus" = 'ready'
            ORDER BY s."startedAt" DESC, s.id DESC LIMIT $4"#,
    )
    .bind(&seat.id)
    .bind(learner)
    .bind(s.started_at)
    .bind(PREVIOUS_SCAN)
    .fetch_all(db)
    .await?;
    let latest = |name| earlier.iter().find_map(|scores| scores.get(name)?.as_f64());
    Ok(Some(Scores {
        pronunciation: latest("pronunciation"),
        fluency: latest("fluency"),
    }))
}

/// The week as the home shows it: sessions so far, the seat's target, weeks in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Celebration {
    pub done: usize,
    pub of: i32,
    pub streak: u32,
}

/// For the learner's side alone, right after a lesson they spoke in. The server decides: an address with `?done=1` survives a bookmark.
pub async fn celebration_for(
    db: &Db,
    s: &ViewedSession,
    viewer: Viewer,
    talk_seconds: i64,
    now: DbTime,
) -> Result<Option<Celebration>, DbError> {
    let (Viewer::Learner, Some(seat), Some(learner), Some(ended)) =
        (viewer, &s.seat, &s.learner_id, s.ended_at)
    else {
        return Ok(None);
    };
    if talk_seconds <= 0 || now.millis() - ended.millis() > CELEBRATE_WITHIN_MS {
        return Ok(None);
    }
    let spoken: Vec<DbTime> = sqlx::query_scalar(
        r#"SELECT "startedAt" FROM "ClassroomSession"
            WHERE "enrollmentId" = $1 AND "learnerId" = $2 AND "turnCount" > 0 AND "startedAt" >= $3"#,
    )
    .bind(&seat.id)
    .bind(learner)
    .bind(streak_window_start(now))
    .fetch_all(db)
    .await?;
    let monday = ict_week_start(now);
    Ok(Some(Celebration {
        done: spoken.iter().filter(|at| **at >= monday).count(),
        of: seat.sessions_per_week,
        streak: weeks_in_a_row(&spoken, now),
    }))
}

#[cfg(test)]
#[path = "report_tests.rs"]
pub(crate) mod tests;
