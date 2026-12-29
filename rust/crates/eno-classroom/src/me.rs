//! `src/lib/classroom/me.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! What /classroom shows an account: its teacher side, and the learners it owns with the seats of each. A learner's class is open when its
//! teacher is admitted.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use js_compat::json::as_javascript;
use js_compat::text::utf16_truncate;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::backgrounds::Background;
use crate::backgrounds_upload::{ok_room_ids, room_of};
use crate::config::classroom_open_for;
use crate::constants::LIMITS;
use crate::limits::{
    Kind, effective_minutes, ict_day_start, ict_week_start, streak_window_start, weeks_in_a_row,
};
use crate::plans::{PlanRow, parse_focus, pick_plan};

/// The latest sessions of a seat that are read: a week holds up to three starts a day.
const SESSIONS: i64 = 40;
/// The newest open plans of a seat that are read.
const PLANS: i64 = 10;
const REPORTS: usize = 5;
const TOPIC_MAX: usize = 120;

#[derive(Clone, PartialEq, Serialize)]
pub struct ClassroomMe {
    /// None for an account without a teacher profile.
    pub teacher: Option<TeacherSide>,
    pub learners: Vec<OwnLearner>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherSide {
    pub teacher_profile_id: String,
    pub full_name: String,
    pub photo_url: Option<String>,
    pub nationality: String,
    pub open: bool,
    /// The oldest first, without the archived ones.
    pub tutors: Vec<TutorCard>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TutorCard {
    pub id: String,
    pub name: String,
    pub best_for: String,
    pub look: String,
    pub custom_status: String,
    pub library_avatar_id: Option<String>,
    pub voice: String,
    pub background: Background,
    pub background_thumb_url: Option<String>,
    /// Seats that are not removed; an open invite counts.
    pub students: i64,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnLearner {
    pub id: String,
    pub kind: Kind,
    pub display_name: String,
    pub birth_year: Option<i32>,
    pub seats: Vec<OwnSeat>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnSeat {
    pub id: String,
    pub status: String,
    pub teacher_name: String,
    pub teacher_photo_url: Option<String>,
    pub avatar_name: String,
    pub avatar_background: Background,
    /// None: a plain colour.
    pub avatar_background_url: Option<String>,
    pub open: bool,
    pub minutes: i32,
    pub sessions_per_week: i32,
    pub sessions_this_week: usize,
    pub weeks_in_a_row: u32,
    pub practised_today: bool,
    pub live_session_id: Option<String>,
    /// What the next session is about.
    pub next_topic: Option<String>,
    pub reports: Vec<ReportCard>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCard {
    pub id: String,
    pub started_at: DbTime,
    pub feedback_status: String,
    pub summary: String,
    pub scores: Option<Value>,
    pub unseen: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TeacherRow {
    id: String,
    full_name: String,
    photo_url: Option<String>,
    nationality: String,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TutorRow {
    id: String,
    name: String,
    best_for: String,
    look: String,
    custom_status: String,
    library_avatar_id: Option<String>,
    voice: String,
    traits: Value,
    background_id: Option<String>,
    students: i64,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct LearnerRow {
    id: String,
    kind: String,
    display_name: String,
    birth_year: Option<i32>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SeatRow {
    id: String,
    learner_id: String,
    status: String,
    session_minutes: i32,
    sessions_per_week: i32,
    avatar_name: String,
    traits: Value,
    background_id: Option<String>,
    full_name: String,
    photo_url: Option<String>,
    profile_id: Uuid,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct OpenPlanRow {
    enrollment_id: String,
    id: String,
    source: String,
    status: String,
    brief: String,
    focus: Value,
    opening_line: String,
    updated_at: DbTime,
    from_session_id: Option<String>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SessionRow {
    enrollment_id: String,
    id: String,
    learner_id: Option<String>,
    started_at: DbTime,
    status: String,
    turn_count: i32,
    feedback_status: String,
    has_feedback: bool,
    summary: Option<String>,
    scores: Option<Value>,
    learner_seen_at: Option<DbTime>,
}

/// The seats of one page with everything that hangs on them.
struct Seats {
    rows: Vec<SeatRow>,
    plans: HashMap<String, Vec<PlanRow>>,
    sessions: HashMap<String, Vec<SessionRow>>,
    /// The starts of the sessions the learner spoke in, as far back as a streak goes, by seat and learner.
    spoken: HashMap<(String, String), Vec<DbTime>>,
}

/// # Errors
/// When the database fails. A classroom switch that cannot be read is closed, not an error.
pub async fn classroom_me(cx: &Cx, profile_id: Uuid, now: DbTime) -> Result<ClassroomMe, DbError> {
    let teacher = teacher_of(&cx.db, profile_id).await?;
    let learners: Vec<LearnerRow> = sqlx::query_as(
        r#"SELECT id, kind, "displayName", "birthYear" FROM "ClassroomLearner" WHERE "ownerId" = $1 ORDER BY "createdAt", id"#,
    )
    .bind(profile_id)
    .fetch_all(&cx.db)
    .await?;
    let seats = seats_of(&cx.db, &learners, now).await?;

    let tutors = teacher.iter().flat_map(|(_, tutors)| tutors);
    let rooms = tutors.map(|tutor| &tutor.background_id);
    let rooms = rooms.chain(seats.rows.iter().map(|seat| &seat.background_id));
    let rooms: Vec<Option<String>> = rooms.cloned().collect();
    let rooms = ok_room_ids(&cx.db, rooms).await?;

    let mut open = HashMap::new();
    let teachers = seats.rows.iter().map(|seat| seat.profile_id);
    for account in teacher.iter().map(|_| profile_id).chain(teachers) {
        if let std::collections::hash_map::Entry::Vacant(entry) = open.entry(account) {
            entry.insert(classroom_open_for(cx, account, false).await?.0);
        }
    }
    let is_open = |account: Uuid| open.get(&account) == Some(&true);

    let own_seats = |learner: &LearnerRow| {
        let own = seats.rows.iter();
        let own = own.filter(|seat| seat.learner_id == learner.id);
        own.map(|seat| own_seat(&seats, learner, seat, &rooms, is_open(seat.profile_id), now))
            .collect()
    };
    Ok(ClassroomMe {
        teacher: teacher.map(|(row, tutors)| TeacherSide {
            teacher_profile_id: row.id,
            full_name: row.full_name,
            photo_url: row.photo_url,
            nationality: row.nationality,
            open: is_open(profile_id),
            tutors: tutors.into_iter().map(|t| tutor_card(t, &rooms)).collect(),
        }),
        learners: learners
            .iter()
            .map(|learner| OwnLearner {
                id: learner.id.clone(),
                kind: Kind::from_db(&learner.kind),
                display_name: learner.display_name.clone(),
                birth_year: learner.birth_year,
                seats: own_seats(learner),
            })
            .collect(),
    })
}

async fn teacher_of(
    db: &Db,
    profile_id: Uuid,
) -> Result<Option<(TeacherRow, Vec<TutorRow>)>, DbError> {
    let teacher: Option<TeacherRow> = sqlx::query_as(
        r#"SELECT id, "fullName", "photoUrl", nationality FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(db)
    .await?;
    let Some(teacher) = teacher else {
        return Ok(None);
    };
    let tutors = sqlx::query_as(
        r#"SELECT a.id, a.name, a."bestFor", a.look, a."customStatus", a."libraryAvatarId", a.voice, a.traits, a."backgroundId",
                  (SELECT count(*) FROM "ClassroomEnrollment" e WHERE e."avatarId" = a.id AND e.status <> 'removed') AS students
             FROM "ClassroomAvatar" a
            WHERE a."teacherProfileId" = $1 AND a."archivedAt" IS NULL ORDER BY a."createdAt", a.id"#,
    )
    .bind(&teacher.id)
    .fetch_all(db)
    .await?;
    Ok(Some((teacher, tutors)))
}

async fn seats_of(db: &Db, learners: &[LearnerRow], now: DbTime) -> Result<Seats, DbError> {
    let mut seats = Seats {
        rows: Vec::new(),
        plans: HashMap::new(),
        sessions: HashMap::new(),
        spoken: HashMap::new(),
    };
    let learners: Vec<&str> = learners.iter().map(|learner| learner.id.as_str()).collect();
    if learners.is_empty() {
        return Ok(seats);
    }
    seats.rows = sqlx::query_as(
        r#"SELECT e.id, e."learnerId", e.status, e."sessionMinutes", e."sessionsPerWeek", a.name AS "avatarName", a.traits,
                  a."backgroundId", t."fullName", t."photoUrl", t."profileId"
             FROM "ClassroomEnrollment" e
             JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
             JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
            WHERE e."learnerId" = ANY($1) AND e.status IN ('active', 'paused') ORDER BY e."claimedAt", e.id"#,
    )
    .bind(learners)
    .fetch_all(db)
    .await?;
    let ids: Vec<&str> = seats.rows.iter().map(|seat| seat.id.as_str()).collect();
    if ids.is_empty() {
        return Ok(seats);
    }

    let plans: Vec<OpenPlanRow> = sqlx::query_as(
        r#"SELECT p."enrollmentId", p.id, p.source, p.status, p.brief, p.focus, p."openingLine", p."updatedAt", p."fromSessionId"
             FROM unnest($1::text[]) AS seat (id)
            CROSS JOIN LATERAL (
                  SELECT "enrollmentId", id, source, status, brief, focus, "openingLine", "updatedAt", "fromSessionId"
                    FROM "ClassroomPlan" WHERE "enrollmentId" = seat.id AND status <> 'used'
                   ORDER BY "updatedAt" DESC, id DESC LIMIT $2) p
            ORDER BY p."updatedAt" DESC, p.id DESC"#,
    )
    .bind(&ids)
    .bind(PLANS)
    .fetch_all(db)
    .await?;
    let sessions: Vec<SessionRow> = sqlx::query_as(
        r#"SELECT s."enrollmentId", s.id, s."learnerId", s."startedAt", s.status, s."turnCount", s."feedbackStatus",
                  f."sessionId" IS NOT NULL AS "hasFeedback", f.summary, f.scores, f."learnerSeenAt"
             FROM unnest($1::text[]) AS seat (id)
            CROSS JOIN LATERAL (
                  SELECT "enrollmentId", id, "learnerId", "startedAt", status, "turnCount", "feedbackStatus"
                    FROM "ClassroomSession" WHERE "enrollmentId" = seat.id ORDER BY "startedAt" DESC, id DESC LIMIT $2) s
             LEFT JOIN "ClassroomFeedback" f ON f."sessionId" = s.id
            ORDER BY s."startedAt" DESC, s.id DESC"#,
    )
    .bind(&ids)
    .bind(SESSIONS)
    .fetch_all(db)
    .await?;
    // The latest sessions do not reach half a year back.
    let spoken: Vec<(String, String, DbTime)> = sqlx::query_as(
        r#"SELECT "enrollmentId", "learnerId", "startedAt" FROM "ClassroomSession"
            WHERE "enrollmentId" = ANY($1) AND "turnCount" > 0 AND "startedAt" >= $2 AND "learnerId" IS NOT NULL"#,
    )
    .bind(&ids)
    .bind(streak_window_start(now))
    .fetch_all(db)
    .await?;

    for plan in plans {
        let of_seat = seats.plans.entry(plan.enrollment_id).or_default();
        of_seat.push(PlanRow {
            id: plan.id,
            source: plan.source,
            status: plan.status,
            brief: plan.brief,
            focus: plan.focus,
            opening_line: plan.opening_line,
            updated_at: plan.updated_at,
            from_session_id: plan.from_session_id,
        });
    }
    for session in sessions {
        let of_seat = seats.sessions.entry(session.enrollment_id.clone());
        of_seat.or_default().push(session);
    }
    for (seat, learner, at) in spoken {
        seats.spoken.entry((seat, learner)).or_default().push(at);
    }
    Ok(seats)
}

fn tutor_card(row: TutorRow, rooms: &HashSet<String>) -> TutorCard {
    let room = room_of(&row.traits, row.background_id.as_deref(), rooms);
    TutorCard {
        id: row.id,
        name: row.name,
        best_for: row.best_for,
        look: row.look,
        custom_status: row.custom_status,
        library_avatar_id: row.library_avatar_id,
        voice: row.voice,
        background: room.background,
        background_thumb_url: room.background_thumb_url,
        students: row.students,
    }
}

fn own_seat(
    seats: &Seats,
    learner: &LearnerRow,
    seat: &SeatRow,
    rooms: &HashSet<String>,
    open: bool,
    now: DbTime,
) -> OwnSeat {
    let (monday, today) = (ict_week_start(now), ict_day_start(now));
    // A seat's earlier learner lends them nothing.
    let mine = || {
        let all = seats.sessions.get(&seat.id).into_iter().flatten();
        all.filter(|session| session.learner_id.as_ref() == Some(&learner.id))
    };
    let spoke_since = |start: DbTime| {
        let spoke = mine().filter(|session| session.turn_count > 0);
        spoke.filter(|session| session.started_at >= start).count()
    };
    let starts_today = mine().filter(|session| session.started_at >= today).count();
    let starts_today = i64::try_from(starts_today).unwrap_or(i64::MAX);
    let spoken = (seat.id.clone(), learner.id.clone());
    let spoken = seats.spoken.get(&spoken).map_or(&[][..], Vec::as_slice);
    let next = seats.plans.get(&seat.id).and_then(|plans| pick_plan(plans));
    let room = room_of(&seat.traits, seat.background_id.as_deref(), rooms);
    let kind = Kind::from_db(&learner.kind);
    OwnSeat {
        id: seat.id.clone(),
        status: seat.status.clone(),
        teacher_name: seat.full_name.clone(),
        teacher_photo_url: seat.photo_url.clone(),
        avatar_name: seat.avatar_name.clone(),
        avatar_background: room.background,
        avatar_background_url: room.background_url,
        open,
        minutes: effective_minutes(seat.session_minutes, kind, learner.birth_year, now),
        sessions_per_week: seat.sessions_per_week,
        sessions_this_week: spoke_since(monday),
        weeks_in_a_row: weeks_in_a_row(spoken, now),
        // The day also ends with its last start, as for a session.
        practised_today: spoke_since(today) > 0 || starts_today >= LIMITS.starts_per_day,
        live_session_id: mine()
            .find(|session| session.status == "live")
            .map(|session| session.id.clone()),
        next_topic: next.map(|plan| {
            let goal = parse_focus(&plan.focus).goals.into_iter().next();
            goal.unwrap_or_else(|| utf16_truncate(&plan.brief, TOPIC_MAX))
        }),
        reports: mine()
            .filter(|session| session.status == "ended")
            .take(REPORTS)
            .map(report_card)
            .collect(),
    }
}

fn report_card(session: &SessionRow) -> ReportCard {
    ReportCard {
        id: session.id.clone(),
        started_at: session.started_at,
        feedback_status: session.feedback_status.clone(),
        summary: session.summary.clone().unwrap_or_default(),
        scores: session.scores.clone().map(as_javascript),
        unseen: session.feedback_status == "ready"
            && session.has_feedback
            && session.learner_seen_at.is_none(),
    }
}

#[cfg(test)]
#[path = "me_tests.rs"]
mod tests;
