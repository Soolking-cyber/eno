//! `src/lib/classroom/session-turn.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.
//!
//! One turn: the caller and the seat are checked, the turn is reserved under the session's lock, the tutor's answer is streamed sentence by
//! sentence with its voice, and the turn is saved, also when the page has left. The words are those Soniox wrote down while the learner
//! spoke; a clip comes beside them only for a sentence to repeat, which Azure scores after the answer.
//!
//! ⛔ The clip is never stored, and neither it nor a word of anybody is ever logged.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::http::StatusCode;
use eno_ai::{claude_first::AiEnv, gemini::GeminiClients};
use eno_base::log::ErrorInfo;
#[cfg(not(test))]
use eno_base::log::{log_error, log_warn};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid, sqlx};
use eno_guard::{ApiError, ErrorCode, code};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use js_compat::{number, text};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgQueryResult;
use tokio::time::{sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use uuid::Uuid;

use crate::azure_speech::{PronResult, SpeechConfig, assess, speech_config};
use crate::config::classroom_open_for;
use crate::constants::{LIMITS, Strictness};
use crate::focus::working_on_lines;
use crate::limits::AgeBand;
use crate::llm_openai::open_ai_config;
use crate::notices::{TEACHER_VIEW_NOTICE_VERSION, practice_consent_current};
use crate::own_voice::tutor_voice;
use crate::pace::{VoicePace, clamp_pace, default_pace, pace_options, step_pace, voice_style};
use crate::persona::parse_traits;
use crate::plans::parse_focus;
use crate::quiet_error::quiet_error;
use crate::safety::{alert_safety_team, safety_reply, safety_support};
use crate::session_voice::{BoxOpts, SessionVoice, StyleFn, VoiceRef};
use crate::turn_stream::{
    Answer, SavedReply, Speaker, StreamTurnArgs, TurnStream, replay_turn, stream_turn,
};
use crate::tutor_ai::{
    BrainError, HeardAs, HistoryLine, TutorContext, TutorEvent, Who, tutor_turn_stream,
};
use crate::voices::TutorVoice;
use crate::wav::{SAMPLE_RATE, parse_wav};
#[cfg(test)]
use tests::{log_error, log_warn};

/// A turn this long in the making blocks the next one; an older one was lost. ⛔ The sweep gives a turn up at the same age: there is no time
/// in which a stuck turn neither blocks nor is given up.
pub const BUSY_MS: i64 = 120_000;

/// In UTF-16 units: 45 seconds of speech are about 700.
pub const LIVE_TEXT_MAX: usize = 1_000;

/// For one reply, every brain that is asked included.
pub const TUTOR_BUDGET: Duration = Duration::from_secs(30);

/// In UTF-16 units, as the column allows.
const SUPPORT_MAX: usize = 600;

/// How long taking back a drill may hold the end of the answer.
const DROP_DRILL: Duration = Duration::from_secs(3);

/// The longest that work after the answer waits for the answer's end, and then the longest it takes: Azure alone has 15 seconds.
const AFTER_WAIT: Duration = Duration::from_secs(120);
const AFTER_WORK: Duration = Duration::from_secs(60);

/// A turn the page heard live.
#[derive(Clone)]
pub struct LiveHeard {
    pub text: String,
    /// How long the learner spoke.
    pub ms: f64,
    /// A tap on the pace buttons, sent once with the turn after it.
    pub pace: Option<VoicePace>,
}

/// Not what the learner said.
impl std::fmt::Debug for LiveHeard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("LiveHeard");
        shown.field("ms", &self.ms).field("pace", &self.pace);
        shown.finish_non_exhaustive()
    }
}

pub enum TurnResult {
    /// Nothing was said.
    Silence,
    Answer(TurnStream),
}

type Brain = Box<
    dyn FnOnce(
            TutorContext,
            CancellationToken,
        ) -> BoxStream<'static, Result<TutorEvent, BrainError>>
        + Send,
>;

/// The services a turn asks, which a test replaces.
trait Outside: Clone + Send + Sync + 'static {
    /// None when no brain is set up.
    fn brain(&self) -> Option<Brain>;
    fn speaker(&self, voice: &TutorVoice, style: StyleFn) -> Option<Arc<dyn Speaker>>;
    fn scorer(&self) -> Option<SpeechConfig>;
    /// An error is the status the log names.
    fn score(
        &self,
        cfg: SpeechConfig,
        clip: Bytes,
        reference: String,
    ) -> BoxFuture<'static, Result<PronResult, Option<u16>>>;
    /// Never fails.
    fn alert(&self, session_id: String) -> BoxFuture<'static, ()>;
}

/// One for the process: each has its own login at Google.
static CLIENTS: OnceLock<GeminiClients> = OnceLock::new();

#[derive(Clone)]
struct Real {
    cx: Cx,
    voices: SessionVoice,
}

impl Outside for Real {
    fn brain(&self) -> Option<Brain> {
        let config = &self.cx.config;
        let clients = CLIENTS.get_or_init(|| GeminiClients::new(AiEnv::new(config.clone())));
        let ai = clients.get_gemini_vertex().cloned();
        let open_ai = open_ai_config(config, &self.cx.fetch);
        if ai.is_none() && open_ai.is_none() {
            return None;
        }
        Some(Box::new(move |context, cancel| {
            tutor_turn_stream(open_ai, ai, context, cancel)
        }))
    }

    fn speaker(&self, voice: &TutorVoice, style: StyleFn) -> Option<Arc<dyn Speaker>> {
        let voice = VoiceRef::Tutor(voice);
        self.voices.speaker_for(voice, style, BoxOpts::default())
    }

    fn scorer(&self) -> Option<SpeechConfig> {
        speech_config(&|name| self.cx.config.get(name).map(str::to_owned))
    }

    fn score(
        &self,
        cfg: SpeechConfig,
        clip: Bytes,
        reference: String,
    ) -> BoxFuture<'static, Result<PronResult, Option<u16>>> {
        let http = self.cx.fetch.clone();
        Box::pin(async move {
            let scored = assess(&http, &cfg, clip, &reference, true).await;
            scored.map_err(|error| error.status())
        })
    }

    fn alert(&self, session_id: String) -> BoxFuture<'static, ()> {
        let cx = self.cx.clone();
        Box::pin(async move { alert_safety_team(&cx, &session_id).await })
    }
}

/// Why a step stopped.
enum Stop {
    Refused(ApiError),
    Db(DbError),
}

impl From<ApiError> for Stop {
    fn from(error: ApiError) -> Self {
        Self::Refused(error)
    }
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<Stop> for ApiError {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Refused(error) => error,
            Stop::Db(error) => Error::from(error).into(),
        }
    }
}

impl Stop {
    /// What the log names.
    fn status(&self) -> Option<u16> {
        match self {
            Self::Refused(error) => Some(error.status.as_u16()),
            Self::Db(_) => None,
        }
    }
}

const fn conflict(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::CONFLICT)
}

const fn no_tutor() -> ApiError {
    let code = code!("tutor_unavailable");
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE)
}

fn warn_status(message: &str, status: Option<u16>) {
    log_warn(message, one("status", json!(status)));
}

fn one(name: &str, value: Value) -> Map<String, Value> {
    Map::from_iter([(name.to_owned(), value)])
}

/// The write may have carried a learner's words: only the kind of the error and its code are logged.
fn log_quiet(error: &DbError, op: &str) {
    let info = ErrorInfo {
        name: Some("DbError".into()),
        message: quiet_error("DbError", error.sqlstate().as_deref()),
        stack: None,
    };
    log_error(info, one("op", json!(op)));
}

/// An update of a row that must be there.
fn one_row(done: &PgQueryResult) -> Result<(), DbError> {
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

/// The session as it is when the turn comes in, with its seat, its learner and its tutor.
#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Session {
    id: String,
    status: String,
    ends_at: DbTime,
    tester_id: Option<Uuid>,
    learner_id: Option<String>,
    plan_snapshot: Value,
    voice_pace: Option<String>,
    owner_id: Option<Uuid>,
    withdrawn_at: Option<DbTime>,
    /// None: a teacher tries a tutor.
    seat_status: Option<String>,
    seat_learner_id: Option<String>,
    focus_note: Option<String>,
    focus_items: Option<Value>,
    name: String,
    persona: String,
    voice: String,
    own_voice_id: Option<String>,
    teacher_profile_id: String,
    traits: Value,
    teacher_account_id: Uuid,
}

/// The age band of a session's plan. Anything else is an adult.
pub(crate) fn band_of(plan_snapshot: &Value) -> AgeBand {
    match plan_snapshot.get("band").and_then(Value::as_str) {
        Some("child-young") => AgeBand::ChildYoung,
        Some("child") => AgeBand::Child,
        Some("teen") => AgeBand::Teen,
        _ => AgeBand::Adult,
    }
}

impl Session {
    fn level(&self) -> &str {
        let level = self.plan_snapshot.get("level").and_then(Value::as_str);
        level.unwrap_or("B1")
    }

    fn band(&self) -> AgeBand {
        band_of(&self.plan_snapshot)
    }

    fn strictness(&self) -> Strictness {
        let word = self.plan_snapshot.get("strictness").and_then(Value::as_str);
        word.and_then(Strictness::of)
            .unwrap_or(Strictness::Balanced)
    }

    /// The pace now, inside the learner's range. A session from before the paces starts at its default.
    fn pace(&self) -> VoicePace {
        let teacher = parse_traits(&self.traits).pace.as_str();
        let usual = default_pace(self.band(), self.level(), Some(teacher));
        clamp_pace(self.voice_pace.as_deref(), self.band(), usual)
    }

    /// Whole seconds until the session's end.
    fn seconds_left(&self, now: DbTime) -> i64 {
        number::round(self.exact_seconds_left(now)) as i64
    }

    fn exact_seconds_left(&self, now: DbTime) -> f64 {
        (self.ends_at.millis() - now.millis()).max(0) as f64 / 1000.0
    }

    async fn tutor_voice(&self, db: &Db) -> TutorVoice {
        let own = self.own_voice_id.as_deref();
        tutor_voice(db, &self.voice, own, &self.teacher_profile_id).await
    }
}

fn is_over(status: &str, ends_at: DbTime, now: DbTime) -> bool {
    status != "live" || now.millis() > ends_at.millis() + LIMITS.deadline_grace_seconds * 1000
}

/// The session this caller may speak in: their learner's or their own test, live, and not past its end.
async fn session_of_caller(
    cx: &Cx,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<Session, Stop> {
    let session: Option<Session> = sqlx::query_as(
        r#"SELECT s.id, s.status, s."endsAt", s."testerId", s."learnerId", s."planSnapshot", s."voicePace",
                  l."ownerId", l."withdrawnAt",
                  e.status AS "seatStatus", e."learnerId" AS "seatLearnerId", e."focusNote", e."focusItems",
                  a.name, a.persona, a.voice, a."ownVoiceId", a."teacherProfileId", a.traits,
                  t."profileId" AS "teacherAccountId"
           FROM "ClassroomSession" s
           JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
           JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
           LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
           LEFT JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId"
           WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(&cx.db)
    .await?;
    // The session's own learner says whose it is, not the one who holds the seat now.
    let mine = |s: &Session| s.tester_id == Some(account_id) || s.owner_id == Some(account_id);
    let unknown = ApiError::new(code!("session_not_found"), StatusCode::NOT_FOUND);
    let s = session.filter(mine).ok_or(unknown)?;
    // The notes of a seat are for its learner alone.
    if s.seat_status.is_some() && s.seat_learner_id != s.learner_id {
        return Err(conflict(code!("seat_inactive")).into());
    }
    if is_over(&s.status, s.ends_at, now) {
        return Err(conflict(code!("session_over")).into());
    }
    if let Some(seat) = &s.seat_status
        && (seat != "active" || s.withdrawn_at.is_some())
    {
        return Err(conflict(code!("seat_inactive")).into());
    }
    // ⛔ Read again at every turn: switched off, a live session stops paying the services at its next turn.
    if !classroom_open_for(cx, s.teacher_account_id, true).await?.0 {
        return Err(ApiError::new(code!("classroom_closed"), StatusCode::FORBIDDEN).into());
    }
    Ok(s)
}

/// A turn with this id that is already there.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Earlier {
    id: String,
    seq: i32,
    status: String,
    learner_text: Option<String>,
    reply_text: String,
    support_text: Option<String>,
    hint: String,
    hint_vi: String,
    expect_text: Option<String>,
    heard_as: Value,
    flag: Option<String>,
}

enum Reserved {
    Earlier(Box<Earlier>),
    New { id: String, seq: i32 },
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Again {
    status: String,
    ends_at: DbTime,
    learner_id: Option<String>,
    /// None: no learner.
    owner_id: Option<Uuid>,
    withdrawn_at: Option<DbTime>,
    practice_consent_version: Option<String>,
    teacher_view_consent_version: Option<String>,
    seat_status: Option<String>,
    seat_learner_id: Option<String>,
}

struct Wish {
    session_id: String,
    client_turn_id: String,
    learner_ms: i32,
    tapped: Option<VoicePace>,
    now: DbTime,
}

/// The turn's row, its number and the count of turns, under the lock that the session's end takes too. The slow calls come after the
/// commit, so turns sent side by side can never pass the cap.
async fn reserve(tx: &mut Tx<'_>, wish: Wish) -> Result<Reserved, Stop> {
    let id = &wish.session_id;
    let key = format!("eno-classroom-session:{id}");
    tx.lock(&LockKey::extended(key)).await?;
    // ⛔ Everything that may have changed since the first look, before any sound or word leaves.
    let again: Option<Again> = sqlx::query_as(
        r#"SELECT s.status, s."endsAt", s."learnerId", l."ownerId", l."withdrawnAt", l."practiceConsentVersion",
                  l."teacherViewConsentVersion", e.status AS "seatStatus", e."learnerId" AS "seatLearnerId"
           FROM "ClassroomSession" s
           LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
           LEFT JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId"
           WHERE s.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let again = again.filter(|s| !is_over(&s.status, s.ends_at, wish.now));
    let again = again.ok_or(conflict(code!("session_over")))?;
    if let Some(seat) = &again.seat_status
        && (seat != "active"
            || again.seat_learner_id != again.learner_id
            || again.withdrawn_at.is_some())
    {
        return Err(conflict(code!("seat_inactive")).into());
    }
    let agreed = practice_consent_current(again.practice_consent_version.as_deref())
        && again.teacher_view_consent_version.as_deref() == Some(TEACHER_VIEW_NOTICE_VERSION);
    if again.owner_id.is_some() && !agreed {
        return Err(conflict(code!("consent_required")).into());
    }
    // ⛔ A failed id is final, too: the page sends every upload under a new one.
    let earlier: Option<Earlier> = sqlx::query_as(
        r#"SELECT id, seq, status, "learnerText", "replyText", "supportText", hint, "hintVi", "expectText", "heardAs", flag
           FROM "ClassroomTurn" WHERE "sessionId" = $1 AND "clientTurnId" = $2"#,
    )
    .bind(id)
    .bind(&wish.client_turn_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(earlier) = earlier {
        return Ok(Reserved::Earlier(Box::new(earlier)));
    }
    // ⛔ One reply at a time: a second one would answer the same old conversation, and be paid for twice.
    let since = DbTime::from_millis(wish.now.millis() - BUSY_MS);
    let busy: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ClassroomTurn"
                          WHERE "sessionId" = $1 AND status = 'processing' AND "updatedAt" > $2) AS busy"#,
    )
    .bind(id)
    .bind(since)
    .fetch_one(&mut **tx)
    .await?;
    if busy {
        return Err(conflict(code!("turn_in_progress")).into());
    }
    let last: Option<i32> = sqlx::query_scalar(
        r#"SELECT max(seq) AS last FROM "ClassroomTurn" WHERE "sessionId" = $1"#,
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    let seq = last.unwrap_or(0) + 1;
    if i64::from(seq) > LIMITS.turns_per_session {
        return Err(conflict(code!("turn_cap")).into());
    }
    // ⛔ A tap is saved when its turn is taken, whatever becomes of the reply: the page sends it once and lets it go.
    if let Some(pace) = wish.tapped {
        keep_pace(tx, id, again.learner_id.as_deref(), pace).await?;
    }
    let turn_id = cuid();
    let now = DbTime::now();
    sqlx::query(
        r#"INSERT INTO "ClassroomTurn" (id, "sessionId", seq, "clientTurnId", status, "learnerMs", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, 'processing', $5, $6, $6)"#,
    )
    .bind(&turn_id)
    .bind(id)
    .bind(seq)
    .bind(&wish.client_turn_id)
    .bind(wish.learner_ms)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(Reserved::New { id: turn_id, seq })
}

/// On the session, and as the learner's own choice for the sessions to come.
async fn keep_pace(
    tx: &mut Tx<'_>,
    session_id: &str,
    learner_id: Option<&str>,
    pace: VoicePace,
) -> Result<(), Stop> {
    let kept = sqlx::query(
        r#"UPDATE "ClassroomSession" SET "voicePace" = $2, "updatedAt" = $3 WHERE id = $1"#,
    )
    .bind(session_id)
    .bind(pace.as_str())
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    one_row(&kept)?;
    if let Some(learner) = learner_id {
        let kept = sqlx::query(
            r#"UPDATE "ClassroomLearner" SET "voicePace" = $2, "updatedAt" = $3 WHERE id = $1"#,
        )
        .bind(learner)
        .bind(pace.as_str())
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        one_row(&kept)?;
    }
    Ok(())
}

/// What the page asks, once its form is right.
struct Asked {
    session_id: String,
    account_id: Uuid,
    client_turn_id: String,
    /// The sentence said again, to be scored.
    clip: Option<Bytes>,
    learner_ms: i32,
    live: LiveHeard,
    now: DbTime,
}

/// One turn of a learner, or of a teacher who tries a tutor. `voices`: the lines the process keeps.
///
/// ⛔ Run it inside `run_to_end`: dropped half way, the reserved turn would block the learner for two minutes. The lines must be read or
/// stopped; the turn is saved in either case.
///
/// # Errors
/// A refusal that is known before the answer begins. After that it is a line.
#[expect(
    clippy::too_many_arguments,
    reason = "one caller, which has them one by one"
)]
pub async fn process_turn(
    app: &Cx,
    voices: &SessionVoice,
    session_id: String,
    account_id: Uuid,
    client_turn_id: String,
    wav: Option<Bytes>,
    now: DbTime,
    live: Option<LiveHeard>,
) -> Result<TurnResult, ApiError> {
    let outside = Real {
        cx: app.clone(),
        voices: voices.clone(),
    };
    let asked = checked(session_id, account_id, client_turn_id, wav, now, live)?;
    Ok(turn(app, outside, asked).await?)
}

fn checked(
    session_id: String,
    account_id: Uuid,
    client_turn_id: String,
    wav: Option<Bytes>,
    now: DbTime,
    live: Option<LiveHeard>,
) -> Result<Asked, ApiError> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    if !(8..=64).contains(&client_turn_id.len()) || !client_turn_id.bytes().all(plain) {
        return Err(ApiError::bad_request());
    }
    // ⛔ Only Soniox hears: a clip without the words is refused.
    let live = live.ok_or(ApiError::new(
        code!("speech_unavailable"),
        StatusCode::SERVICE_UNAVAILABLE,
    ))?;
    let mut learner_ms =
        number::round(live.ms).clamp(0.0, (LIMITS.turn_seconds * 1000) as f64) as i32;
    let mut clip = None;
    if let Some(wav) = wav {
        let refused = ApiError::new(code!("audio_invalid"), StatusCode::BAD_REQUEST);
        let ms = parse_wav(&wav, SAMPLE_RATE).ok_or(refused)?.ms;
        if i64::from(ms) > LIMITS.clip_seconds * 1000 {
            let message =
                "[classroom] drill clip too long — the words count, the clip is not scored";
            log_warn(message, one("ms", json!(ms)));
        } else {
            learner_ms = i32::try_from(ms).unwrap_or(i32::MAX);
            clip = Some(wav);
        }
    }
    Ok(Asked {
        session_id,
        account_id,
        client_turn_id,
        clip,
        learner_ms,
        live,
        now,
    })
}

async fn turn(cx: &Cx, outside: impl Outside, asked: Asked) -> Result<TurnResult, Stop> {
    let Asked { now, live, .. } = asked;
    let session = session_of_caller(cx, &asked.session_id, asked.account_id, now).await?;
    // The words decide: the clip may be quiet where Soniox heard some.
    let words = text::trim(&live.text);
    if words.is_empty() {
        return Ok(TurnResult::Silence);
    }
    // ⛔ Inside this learner's range, which the server knows and the page does not decide.
    let tapped = live
        .pace
        .map(|pace| clamp_pace(Some(pace.as_str()), session.band(), session.pace()));
    let wish = Wish {
        session_id: asked.session_id,
        client_turn_id: asked.client_turn_id,
        learner_ms: asked.learner_ms,
        tapped,
        now,
    };
    let reserved = cx.db.transaction(move |tx| Box::pin(reserve(tx, wish)));
    let (turn_id, seq) = match reserved.await? {
        Reserved::Earlier(earlier) => {
            return again(&cx.db, &outside, &session, *earlier, now).await;
        }
        Reserved::New { id, seq } => (id, seq),
    };
    let turn = Turn {
        db: cx.db.clone(),
        outside,
        id: turn_id,
        seq,
        words: text::utf16_truncate(words, LIVE_TEXT_MAX),
        learner_ms: asked.learner_ms,
        clip: asked.clip,
        first_pace: tapped.unwrap_or(session.pace()),
        session,
    };
    Ok(TurnResult::Answer(turn.answer(now).await?))
}

/// The same upload once more: the same answer, voiced only when it is the session's latest, so that a page in a loop costs no speech.
async fn again(
    db: &Db,
    outside: &impl Outside,
    session: &Session,
    turn: Earlier,
    now: DbTime,
) -> Result<TurnResult, Stop> {
    let some = |text: Option<String>| text.filter(|text| !text.is_empty());
    let (id, status) = (turn.id, turn.status);
    let learner_text = match some(turn.learner_text) {
        Some(text) if status == "ok" => text,
        _ if status == "processing" => return Err(conflict(code!("turn_in_progress")).into()),
        _ => return Err(no_tutor().into()),
    };
    let band = session.band();
    // ⛔ A flagged turn gives nothing back, neither words nor hints: only our own safe line, without a voice.
    if some(turn.flag).is_some() {
        let saved = SavedReply {
            seq: turn.seq,
            learner_text: String::new(),
            reply: safety_reply(band).to_owned(),
            support: safety_support(band, session.level()).map(str::to_owned),
            hint: String::new(),
            hint_vi: String::new(),
            expect: None,
            heard_as: Vec::new(),
            seconds_left: session.seconds_left(DbTime::now()),
            pace: None,
        };
        return Ok(TurnResult::Answer(replay_turn(saved, None)));
    }
    let latest: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomTurn" WHERE "sessionId" = $1 AND status = 'ok' ORDER BY seq DESC LIMIT 1"#,
    )
    .bind(&session.id)
    .fetch_optional(db)
    .await?;
    let pace = session.pace();
    let speaker = if latest == Some(id) {
        let voice = session.tutor_voice(db).await;
        outside.speaker(&voice, Arc::new(move || voice_style(band, pace)))
    } else {
        None
    };
    let saved = SavedReply {
        seq: turn.seq,
        learner_text,
        reply: turn.reply_text,
        support: some(turn.support_text),
        hint: turn.hint,
        hint_vi: turn.hint_vi,
        expect: turn.expect_text,
        heard_as: heard_as(&turn.heard_as),
        seconds_left: session.seconds_left(now),
        pace: Some(pace),
    };
    Ok(TurnResult::Answer(replay_turn(saved, speaker)))
}

/// What is stored. An entry of another shape, which nothing here writes, is left out.
fn heard_as(stored: &Value) -> Vec<HeardAs> {
    let pair = |entry: &Value| {
        let word = |name| entry.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(HeardAs {
            heard: word("heard")?,
            meant: word("meant")?,
        })
    };
    stored
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(pair)
        .collect()
}

/// An answered turn before this one.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Before {
    learner_text: Option<String>,
    reply_text: String,
    support_text: Option<String>,
    expect_text: Option<String>,
    flag: Option<String>,
}

/// The conversation as the tutor remembers it. ⛔ Without the flagged turns: a later reply could repeat the disclosure where the family
/// reads it.
fn history_of(before: &[Before]) -> Vec<HistoryLine> {
    let unflagged = before
        .iter()
        .filter(|turn| turn.flag.as_ref().is_none_or(String::is_empty));
    let mut lines = Vec::new();
    for turn in unflagged {
        if let Some(text) = turn.learner_text.clone().filter(|text| !text.is_empty()) {
            lines.push(HistoryLine {
                who: Who::Learner,
                text,
                support: None,
            });
        }
        lines.push(HistoryLine {
            who: Who::Avatar,
            text: turn.reply_text.clone(),
            support: turn.support_text.clone().filter(|text| !text.is_empty()),
        });
    }
    lines
}

/// The voice's pace while the reply is made.
#[derive(Clone, Copy)]
struct PaceNow {
    pace: VoicePace,
    /// The learner asked for another one. It stays true when a later change goes back.
    moved: bool,
}

/// How the sentence that this turn repeats is scored.
type Scored = Option<(SpeechConfig, String)>;

/// A reserved turn.
#[derive(Clone)]
struct Turn<O> {
    db: Db,
    outside: O,
    session: Session,
    id: String,
    seq: i32,
    words: String,
    learner_ms: i32,
    clip: Option<Bytes>,
    /// What a spoken "slower" steps from: a tap on this turn, else the session's.
    first_pace: VoicePace,
}

impl<O: Outside> Turn<O> {
    async fn answer(self, now: DbTime) -> Result<TurnStream, Stop> {
        let before = match self.before().await {
            Ok(before) => before,
            Err(error) => {
                self.give_back(Some(Stop::from(error).status())).await;
                return Err(no_tutor().into());
            }
        };
        let Some(brain) = self.outside.brain() else {
            self.give_back(None).await;
            return Err(no_tutor().into());
        };
        // When the page leaves, the brain ends too; what was said by then is saved.
        let stop_brain = CancellationToken::new();
        let (cancel, running) = within_budget(&stop_brain);
        let events = brain(self.context(&before, now), cancel);
        let events = events.map(move |event| {
            let _ = &running;
            event
        });

        // The sentence the last reply asked for. ⛔ Free talk is never scored: every turn would go to Azure to be compared with a guess of
        // the words.
        let asked = before.last().and_then(|turn| turn.expect_text.clone());
        let asked = asked.filter(|sentence| !sentence.is_empty());
        let scored: Scored = asked.and_then(|sentence| Some((self.outside.scorer()?, sentence)));

        let band = self.session.band();
        let pace = Arc::new(Mutex::new(PaceNow {
            pace: self.first_pace,
            moved: false,
        }));
        let (heard_pace, saved_pace, spoken_pace) = (pace.clone(), pace.clone(), pace);
        let voice = self.session.tutor_voice(&self.db).await;
        // Read for every sentence: the "Sure, I'll slow down" is already slower.
        let style = Arc::new(move || voice_style(band, read(&spoken_pace).pace));
        let (saver, giver, dropper) = (self.clone(), self.clone(), self.clone());
        let over = CancellationToken::new();
        let answered = over.clone();
        let stream = stream_turn(StreamTurnArgs {
            learner_text: self.words.clone(),
            events: events.boxed(),
            speak: self.outside.speaker(&voice, style),
            save: Box::new(move |answer, gone| {
                let after = After { answered, gone };
                Box::pin(async move {
                    let pace = read(&saved_pace);
                    saver.save(answer, pace, scored, after).await
                })
            }),
            give_up: Box::new(move |error| {
                Box::pin(async move { giver.give_back(Some(error.status)).await })
            }),
            safety_line: safety_reply(band).to_owned(),
            safety_support: safety_support(band, self.session.level()).map(str::to_owned),
            stop_brain: Some(stop_brain),
            drop_drill: Some(Box::new(move || {
                Box::pin(async move { dropper.drop_drill().await })
            })),
            on_pace: Some(Box::new(move |change| {
                let mut now = heard_pace.lock().unwrap_or_else(PoisonError::into_inner);
                let next = step_pace(now.pace, change, band);
                if next != now.pace {
                    *now = PaceNow {
                        pace: next,
                        moved: true,
                    };
                }
            })),
        });
        let TurnStream { lines, stop, done } = stream;
        let done = tokio::spawn(async move {
            let _ = done.await;
            over.cancel();
        });
        Ok(TurnStream { lines, stop, done })
    }

    async fn before(&self) -> Result<Vec<Before>, sqlx::Error> {
        sqlx::query_as(
            r#"SELECT "learnerText", "replyText", "supportText", "expectText", flag FROM "ClassroomTurn"
               WHERE "sessionId" = $1 AND seq < $2 AND status = 'ok' ORDER BY seq"#,
        )
        .bind(&self.session.id)
        .bind(self.seq)
        .fetch_all(&self.db)
        .await
    }

    fn context(&self, before: &[Before], now: DbTime) -> TutorContext {
        let s = &self.session;
        let plan = &s.plan_snapshot;
        let focus = parse_focus(plan.get("focus").unwrap_or(&Value::Null));
        // A sentence asked for in a flagged turn was asked for as well.
        let practised: HashSet<&str> = before
            .iter()
            .filter_map(|turn| turn.expect_text.as_deref())
            .collect();
        let mut drill_left = focus.drill.clone();
        drill_left.retain(|sentence| !practised.contains(sentence.as_str()));
        let brief = plan.get("brief").and_then(Value::as_str);
        TutorContext {
            avatar_name: s.name.clone(),
            persona: s.persona.clone(),
            level: s.level().to_owned(),
            band: s.band(),
            strictness: s.strictness(),
            focus_note: s.focus_note.clone().unwrap_or_default(),
            plan_brief: brief.unwrap_or_default().to_owned(),
            focus,
            working_on: working_on_lines(s.focus_items.as_ref().unwrap_or(&Value::Null), 5),
            history: history_of(before),
            learner_text: self.words.clone(),
            seconds_left: s.exact_seconds_left(now),
            drill_left,
            pace: pace_options(self.first_pace, s.band()),
        }
    }

    /// ⛔ The reserved turn becomes a failed one, never deleted: its number would be free again, and turns that were paid for would never
    /// reach the cap. `why`: the status of what went wrong, for the log.
    async fn give_back(&self, why: Option<Option<u16>>) {
        if let Some(status) = why {
            warn_status("[classroom] turn failed: tutor_unavailable", status);
        }
        let failed = sqlx::query(
            r#"UPDATE "ClassroomTurn" SET status = 'failed', "updatedAt" = $2 WHERE id = $1"#,
        );
        let failed = failed.bind(&self.id).bind(DbTime::now());
        if let Err(error) = self.write(failed).await {
            log_quiet(&error, "classroom.turn.unreserve");
        }
    }

    async fn write(
        &self,
        query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
    ) -> Result<(), DbError> {
        one_row(&query.execute(self.db.one_write()).await?)
    }

    /// Saves the answered turn; its sentences may be playing already. None: it could not, and the turn was given back.
    async fn save(
        self,
        answer: Answer,
        PaceNow { pace, moved }: PaceNow,
        scored: Scored,
        after: After,
    ) -> Option<SavedReply> {
        let Answer { reply, calls, .. } = answer;
        let support = reply.support.filter(|text| !text.is_empty());
        // ⛔ A flagged turn is never scored, so a disclosure never goes to Azure, and saves no pace that was asked for. Without a clip there
        // is nothing to score.
        let scored = scored.filter(|_| !reply.safety).zip(self.clip.clone());
        let kept = (moved && !reply.safety).then_some(pace);
        let units = text::utf16_len(&reply.reply) + support.as_deref().map_or(0, text::utf16_len);
        let record = Record {
            turn_id: self.id.clone(),
            session_id: self.session.id.clone(),
            learner_id: self.session.learner_id.clone(),
            learner_text: self.words.clone(),
            learner_ms: self.learner_ms,
            reply: reply.reply.clone(),
            support: support
                .as_deref()
                .map(|text| text::utf16_truncate(text, SUPPORT_MAX)),
            hint: reply.hint.clone(),
            hint_vi: reply.hint_vi.clone(),
            expect: reply.expect.clone(),
            reference: scored.as_ref().map(|((_, sentence), _)| sentence.clone()),
            heard_as: json!(reply.heard_as),
            is_flagged: reply.safety,
            calls: i32::try_from(calls).unwrap_or(i32::MAX),
            units: i32::try_from(units).unwrap_or(i32::MAX),
            kept,
        };
        let written = self
            .db
            .transaction(move |tx| Box::pin(async move { record.write(tx).await }));
        if let Err(error) = written.await {
            if reply.safety {
                self.keep_flag(&reply.reply, &error).await;
            } else {
                self.give_back(Some(error.status())).await;
            }
            return None;
        }
        if reply.safety {
            let alert = self.outside.alert(self.session.id.clone());
            self.later(&after, "classroom.safety.alert", alert);
        }
        if let Some(((cfg, sentence), clip)) = scored {
            let turn = self.clone();
            let score = async move { turn.score(cfg, clip, sentence).await };
            self.later(&after, "classroom.turn.assess", score);
        }
        Some(SavedReply {
            seq: self.seq,
            seconds_left: self.session.seconds_left(DbTime::now()),
            pace: Some(kept.unwrap_or(self.first_pace)),
            learner_text: self.words,
            reply: reply.reply,
            support,
            hint: reply.hint,
            hint_vi: reply.hint_vi,
            expect: reply.expect,
            heard_as: reply.heard_as,
        })
    }

    /// ⛔ The flag outlives a save that failed: the turn is a failed one, but flagged, with what was said, so that an admin can read it; then
    /// a person is told.
    async fn keep_flag(&self, reply: &str, error: &Stop) {
        let message = "[classroom] flagged turn could not be written in full";
        warn_status(message, error.status());
        let kept = sqlx::query(
            r#"UPDATE "ClassroomTurn"
               SET status = 'failed', flag = 'harm', "learnerText" = $2, "replyText" = $3, "updatedAt" = $4
               WHERE id = $1"#,
        );
        let kept = kept.bind(&self.id).bind(&self.words).bind(reply);
        if let Err(error) = self.write(kept.bind(DbTime::now())).await {
            log_quiet(&error, "classroom.turn.flag-keep");
        }
        self.outside.alert(self.session.id.clone()).await;
    }

    /// After the answer, or at once when the page has left.
    fn later(
        &self,
        after: &After,
        what: &'static str,
        work: impl Future<Output = ()> + Send + 'static,
    ) {
        let After { answered, gone } = after.clone();
        self.db
            .spawn_tracked(what, AFTER_WAIT + AFTER_WORK, async move {
                let over = async {
                    tokio::select! {
                        () = answered.cancelled() => {}
                        () = gone.cancelled() => {}
                    }
                };
                let _ = timeout(AFTER_WAIT, over).await;
                work.await;
            });
    }

    /// Never tried again: nothing of the sound is left to try with.
    async fn score(self, cfg: SpeechConfig, clip: Bytes, sentence: String) {
        let pron = match self.outside.score(cfg, clip, sentence).await {
            Ok(pron) => Some(json!(pron)),
            Err(status) => {
                warn_status("[classroom] pronunciation assessment failed", status);
                None
            }
        };
        let done = match pron {
            Some(pron) => sqlx::query(
                r#"UPDATE "ClassroomTurn" SET pron = $3, "assessStatus" = 'done', "updatedAt" = $2 WHERE id = $1"#,
            )
            .bind(&self.id)
            .bind(DbTime::now())
            .bind(pron),
            None => sqlx::query(
                r#"UPDATE "ClassroomTurn" SET "assessStatus" = 'failed', "updatedAt" = $2 WHERE id = $1"#,
            )
            .bind(&self.id)
            .bind(DbTime::now()),
        };
        if let Err(error) = self.write(done).await {
            log_quiet(&error, "classroom.turn.assess");
        }
    }

    /// The saved turn asks for no drill after all. A slow write goes on behind the answer: the page sends no clip for it anyway.
    async fn drop_drill(self) {
        let db = self.db.clone();
        let work = async move {
            let mut dropped = self.drop_expect().await;
            if dropped.is_err() {
                dropped = self.drop_expect().await;
            }
            if let Err(error) = dropped {
                log_quiet(&error, "classroom.turn.drop-drill");
            }
            Ok::<_, DbError>(())
        };
        let _ = timeout(DROP_DRILL, db.run_to_end(work)).await;
    }

    async fn drop_expect(&self) -> Result<(), DbError> {
        let drop = sqlx::query(
            r#"UPDATE "ClassroomTurn" SET "expectText" = NULL, "updatedAt" = $2 WHERE id = $1"#,
        );
        self.write(drop.bind(&self.id).bind(DbTime::now())).await
    }
}

/// Cancelled with `stop_brain` and when the budget is over. Dropping the guard, with the brain's events, ends the clock too.
fn within_budget(stop_brain: &CancellationToken) -> (CancellationToken, DropGuard) {
    let cancel = stop_brain.child_token();
    let clock = cancel.clone();
    tokio::spawn(async move {
        tokio::select! {
            () = sleep(TUTOR_BUDGET) => clock.cancel(),
            () = clock.cancelled() => {}
        }
    });
    (cancel.clone(), cancel.drop_guard())
}

fn read(pace: &Mutex<PaceNow>) -> PaceNow {
    *pace.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What work after the answer waits for: the last line, or the page that has left.
#[derive(Clone)]
struct After {
    answered: CancellationToken,
    gone: CancellationToken,
}

/// Everything an answered turn writes.
struct Record {
    turn_id: String,
    session_id: String,
    learner_id: Option<String>,
    learner_text: String,
    learner_ms: i32,
    reply: String,
    support: Option<String>,
    hint: String,
    hint_vi: String,
    expect: Option<String>,
    reference: Option<String>,
    heard_as: Value,
    is_flagged: bool,
    calls: i32,
    /// UTF-16 units of the reply and its whole help: what the voice is paid for.
    units: i32,
    kept: Option<VoicePace>,
}

impl Record {
    async fn write(self, tx: &mut Tx<'_>) -> Result<(), Stop> {
        let is_scored = self.reference.is_some();
        // Only while it is being made: a turn that the sweep gave up stays given up.
        let written = sqlx::query(
            r#"UPDATE "ClassroomTurn"
               SET status = 'ok', "learnerText" = $2, "replyText" = $3, "supportText" = $4, hint = $5, "hintVi" = $6,
                   "expectText" = $7, reference = $8, "heardAs" = $9, "assessStatus" = $10, flag = $11, "aiCalls" = $12,
                   "updatedAt" = $13
               WHERE id = $1 AND status = 'processing'"#,
        )
        .bind(self.turn_id)
        .bind(self.learner_text)
        .bind(self.reply)
        .bind(self.support)
        .bind(self.hint)
        .bind(self.hint_vi)
        .bind(self.expect)
        .bind(self.reference)
        .bind(self.heard_as)
        .bind(if is_scored { "pending" } else { "skipped" })
        .bind(self.is_flagged.then_some("harm"))
        .bind(self.calls)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        if written.rows_affected() == 0 {
            return Err(no_tutor().into());
        }
        let counted = sqlx::query(
            r#"UPDATE "ClassroomSession"
               SET "turnCount" = "turnCount" + 1, "learnerSpeechMs" = "learnerSpeechMs" + $2, "avatarChars" = "avatarChars" + $3,
                   "updatedAt" = $4
               WHERE id = $1"#,
        )
        .bind(&self.session_id)
        .bind(self.learner_ms)
        .bind(self.units)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        one_row(&counted)?;
        if let Some(pace) = self.kept {
            let learner = self.learner_id.as_deref();
            keep_pace(tx, &self.session_id, learner, pace).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "session_turn_tests.rs"]
pub(crate) mod tests;
