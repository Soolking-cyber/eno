//! `src/lib/classroom/session-start.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.
//!
//! The start of a session, a learner's at their seat or a teacher's try of a tutor. One transaction under two locks: the owner's, so that a
//! double tap starts one session, and the classroom's budget. A session that is still live is given back, not refused.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::StatusCode;
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, TxOptions, cuid};
use eno_guard::{ApiError, code};
use eno_trust::user_blocks::is_staff_profile;
use js_compat::text::utf16_len;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::backgrounds::Background;
use crate::backgrounds_upload::{ok_room_ids, room_of};
use crate::budget::{BUDGET_LOCK, BudgetCaps, Cap, budget_refusal, budget_use};
use crate::config::{ClassroomConfig, classroom_open_for};
use crate::constants::{LIMITS, Level, SESSION_MINUTES, Strictness, words};
use crate::library_avatars::library_avatar_by_id;
use crate::limits::{
    AgeBand, Kind, StartRefusal, age_band, effective_minutes, frequency_refusal, ict_day_start,
    ict_week_start, needs_assent, next_practice_at, under13,
};
use crate::llm_openai::open_ai_config;
use crate::notices::{TEACHER_VIEW_NOTICE_VERSION, practice_consent_current};
use crate::own_voice::tutor_voice;
use crate::pace::{VoicePace, VoiceStyle, clamp_pace, default_pace, pace_range, voice_style};
use crate::persona::{Pace, parse_traits};
use crate::plans::{PlanFocus, PlanRow, first_plan, parse_focus, pick_plan};
use crate::refusal::{NextAtCode, NextAtRefusal};
use crate::session_end::session_lock;
use crate::session_voice::{BoxOpts, SessionVoice, VoiceRef};
use crate::soniox::soniox_config;
use crate::spatius::{SpatiusConfig, spatius_config};
use crate::tutor_ai::warm_tutor_brain;
use crate::tutors::{Tutor, default_tutor};

/// How long a start waits for Soniox to say its opening line before the box says it.
const OPENING_WAIT: Duration = Duration::from_millis(2_500);
const TUTOR_ID_MAX: usize = 64;
const MINUTE_MS: i64 = 60_000;

/// A try of eno's own team: as long as the longest session a teacher can give, and never refused for the day's count.
pub const STAFF_TEST_MINUTES: i32 = SESSION_MINUTES[SESSION_MINUTES.len() - 1];
const DEV_TEST_MINUTES: i32 = 15;

/// What a resumed session says when its latest exchange was flagged: ⛔ never the safety words again, never a drill.
const NEUTRAL_RESUME: &str = "Let's keep practising. What would you like to talk about now?";

/// For trying things on one's own computer: `CLASSROOM_DEV_UNLIMITED=1` lifts the counts per day and week. ⛔ A release build has none of it.
fn dev_unlimited(cx: &Cx) -> bool {
    cfg!(debug_assertions)
        && cx.config.get("NODE_ENV") == Some("development")
        && cx.config.get("CLASSROOM_DEV_UNLIMITED") == Some("1")
}

/// Who starts what: a learner at a seat, or a teacher who tries one of their tutors, the oldest when none is named.
#[derive(Clone, Debug, PartialEq)]
pub enum StartTarget {
    Seat(String),
    Test { tutor_id: Option<String> },
}

#[derive(Clone, Debug)]
pub enum StartError {
    Api(ApiError),
    NextAt(NextAtRefusal),
}

impl From<ApiError> for StartError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl From<DbError> for StartError {
    fn from(error: DbError) -> Self {
        Self::Api(Error::from(error).into())
    }
}

impl From<sqlx::Error> for StartError {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

/// `throw new ApiError(code, 409)`
macro_rules! conflict {
    ($code:literal) => {
        ApiError::new(code!($code), StatusCode::CONFLICT)
    };
}

words! {
    /// With the animated face, or the voice alone.
    Mode { Avatar = "avatar", Voice = "voice" }
}

impl Mode {
    fn from_db(word: &str) -> Self {
        Self::of(word).unwrap_or(Self::Voice)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartedSession {
    pub id: String,
    pub ends_at: DbTime,
    pub mode: Mode,
    pub resumed: bool,
    pub avatar: ShownTutor,
    /// Empty for a teacher's try.
    pub learner_name: String,
    pub band: AgeBand,
    pub opening: SpokenOpening,
    pub pace: VoicePace,
    /// The paces to choose from, the slowest first.
    pub paces: &'static [VoicePace],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownTutor {
    pub name: String,
    /// The teacher's.
    pub photo_url: Option<String>,
    pub voice: String,
    pub spatius_avatar_id: Option<String>,
    pub background: Background,
    /// The room to draw; `None` is the plain colour.
    pub background_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpokenOpening {
    pub text: String,
    /// Base64; `None` when no voice could say it.
    pub audio: Option<String>,
    pub expect: Option<String>,
    /// The last Vietnamese help of a resumed session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
}

/// What a session works on.
#[derive(Clone, Debug)]
pub struct SessionPlan {
    pub brief: String,
    pub focus: PlanFocus,
    pub opening_line: String,
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub text: String,
    pub expect: Option<String>,
}

/// The first line of a session, and with it the first drill of the plan. ⛔ A line in which the filter of the site finds a phone number or
/// a handle is not spoken: a plain hello takes its place, and such a drill is passed over.
#[must_use]
pub fn opening_of(plan: &SessionPlan, avatar_name: &str) -> Opening {
    let contact = |text: &str| contains_phone_number(text) || contains_contact_info(text);
    let line = if contact(&plan.opening_line) {
        let name = if avatar_name.is_empty() {
            "your practice partner"
        } else {
            avatar_name
        };
        format!("Hi! I'm {name}. How are you today?")
    } else {
        plan.opening_line.clone()
    };
    match plan.focus.drill.iter().find(|drill| !contact(drill)) {
        None => Opening {
            text: line,
            expect: None,
        },
        Some(drill) => Opening {
            text: format!("{line} Let's warm up first. Please say after me: {drill}"),
            expect: Some(drill.clone()),
        },
    }
}

fn first_plan_of(level: &str, tutor: &Tutor) -> SessionPlan {
    let first = first_plan(level, &tutor.greeting, &tutor.name);
    SessionPlan {
        brief: first.brief,
        focus: first.focus,
        opening_line: first.opening_line,
        plan_id: None,
    }
}

/// The plan picked for the seat, else the first plan for its level.
fn plan_from(picked: Option<&PlanRow>, level: &str, tutor: &Tutor) -> SessionPlan {
    let Some(picked) = picked else {
        return first_plan_of(level, tutor);
    };
    let lines = [&picked.opening_line, &tutor.greeting];
    let opening_line = lines.into_iter().find(|line| !line.is_empty()).cloned();
    SessionPlan {
        brief: picked.brief.clone(),
        focus: parse_focus(&picked.focus),
        opening_line: opening_line
            .unwrap_or_else(|| format!("Hi! It's {} again. How are you today?", tutor.name)),
        plan_id: Some(picked.id.clone()),
    }
}

/// The plans of a seat that no session has used, the newest first.
async fn waiting_plans(
    db: impl PgExecutor<'_>,
    seat_id: &str,
) -> Result<Vec<PlanRow>, sqlx::Error> {
    type Row = (
        String,
        String,
        String,
        String,
        Value,
        String,
        DbTime,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, source, status, brief, focus, "openingLine", "updatedAt", "fromSessionId"
           FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status <> 'used' ORDER BY "updatedAt" DESC, id LIMIT 10"#,
    )
    .bind(seat_id)
    .fetch_all(db)
    .await?;
    let plan =
        |(id, source, status, brief, focus, opening_line, updated_at, from_session_id)| PlanRow {
            id,
            source,
            status,
            brief,
            focus,
            opening_line,
            updated_at,
            from_session_id,
        };
    Ok(rows.into_iter().map(plan).collect())
}

/// A tutor by its id, archived or not; only of this teacher when one is given.
async fn tutor_by_id(
    db: impl PgExecutor<'_>,
    id: &str,
    teacher_profile_id: Option<&str>,
) -> Result<Option<Tutor>, sqlx::Error> {
    sqlx::query_as(
        r#"SELECT id, "teacherProfileId", name, persona, traits, greeting, voice, look, "libraryAvatarId", "customStatus",
                  "spatiusAvatarId", "photoConsentVersion", "photoConsentAt", "photoWithdrawnAt", "createdAt", "updatedAt", "bestFor",
                  "archivedAt", "backgroundId", "ownVoiceId"
           FROM "ClassroomAvatar" WHERE id = $1 AND ($2::text IS NULL OR "teacherProfileId" = $2)"#,
    )
    .bind(id)
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await
}

/// What a learner agreed to, as it is stored.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Consent {
    withdrawn_at: Option<DbTime>,
    practice_consent_version: Option<String>,
    teacher_view_consent_version: Option<String>,
}

impl Consent {
    /// ⛔ Without it there is no practice, and nothing the learner said goes to a voice service.
    fn holds(&self) -> bool {
        self.withdrawn_at.is_none()
            && practice_consent_current(self.practice_consent_version.as_deref())
            && self.teacher_view_consent_version.as_deref() == Some(TEACHER_VIEW_NOTICE_VERSION)
    }
}

#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SeatRow {
    id: String,
    avatar_id: String,
    status: String,
    level: String,
    session_minutes: i32,
    sessions_per_week: i32,
    strictness: String,
    learner_id: String,
    display_name: String,
    kind: String,
    birth_year: Option<i32>,
    assent_at: Option<DbTime>,
    voice_pace: Option<String>,
    #[sqlx(flatten)]
    consent: Consent,
    /// The teacher's account.
    profile_id: Uuid,
    photo_url: Option<String>,
}

/// A seat with its learner and its tutor.
#[derive(Clone, Debug)]
struct Seat {
    row: SeatRow,
    tutor: Tutor,
}

impl Seat {
    /// The learner's own seat, found only through them.
    async fn load(db: &Db, seat_id: &str, account_id: Uuid) -> Result<Option<Self>, DbError> {
        if seat_id.contains('\0') {
            return Ok(None);
        }
        let row: Option<SeatRow> = sqlx::query_as(
            r#"SELECT e.id, e."avatarId", e.status, e.level, e."sessionMinutes", e."sessionsPerWeek", e.strictness,
                      l.id AS "learnerId", l."displayName", l.kind, l."birthYear", l."assentAt", l."voicePace",
                      l."withdrawnAt", l."practiceConsentVersion", l."teacherViewConsentVersion",
                      t."profileId", t."photoUrl"
               FROM "ClassroomEnrollment" e
               JOIN "ClassroomLearner" l ON l.id = e."learnerId"
               JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
               JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
               WHERE e.id = $1 AND l."ownerId" = $2"#,
        )
        .bind(seat_id)
        .bind(account_id)
        .fetch_optional(db)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let tutor = tutor_by_id(db, &row.avatar_id, None).await?;
        Ok(tutor.map(|tutor| Self { row, tutor }))
    }

    fn kind(&self) -> Kind {
        Kind::from_db(&self.row.kind)
    }

    /// A child old enough for a yes of their own who has not given it.
    fn lacks_assent(&self, now: DbTime) -> bool {
        self.row.assent_at.is_none() && needs_assent(self.kind(), self.row.birth_year, now)
    }

    /// Could this learner practise here, the switch and the limits aside?
    fn ready(&self, now: DbTime) -> bool {
        self.row.status == "active" && self.row.consent.holds() && !self.lacks_assent(now)
    }

    fn band(&self, now: DbTime) -> AgeBand {
        age_band(self.kind(), self.row.birth_year, now)
    }

    /// The learner's own choice of an earlier session, else that of their age and level, always within the bounds of their age.
    fn pace(&self, band: AgeBand) -> VoicePace {
        let usual = pace_for(band, &self.row.level, &self.tutor);
        clamp_pace(self.row.voice_pace.as_deref(), band, usual)
    }
}

fn pace_for(band: AgeBand, level: &str, tutor: &Tutor) -> VoicePace {
    let pace = parse_traits(&tutor.traits).pace;
    default_pace(band, level, Some(pace.as_str()))
}

/// A try is that of an adult at B1, or at A2 when the tutor is "Slow & simple".
fn test_level(tutor: &Tutor) -> Level {
    match parse_traits(&tutor.traits).pace {
        Pace::Slow => Level::A2,
        Pace::Natural => Level::B1,
    }
}

fn test_pace(tutor: &Tutor) -> VoicePace {
    pace_for(AgeBand::Adult, test_level(tutor).as_str(), tutor)
}

/// The teacher who tries, and the tutor, if it is one of theirs.
struct Trying {
    teacher_id: String,
    photo_url: Option<String>,
    tutor: Option<Tutor>,
}

impl Trying {
    /// `None` without a teacher profile. ⛔ A tutor that is named may be archived: a try that was running when that happened must still reload.
    async fn load(
        db: &Db,
        account_id: Uuid,
        tutor_id: Option<&str>,
    ) -> Result<Option<Self>, DbError> {
        let teacher: Option<(String, Option<String>)> =
            sqlx::query_as(r#"SELECT id, "photoUrl" FROM "TeacherProfile" WHERE "profileId" = $1"#)
                .bind(account_id)
                .fetch_optional(db)
                .await?;
        let Some((teacher_id, photo_url)) = teacher else {
            return Ok(None);
        };
        let tutor = match tutor_id {
            None => default_tutor(db, &teacher_id).await?,
            Some(id) if id.is_empty() || utf16_len(id) > TUTOR_ID_MAX || id.contains('\0') => None,
            Some(id) => tutor_by_id(db, id, Some(&teacher_id)).await?,
        };
        Ok(Some(Self {
            teacher_id,
            photo_url,
            tutor,
        }))
    }
}

/// The animated face of a session, `None` for the voice alone: only with an account at Spatius, a tutor that has one, and ⛔ never for a
/// child under 13 unless Spatius agreed.
fn face_of(spatius: Option<&SpatiusConfig>, tutor: &Tutor, allowed: bool) -> Option<String> {
    spatius.filter(|_| allowed)?;
    let library = tutor.library_avatar_id.as_deref();
    if tutor.look == "library" && library.is_some_and(|id| library_avatar_by_id(id).is_some()) {
        return tutor.library_avatar_id.clone();
    }
    if tutor.look == "custom" && tutor.custom_status == "ready" {
        return tutor.spatius_avatar_id.clone().filter(|id| !id.is_empty());
    }
    None
}

/// May this learner have a face at all?
fn face_allowed(seat: &Seat, config: &ClassroomConfig, now: DbTime) -> bool {
    config.spatius_children_ok || !under13(seat.kind(), seat.row.birth_year, now)
}

/// What the page needs to draw a face. ⛔ Never a token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacePreview {
    pub avatar_id: String,
    pub app_id: String,
    pub region: String,
}

/// The face a start would give, asked for while the intro is up. `None`: the voice alone, or a start that would be refused outright.
/// Nothing is reserved or billed.
///
/// # Errors
/// The database did not answer.
pub async fn face_preview(
    app: &Cx,
    account_id: Uuid,
    target: &StartTarget,
    now: DbTime,
) -> Result<Option<FacePreview>, DbError> {
    let Some(spatius) = spatius_config(&app.config) else {
        return Ok(None);
    };
    let face = match target {
        StartTarget::Test { tutor_id } => {
            let trying = Trying::load(&app.db, account_id, tutor_id.as_deref()).await?;
            let Some(tutor) = trying.and_then(|trying| trying.tutor) else {
                return Ok(None);
            };
            if !classroom_open_for(app, account_id, false).await?.0 {
                return Ok(None);
            }
            face_of(Some(&spatius), &tutor, true)
        }
        StartTarget::Seat(seat_id) => {
            let seat = Seat::load(&app.db, seat_id, account_id).await?;
            let Some(seat) = seat.filter(|seat| seat.ready(now)) else {
                return Ok(None);
            };
            let (open, config) = classroom_open_for(app, seat.row.profile_id, false).await?;
            if !open {
                return Ok(None);
            }
            let allowed = face_allowed(&seat, &config, now);
            face_of(Some(&spatius), &seat.tutor, allowed)
        }
    };
    Ok(face.map(|avatar_id| FacePreview {
        avatar_id,
        app_id: spatius.app_id,
        region: spatius.region.to_owned(),
    }))
}

/// Starts making the line a start would say, while the intro is up: Soniox speaks at about the pace of a person. Reads only; the opening
/// of a resumed session is not made. `lines` is the process' [`SessionVoice`], where the start finds it.
pub async fn warm_opening(
    app: &Cx,
    lines: &SessionVoice,
    account_id: Uuid,
    target: &StartTarget,
    now: DbTime,
) {
    let line = match target {
        StartTarget::Test { tutor_id } => {
            test_line(app, account_id, tutor_id.as_deref(), now).await
        }
        StartTarget::Seat(seat_id) => seat_line(app, account_id, seat_id, now).await,
    };
    match line {
        Ok(Some((text, tutor, style))) => {
            let voice = voice_of(app, &tutor).await;
            lines.warm_line(&text, VoiceRef::Tutor(&voice), &style, BoxOpts::default());
        }
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(%error, "[classroom] the opening could not be made ahead");
        }
    }
}

type Line = (String, Tutor, VoiceStyle);

async fn test_line(
    app: &Cx,
    account_id: Uuid,
    tutor_id: Option<&str>,
    now: DbTime,
) -> Result<Option<Line>, DbError> {
    let trying = Trying::load(&app.db, account_id, tutor_id).await?;
    let Some(tutor) = trying.and_then(|trying| trying.tutor) else {
        return Ok(None);
    };
    let live = Owner::Tester(account_id);
    if !classroom_open_for(app, account_id, false).await?.0 || live.practises(&app.db, now).await? {
        return Ok(None);
    }
    // Always B1 here, as in TypeScript. The line is the same at A2, and so is the pace of a slow tutor.
    let level = Level::B1.as_str();
    let opening = opening_of(&first_plan_of(level, &tutor), &tutor.name);
    let style = voice_style(AgeBand::Adult, pace_for(AgeBand::Adult, level, &tutor));
    Ok(Some((opening.text, tutor, style)))
}

async fn seat_line(
    app: &Cx,
    account_id: Uuid,
    seat_id: &str,
    now: DbTime,
) -> Result<Option<Line>, DbError> {
    let seat = Seat::load(&app.db, seat_id, account_id).await?;
    let Some(seat) = seat.filter(|seat| seat.ready(now)) else {
        return Ok(None);
    };
    let live = Owner::Learner(seat.row.learner_id.clone());
    let (open, _) = classroom_open_for(app, seat.row.profile_id, false).await?;
    if !open || live.practises(&app.db, now).await? {
        return Ok(None);
    }
    let band = seat.band(now);
    let style = voice_style(band, seat.pace(band));
    let plans = waiting_plans(&app.db, &seat.row.id).await?;
    let plan = plan_from(pick_plan(&plans), &seat.row.level, &seat.tutor);
    let opening = opening_of(&plan, &seat.tutor.name);
    Ok(Some((opening.text, seat.tutor, style)))
}

async fn voice_of(app: &Cx, tutor: &Tutor) -> crate::voices::TutorVoice {
    let own = tutor.own_voice_id.as_deref();
    tutor_voice(&app.db, &tutor.voice, own, &tutor.teacher_profile_id).await
}

/// Whose session it is. Each has one that is live at most, which the database holds to as well.
#[derive(Clone, Debug)]
enum Owner {
    Learner(String),
    Tester(Uuid),
}

impl Owner {
    /// Both columns of a session, the other one null.
    fn columns(&self) -> (Option<&str>, Option<Uuid>) {
        match self {
            Self::Learner(id) => (Some(id), None),
            Self::Tester(id) => (None, Some(*id)),
        }
    }

    fn lock(&self) -> LockKey {
        LockKey::extended(match self {
            Self::Learner(id) => format!("eno-classroom-learner:{id}"),
            Self::Tester(id) => format!("eno-classroom-tester:{id}"),
        })
    }

    /// Is a session running that has not reached its end?
    async fn practises(&self, db: &Db, now: DbTime) -> Result<bool, DbError> {
        let (learner, tester) = self.columns();
        let live = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT FROM "ClassroomSession"
                              WHERE ("learnerId" = $1 OR "testerId" = $2) AND status = 'live' AND "endsAt" >= $3)"#,
        )
        .bind(learner)
        .bind(tester)
        .bind(now)
        .fetch_one(db)
        .await?;
        Ok(live)
    }

    /// Ends a live session that is past its end, whatever the sweep has not done yet. ⛔ In a transaction of its own: a start that is then
    /// refused must not take it back. The locks in the order of a start. The sweep builds the report.
    async fn end_expired(&self, db: &Db, now: DbTime) -> Result<(), DbError> {
        let (learner, tester) = self.columns();
        let expired: Option<String> = sqlx::query_scalar(
            r#"SELECT id FROM "ClassroomSession"
               WHERE ("learnerId" = $1 OR "testerId" = $2) AND status = 'live' AND "endsAt" < $3 ORDER BY id LIMIT 1"#,
        )
        .bind(learner)
        .bind(tester)
        .bind(now)
        .fetch_optional(db)
        .await?;
        let Some(id) = expired else { return Ok(()) };
        let owner = self.lock();
        db.transaction(move |tx| {
            Box::pin(async move {
                tx.lock(&owner).await?;
                tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
                tx.lock(&session_lock(&id)).await?;
                sqlx::query(
                    r#"UPDATE "ClassroomSession"
                          SET status = 'ended', "endedAt" = (now() AT TIME ZONE 'UTC'), "endReason" = 'time',
                              "usedSeconds" = LEAST(GREATEST(0, EXTRACT(EPOCH FROM ("endsAt" - "startedAt"))::int), "reservedMinutes" * 60),
                              "updatedAt" = (now() AT TIME ZONE 'UTC')
                        WHERE id = $1 AND status = 'live' AND "endsAt" < (now() AT TIME ZONE 'UTC')"#,
                )
                .bind(&id)
                .execute(&mut **tx)
                .await?;
                Ok(())
            })
        })
        .await
    }

    async fn live(&self, tx: &mut Tx<'_>) -> Result<Option<Live>, sqlx::Error> {
        let (learner, tester) = self.columns();
        sqlx::query_as(
            r#"SELECT id, "enrollmentId", "avatarId", mode, "endsAt", "voicePace" FROM "ClassroomSession"
               WHERE ("learnerId" = $1 OR "testerId" = $2) AND status = 'live' ORDER BY id LIMIT 1"#,
        )
        .bind(learner)
        .bind(tester)
        .fetch_optional(&mut **tx)
        .await
    }
}

/// A session that is running.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Live {
    id: String,
    enrollment_id: Option<String>,
    avatar_id: String,
    mode: String,
    ends_at: DbTime,
    voice_pace: Option<String>,
}

#[derive(Default, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct LastTurn {
    reply_text: String,
    support_text: Option<String>,
    expect_text: Option<String>,
    flag: Option<String>,
}

impl Live {
    /// Goes on where the conversation is: the tutor's latest line and the drill it asked for. `None` when there is none yet.
    ///
    /// A session with a face goes on without one when there is none for it any more; never the other way round.
    async fn resume(
        &self,
        tx: &mut Tx<'_>,
        face: Option<&String>,
        now: DbTime,
    ) -> Result<(Mode, Option<LastTurn>), sqlx::Error> {
        let latest: Option<LastTurn> = sqlx::query_as(
            r#"SELECT "replyText", "supportText", "expectText", flag FROM "ClassroomTurn"
               WHERE "sessionId" = $1 AND status = 'ok' ORDER BY seq DESC LIMIT 1"#,
        )
        .bind(&self.id)
        .fetch_optional(&mut **tx)
        .await?;
        let mut mode = Mode::from_db(&self.mode);
        if mode == Mode::Avatar && face.is_none() {
            mode = Mode::Voice;
            sqlx::query(
                r#"UPDATE "ClassroomSession" SET mode = 'voice', "updatedAt" = $2 WHERE id = $1"#,
            )
            .bind(&self.id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
        let flagged = |turn: &LastTurn| turn.flag.as_ref().is_some_and(|flag| !flag.is_empty());
        let last = latest.map(|turn| {
            if flagged(&turn) {
                LastTurn {
                    reply_text: NEUTRAL_RESUME.to_owned(),
                    ..LastTurn::default()
                }
            } else {
                turn
            }
        });
        Ok((mode, last))
    }
}

/// A new session and the line it opens with.
struct New<'a> {
    owner: &'a Owner,
    seat_id: Option<&'a str>,
    avatar_id: &'a str,
    plan: &'a SessionPlan,
    opening: &'a Opening,
    level: &'a str,
    strictness: &'a str,
    band: AgeBand,
    mode: Mode,
    minutes: i32,
    pace: VoicePace,
}

impl New<'_> {
    /// Its id and its end.
    async fn insert(&self, tx: &mut Tx<'_>, now: DbTime) -> Result<(String, DbTime), sqlx::Error> {
        let (id, written) = (cuid(), DbTime::now());
        let ends = now.millis() + i64::from(self.minutes) * MINUTE_MS;
        let ends_at = DbTime::from_millis(ends).unwrap_or(now);
        let (learner, tester) = self.owner.columns();
        // As the plan has it, also when the opening says something else.
        let snapshot = json!({
            "brief": self.plan.brief,
            "focus": self.plan.focus,
            "openingLine": self.plan.opening_line,
            "level": self.level,
            "strictness": self.strictness,
            "band": self.band,
        });
        sqlx::query(
            r#"INSERT INTO "ClassroomSession"
                 (id, "enrollmentId", "avatarId", "learnerId", "testerId", "planId", "planSnapshot", mode, "startedAt", "endsAt",
                  "reservedMinutes", "voicePace", "createdAt", "updatedAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13)"#,
        )
        .bind(&id)
        .bind(self.seat_id)
        .bind(self.avatar_id)
        .bind(learner)
        .bind(tester)
        .bind(&self.plan.plan_id)
        .bind(snapshot)
        .bind(self.mode.as_str())
        .bind(now)
        .bind(ends_at)
        .bind(self.minutes)
        .bind(self.pace.as_str())
        .bind(written)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO "ClassroomTurn" (id, "sessionId", seq, status, "replyText", "expectText", "createdAt", "updatedAt")
               VALUES ($1, $2, 0, 'ok', $3, $4, $5, $5)"#,
        )
        .bind(cuid())
        .bind(&id)
        .bind(&self.opening.text)
        .bind(&self.opening.expect)
        .bind(written)
        .execute(&mut **tx)
        .await?;
        Ok((id, ends_at))
    }
}

/// ⛔ Under the budget's lock, which every start, end and sweep takes: may this session reserve its minutes?
async fn check_budget(
    tx: &mut Tx<'_>,
    teacher_profile_id: &str,
    config: &ClassroomConfig,
    minutes: i32,
) -> Result<(), StartError> {
    let caps = BudgetCaps {
        day_minutes: config.day_minutes,
        month_minutes: config.month_minutes,
        teacher_month_minutes: config.teacher_month_minutes,
    };
    let used = budget_use(tx, teacher_profile_id).await?;
    match budget_refusal(&used, &caps, minutes) {
        None => Ok(()),
        Some(Cap::Teacher) => Err(conflict!("budget_teacher").into()),
        Some(Cap::Day | Cap::Month) => Err(conflict!("budget_classroom").into()),
    }
}

/// A session after its transaction: new, or the one that was running.
struct Running {
    id: String,
    ends_at: DbTime,
    mode: Mode,
    resumed: bool,
    opening: Opening,
    support: Option<String>,
    pace: VoicePace,
    /// Of the tutor it runs with.
    tutor: Tutor,
    face: Option<String>,
}

impl Running {
    /// What the page gets, with the opening line voiced. ⛔ A line without a voice never stops a start.
    async fn shown(
        self,
        app: &Cx,
        lines: &SessionVoice,
        photo_url: Option<String>,
        learner_name: String,
        band: AgeBand,
    ) -> Result<StartedSession, StartError> {
        warm_tutor_brain(open_ai_config(&app.config, &app.fetch));
        let Self { tutor, opening, .. } = self;
        let voice = voice_of(app, &tutor).await;
        let style = voice_style(band, self.pace);
        let audio = lines.speak_line(
            &opening.text,
            VoiceRef::Tutor(&voice),
            &style,
            OPENING_WAIT,
            BoxOpts::default(),
        );
        let audio = audio.await.map_err(|error| {
            let status = error.status;
            tracing::warn!(status, "[classroom] opening line TTS failed");
        });
        let ok = ok_room_ids(&app.db, [tutor.background_id.clone()]).await?;
        let room = room_of(&tutor.traits, tutor.background_id.as_deref(), &ok);
        Ok(StartedSession {
            id: self.id,
            ends_at: self.ends_at,
            mode: self.mode,
            resumed: self.resumed,
            avatar: ShownTutor {
                name: tutor.name,
                photo_url,
                voice: tutor.voice,
                spatius_avatar_id: self.face.filter(|_| self.mode == Mode::Avatar),
                background: room.background,
                background_url: room.background_url,
            },
            learner_name,
            band,
            opening: SpokenOpening {
                text: opening.text,
                audio: audio.ok(),
                expect: opening.expect,
                support: self.support.filter(|text| !text.is_empty()),
            },
            pace: self.pace,
            paces: pace_range(band),
        })
    }
}

fn mode_with(face: Option<&String>) -> Mode {
    if face.is_some() {
        Mode::Avatar
    } else {
        Mode::Voice
    }
}

/// `{ maxWait: 5_000, timeout: 15_000 }`
fn bounds() -> TxOptions {
    TxOptions {
        wait: Duration::from_secs(5),
        ..TxOptions::limit(Duration::from_secs(15))
    }
}

/// ⛔ Soniox alone hears the learner: without it no session is started.
fn check_ears(app: &Cx) -> Result<(), ApiError> {
    let unavailable = ApiError::new(code!("speech_unavailable"), StatusCode::SERVICE_UNAVAILABLE);
    soniox_config(&app.config).map(drop).ok_or(unavailable)
}

const CLOSED: ApiError = ApiError::new(code!("classroom_closed"), StatusCode::FORBIDDEN);
const NO_TUTOR: ApiError = ApiError::new(code!("tutor_not_found"), StatusCode::NOT_FOUND);

/// Starts the learner's session at their seat, or gives back the one that is running there.
///
/// # Errors
/// The refusal the page reads.
pub async fn start_learner_session(
    app: &Cx,
    lines: &SessionVoice,
    seat_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<StartedSession, StartError> {
    let seat = Seat::load(&app.db, seat_id, account_id).await?;
    let seat = seat.ok_or(ApiError::new(
        code!("seat_not_found"),
        StatusCode::NOT_FOUND,
    ))?;
    if seat.row.status != "active" {
        return Err(conflict!("seat_inactive").into());
    }
    if !seat.row.consent.holds() {
        return Err(conflict!("consent_required").into());
    }
    if seat.lacks_assent(now) {
        return Err(conflict!("assent_required").into());
    }
    // A learner follows their teacher. Read anew: a start is where the switch must bite.
    let (open, config) = classroom_open_for(app, seat.row.profile_id, true).await?;
    if !open {
        return Err(CLOSED.into());
    }
    check_ears(app)?;

    let (kind, born) = (seat.kind(), seat.row.birth_year);
    let band = seat.band(now);
    let spatius = spatius_config(&app.config);
    let start = LearnerStart {
        face: face_of(
            spatius.as_ref(),
            &seat.tutor,
            face_allowed(&seat, &config, now),
        ),
        minutes: effective_minutes(seat.row.session_minutes, kind, born, now),
        band,
        pace: seat.pace(band),
        owner: Owner::Learner(seat.row.learner_id.clone()),
        unlimited: dev_unlimited(app),
        config: (*config).clone(),
        now,
        seat,
    };
    let (photo_url, name) = (
        start.seat.row.photo_url.clone(),
        start.seat.row.display_name.clone(),
    );
    start.owner.end_expired(&app.db, now).await?;
    let running = app
        .db
        .transaction_with(bounds(), move |tx| Box::pin(start.run(tx)));
    let running: Running = running.await?;
    running.shown(app, lines, photo_url, name, band).await
}

struct LearnerStart {
    seat: Seat,
    owner: Owner,
    face: Option<String>,
    minutes: i32,
    band: AgeBand,
    pace: VoicePace,
    unlimited: bool,
    config: ClassroomConfig,
    now: DbTime,
}

impl LearnerStart {
    /// ⛔ The order of the locks: the learner's, the budget's, the plan's.
    async fn run(self, tx: &mut Tx<'_>) -> Result<Running, StartError> {
        tx.lock(&self.owner.lock()).await?;
        self.check_seat_again(tx).await?;
        if let Some(live) = self.owner.live(tx).await? {
            return self.resume(tx, live).await;
        }
        self.check_frequency(tx).await?;
        tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
        let teacher = &self.seat.tutor.teacher_profile_id;
        check_budget(tx, teacher, &self.config, self.minutes).await?;

        let seat = &self.seat.row;
        let plans_lock = LockKey::extended(format!("eno-classroom-plan:{}", seat.id));
        tx.lock(&plans_lock).await?;
        let plans = waiting_plans(&mut **tx, &seat.id).await?;
        let picked = pick_plan(&plans);
        let plan = plan_from(picked, &seat.level, &self.seat.tutor);
        if let Some(picked) = picked {
            sqlx::query(
                r#"UPDATE "ClassroomPlan" SET status = 'used', "updatedAt" = $2 WHERE id = $1"#,
            )
            .bind(&picked.id)
            .bind(self.now)
            .execute(&mut **tx)
            .await?;
        }
        let opening = opening_of(&plan, &self.seat.tutor.name);
        let mode = mode_with(self.face.as_ref());
        let new = New {
            owner: &self.owner,
            seat_id: Some(&seat.id),
            avatar_id: &seat.avatar_id,
            plan: &plan,
            opening: &opening,
            level: &seat.level,
            strictness: &seat.strictness,
            band: self.band,
            mode,
            minutes: self.minutes,
            pace: self.pace,
        };
        let (id, ends_at) = new.insert(tx, self.now).await?;
        Ok(Running {
            id,
            ends_at,
            mode,
            resumed: false,
            opening,
            support: None,
            pace: self.pace,
            tutor: self.seat.tutor,
            face: self.face,
        })
    }

    /// ⛔ Under the lock: a consent withdrawn or a seat taken away since the first look stops the start.
    async fn check_seat_again(&self, tx: &mut Tx<'_>) -> Result<(), StartError> {
        #[derive(sqlx::FromRow)]
        struct Again {
            status: String,
            #[sqlx(flatten)]
            consent: Consent,
        }
        let again: Option<Again> = sqlx::query_as(
            r#"SELECT e.status, l."withdrawnAt", l."practiceConsentVersion", l."teacherViewConsentVersion"
               FROM "ClassroomEnrollment" e JOIN "ClassroomLearner" l ON l.id = e."learnerId"
               WHERE e.id = $1 AND l.id = $2"#,
        )
        .bind(&self.seat.row.id)
        .bind(&self.seat.row.learner_id)
        .fetch_optional(&mut **tx)
        .await?;
        let again = again
            .filter(|again| again.status == "active")
            .ok_or(conflict!("seat_inactive"))?;
        if !again.consent.holds() {
            return Err(conflict!("consent_required").into());
        }
        Ok(())
    }

    /// Only of this seat: with another teacher the learner has to end the session there first.
    async fn resume(self, tx: &mut Tx<'_>, live: Live) -> Result<Running, StartError> {
        if live.enrollment_id.as_ref() != Some(&self.seat.row.id) {
            return Err(conflict!("session_live").into());
        }
        let (mode, last) = live.resume(tx, self.face.as_ref(), self.now).await?;
        let last = last.unwrap_or_default();
        Ok(Running {
            pace: clamp_pace(live.voice_pace.as_deref(), self.band, self.pace),
            id: live.id,
            ends_at: live.ends_at,
            mode,
            resumed: true,
            opening: Opening {
                text: last.reply_text,
                expect: last.expect_text,
            },
            support: last.support_text,
            tutor: self.seat.tutor,
            face: self.face,
        })
    }

    /// A session the learner never spoke in counts only as a start: a microphone that was refused is no practice.
    async fn check_frequency(&self, tx: &mut Tx<'_>) -> Result<(), StartError> {
        let (week, today, starts): (i64, i64, i64) = sqlx::query_as(
            r#"SELECT count(*) FILTER (WHERE "turnCount" > 0 AND "startedAt" >= $2),
                      count(*) FILTER (WHERE "turnCount" > 0 AND "startedAt" >= $3),
                      count(*) FILTER (WHERE "startedAt" >= $3)
               FROM "ClassroomSession" WHERE "enrollmentId" = $1 AND "startedAt" >= $2"#,
        )
        .bind(&self.seat.row.id)
        .bind(ict_week_start(self.now))
        .bind(ict_day_start(self.now))
        .fetch_one(&mut **tx)
        .await?;
        let per_week = self.seat.row.sessions_per_week;
        match frequency_refusal(week, today, per_week, starts) {
            Some(refusal) if !self.unlimited => Err(StartError::NextAt(NextAtRefusal {
                code: refusal.into(),
                next_at: next_practice_at(refusal, self.now),
            })),
            _ => Ok(()),
        }
    }
}

/// Starts a teacher's try of one of their tutors, the oldest when none is named: no seat and no learner. A try that is running is given
/// back with the tutor it runs with.
///
/// # Errors
/// The refusal the page reads.
pub async fn start_teacher_test(
    app: &Cx,
    lines: &SessionVoice,
    account_id: Uuid,
    tutor_id: Option<&str>,
    now: DbTime,
) -> Result<StartedSession, StartError> {
    let trying = Trying::load(&app.db, account_id, tutor_id).await?;
    let trying = trying.ok_or(ApiError::new(
        code!("teacher_profile_required"),
        StatusCode::FORBIDDEN,
    ))?;
    let asked = trying.tutor.ok_or(if tutor_id.is_some() {
        NO_TUTOR
    } else {
        conflict!("avatar_required")
    })?;
    let (open, config) = classroom_open_for(app, account_id, true).await?;
    if !open {
        return Err(CLOSED.into());
    }
    check_ears(app)?;
    // A check that fails reads as not of the team.
    let staff = is_staff_profile(app, account_id).await.unwrap_or(false);
    let unlimited = dev_unlimited(app);
    let start = TestStart {
        minutes: if unlimited {
            DEV_TEST_MINUTES
        } else if staff {
            STAFF_TEST_MINUTES
        } else {
            LIMITS.teacher_test_minutes as i32
        },
        counted: !unlimited && !staff,
        named: tutor_id.is_some(),
        teacher_id: trying.teacher_id,
        spatius: spatius_config(&app.config),
        owner: Owner::Tester(account_id),
        config: (*config).clone(),
        now,
        asked,
    };
    start.owner.end_expired(&app.db, now).await?;
    let running = app
        .db
        .transaction_with(bounds(), move |tx| Box::pin(start.run(tx)));
    let running: Running = running.await?;
    running
        .shown(app, lines, trying.photo_url, String::new(), AgeBand::Adult)
        .await
}

struct TestStart {
    asked: Tutor,
    /// Did the teacher name the tutor?
    named: bool,
    teacher_id: String,
    owner: Owner,
    spatius: Option<SpatiusConfig>,
    minutes: i32,
    /// Does the limit of a day hold?
    counted: bool,
    config: ClassroomConfig,
    now: DbTime,
}

impl TestStart {
    async fn run(self, tx: &mut Tx<'_>) -> Result<Running, StartError> {
        tx.lock(&self.owner.lock()).await?;
        let level = test_level(&self.asked).as_str();
        let plan = first_plan_of(level, &self.asked);
        if let Some(live) = self.owner.live(tx).await? {
            return self.resume(tx, live, &plan).await;
        }
        let tests: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM "ClassroomSession" WHERE "testerId" = $1 AND "startedAt" >= $2"#,
        )
        .bind(self.owner.columns().1)
        .bind(ict_day_start(self.now))
        .fetch_one(&mut **tx)
        .await?;
        if self.counted && tests >= LIMITS.teacher_tests_per_day {
            return Err(StartError::NextAt(NextAtRefusal {
                code: NextAtCode::TestLimit,
                next_at: next_practice_at(StartRefusal::DayLimit, self.now),
            }));
        }
        tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
        // ⛔ Read again under the lock that archiving takes too: an archived tutor is named only to reload its try.
        let archived: Option<Option<DbTime>> =
            sqlx::query_scalar(r#"SELECT "archivedAt" FROM "ClassroomAvatar" WHERE id = $1"#)
                .bind(&self.asked.id)
                .fetch_optional(&mut **tx)
                .await?;
        if archived != Some(None) {
            return Err(NO_TUTOR.into());
        }
        check_budget(tx, &self.teacher_id, &self.config, self.minutes).await?;
        let opening = opening_of(&plan, &self.asked.name);
        let face = face_of(self.spatius.as_ref(), &self.asked, true);
        let (mode, pace) = (mode_with(face.as_ref()), test_pace(&self.asked));
        let new = New {
            owner: &self.owner,
            seat_id: None,
            avatar_id: &self.asked.id,
            plan: &plan,
            opening: &opening,
            level,
            strictness: Strictness::Balanced.as_str(),
            band: AgeBand::Adult,
            mode,
            minutes: self.minutes,
            pace,
        };
        let (id, ends_at) = new.insert(tx, self.now).await?;
        Ok(Running {
            id,
            ends_at,
            mode,
            resumed: false,
            opening,
            support: None,
            pace,
            tutor: self.asked,
            face,
        })
    }

    /// ⛔ Refused when another tutor was named than the one it runs with: the page that asks shows that one's name and face.
    async fn resume(
        self,
        tx: &mut Tx<'_>,
        live: Live,
        plan: &SessionPlan,
    ) -> Result<Running, StartError> {
        let tutor = if live.avatar_id == self.asked.id {
            self.asked
        } else if self.named {
            return Err(conflict!("session_live").into());
        } else {
            let tutor = tutor_by_id(&mut **tx, &live.avatar_id, None).await?;
            tutor.ok_or(sqlx::Error::RowNotFound)?
        };
        let face = face_of(self.spatius.as_ref(), &tutor, true);
        let (mode, last) = live.resume(tx, face.as_ref(), self.now).await?;
        // Without a turn: the line of the tutor asked for, in the name of the one it runs with.
        let last = last.unwrap_or_else(|| LastTurn {
            reply_text: opening_of(plan, &tutor.name).text,
            ..LastTurn::default()
        });
        let pace = live.voice_pace.as_deref();
        Ok(Running {
            pace: clamp_pace(pace, AgeBand::Adult, test_pace(&tutor)),
            id: live.id,
            ends_at: live.ends_at,
            mode,
            resumed: true,
            opening: Opening {
                text: last.reply_text,
                expect: last.expect_text,
            },
            support: last.support_text,
            tutor,
            face,
        })
    }
}

#[cfg(test)]
#[path = "session_start_tests.rs"]
mod tests;
