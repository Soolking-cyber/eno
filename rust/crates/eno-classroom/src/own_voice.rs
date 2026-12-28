//! `src/lib/classroom/own-voice.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! A teacher's own voice. One `ClassroomVoice` row per attempt, a state machine, every move a conditional update, so two requests,
//! two servers or the sweep never both move one row: `script` (sentences handed out) → `checking` (the recording is heard, the consent
//! is on the row) → `making` (at Soniox) → `ready` (with our sample line) or `failed` (with why).
//!
//! The recording is never kept: it lives in this request's memory, goes to Soniox and is dropped. Erasure cannot be forgotten by a
//! caller: deleting or failing the row makes the database queue the voice it held (`classroom_voice_deletion`, a trigger), and
//! [`reconcile_voices`] deletes it at Soniox. Only voices this database made are ever deleted.
//!
//! A copy of this database must never get the production Soniox key: holding production's rows, it would act on production's voices.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::http::StatusCode;
use eno_base::log::ErrorInfo;
#[cfg(not(test))]
use eno_base::log::{log_error, log_warn};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, TxOptions, Window, cuid};
use eno_guard::{ApiError, code};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::user_blocks::is_staff_profile;
use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use js_compat::url::encode_component;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::audit::{classroom_audit, classroom_audit_alone, notice_sha};
use crate::constants::{LIMITS, OWN_VOICE_OPEN, VOICE_RATE, VoiceFailReason, VoiceStatus};
use crate::notices::{VOICE_NOTICE_VERSION, voice_notice_body};
use crate::own_voice_script::{
    SCRIPT_LENGTH, SCRIPT_MATCH_MIN, pick_script, script_key, script_match, script_of,
};
use crate::pace::NATURAL_VOICE;
use crate::quiet_error::quiet_error;
use crate::session_voice::SessionVoice;
use crate::soniox::{SonioxConfig, SonioxError, soniox_config};
use crate::soniox_tts::{TTS_BUDGET, soniox_speak_line};
use crate::soniox_voices::{
    SonioxVoice, VOICE_PREFIX, VoiceModelStatus, create_voice, delete_voice, get_voice,
    list_our_voices, recompute_voice, voice_name,
};
use crate::tutors::teacher_lock;
use crate::voice_stt::transcribe_pcm;
use crate::voices::{TutorVoice, VOICE_SAMPLE_LINE};
use crate::wav::parse_wav;
#[cfg(test)]
use tests::stand_in::{log_error, log_warn};

/// A row stuck in checking or making this long lost its request: failed by the sweep.
pub const STUCK: Duration = Duration::from_secs(15 * 60);
/// A create whose answer never reached its row is judged lost only after this.
const LOST_CREATE: Duration = STUCK;
/// The background's own wait for Soniox to finish the voice; the page and the sweep carry on after it.
pub const READY_WAIT: Duration = Duration::from_secs(20);
const POLL_EVERY: Duration = Duration::from_secs(2);
/// The recording is refused below this loudness (0 to 32767): the page brings every take up to full level first.
const QUIET_PEAK: u16 = 300;
/// 120 s of 24 kHz PCM16 and the header.
pub const MAX_RECORDING_BYTES: usize =
    LIMITS.voice_max_seconds as usize * VOICE_RATE as usize * 2 + WAV_HEADER;
const WAV_HEADER: usize = 44;
/// Our sample line is not kept above this many bytes.
const SAMPLE_MAX: usize = 400_000;
/// The advisory lock under which a slot of the organisation is counted and taken.
const VOICE_LOCK: &str = "eno-classroom-voices";
/// The most queued deletions one run takes: a runaway bound, far above any real queue.
const QUEUE_CAP: i64 = 500;
/// The deletions' share of one sweep run.
pub const QUEUE_BUDGET: Duration = Duration::from_secs(20);
/// A queue entry by name: a create whose id never reached its row.
const NAME_MARK: &str = "name:";
/// `maxWait: 5_000, timeout: 10_000`.
fn bounds() -> TxOptions {
    TxOptions {
        wait: Duration::from_secs(5),
        ..TxOptions::limit(Duration::from_secs(10))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileResult {
    pub stuck: u64,
    pub deleted: u64,
    pub delete_failed: u64,
    pub ready: u64,
    pub failed: u64,
    pub recomputed: u64,
}

/// Voices queued for deletion at Soniox and not deleted yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub count: i64,
    pub oldest_minutes: i64,
    pub attempts: i64,
}

/// What the page sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum VoiceView {
    None,
    Script {
        id: String,
        sentences: Vec<&'static str>,
        #[serde(rename = "expiresAt")]
        expires_at: String,
    },
    Checking {
        id: String,
    },
    Making {
        id: String,
    },
    Ready {
        id: String,
        #[serde(rename = "sampleUrl")]
        sample_url: String,
    },
    Failed {
        id: String,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeletedBy {
    /// The teacher's own withdrawal.
    Teacher,
    /// A takedown; `actor` is the admin's account.
    Admin { actor: String },
}

/// The ears and the mouth, which a test replaces: they are asked over a socket at Soniox's own address.
type Hear = dyn Fn(SonioxConfig, Bytes) -> BoxFuture<'static, Result<String, u16>> + Send + Sync;
type Speak = dyn Fn(String) -> BoxFuture<'static, Result<Vec<u8>, u16>> + Send + Sync;

#[derive(Clone)]
struct Outside {
    cx: Cx,
    soniox: Option<SonioxConfig>,
    /// The words of the recording (PCM16 at [`VOICE_RATE`]).
    hear: Arc<Hear>,
    /// Our sample line in a voice.
    speak: Arc<Speak>,
}

impl Outside {
    fn of(cx: &Cx) -> Self {
        let (ears, mouth) = (cx.clone(), cx.clone());
        Self {
            cx: cx.clone(),
            soniox: soniox_config(&cx.config),
            hear: Arc::new(move |cfg, pcm| {
                let cx = ears.clone();
                Box::pin(async move {
                    let heard = transcribe_pcm(&cx, &cfg, &pcm, VOICE_RATE as u32).await;
                    heard.map_err(|error: SonioxError| error.status)
                })
            }),
            speak: Arc::new(move |voice| {
                let cx = mouth.clone();
                Box::pin(async move {
                    let line = soniox_speak_line(
                        &cx,
                        VOICE_SAMPLE_LINE,
                        &voice,
                        &NATURAL_VOICE,
                        TTS_BUDGET,
                    );
                    line.await.map_err(|error| error.status)
                })
            }),
        }
    }
}

/// A cloned voice's id as Soniox gives it: the bound of the database, and what the speaking side accepts.
fn is_voice_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn context(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

fn warn_status(message: &str, status: u16) {
    log_warn(message, context(&[("status", json!(status))]));
}

/// A write that may have carried words or a key: only its kind and code are logged.
fn log_quiet(error: &DbError, op: &str) {
    let message = quiet_error("DbError", error.sqlstate().as_deref());
    let info = ErrorInfo {
        name: Some("DbError".into()),
        message,
        stack: None,
    };
    log_error(info, context(&[("op", json!(op))]));
}

fn fault(error: impl Into<Error>) -> ApiError {
    ApiError::from(error.into())
}

fn later(time: DbTime, by: Duration) -> DbTime {
    let millis = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
    DbTime::from_millis(time.millis().saturating_add(millis)).unwrap_or(time)
}

fn earlier(time: DbTime, by: Duration) -> DbTime {
    let millis = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
    DbTime::from_millis(time.millis().saturating_sub(millis)).unwrap_or(time)
}

/// May this teacher make a voice ([`OWN_VOICE_OPEN`])? Deleting one never asks.
///
/// # Errors
/// The database did not answer.
pub async fn voice_open_for(cx: &Cx, profile_id: Uuid) -> Result<bool, Error> {
    Ok(OWN_VOICE_OPEN == "all" || is_staff_profile(cx, profile_id).await?)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    status: String,
    script: String,
    expires_at: DbTime,
    fail_reason: Option<String>,
    soniox_voice_id: Option<String>,
}

/// When each row was last asked about, per process; the oldest entry goes first.
static LAST_POLL: Mutex<Option<IndexMap<String, i64>>> = Mutex::new(None);

fn poll_due(id: &str, now: DbTime) -> bool {
    let mut guard = LAST_POLL.lock().unwrap_or_else(PoisonError::into_inner);
    let polls = guard.get_or_insert_default();
    let at = polls.get(id).copied().unwrap_or(0);
    if now.millis() - at < POLL_EVERY.as_millis() as i64 {
        return false;
    }
    polls.insert(id.to_owned(), now.millis());
    if polls.len() > 500 {
        polls.shift_remove_index(0);
    }
    true
}

/// What the page sees of the teacher's voice. A voice still being made is asked about again.
///
/// # Errors
/// The database did not answer.
pub async fn voice_view(cx: &Cx, teacher_id: &str, now: DbTime) -> Result<VoiceView, Error> {
    let (outside, teacher) = (Outside::of(cx), teacher_id.to_owned());
    let work = async move { outside.view(&teacher, now).await };
    cx.db.run_to_end(work).await
}

impl Outside {
    async fn view(&self, teacher_id: &str, now: DbTime) -> Result<VoiceView, Error> {
        let row: Option<Row> = sqlx::query_as(
            r#"SELECT id, status, script, "expiresAt", "failReason", "sonioxVoiceId" FROM "ClassroomVoice"
               WHERE "teacherProfileId" = $1"#,
        )
        .bind(teacher_id)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        let Some(mut row) = row else {
            return Ok(VoiceView::None);
        };
        // Still being made after the route's own wait: ask Soniox again.
        let making = row.soniox_voice_id.as_deref().filter(|v| !v.is_empty());
        if let (true, Some(voice)) = (row.status == "making", making)
            && poll_due(&row.id, now)
            && let Some(cfg) = &self.soniox
        {
            let answer = get_voice(&self.cx, cfg, voice).await.ok();
            let answer = answer.as_ref().map(Option::as_ref);
            self.advance(cfg, &row.id, Some(voice), answer).await?;
            let again: Option<Row> = sqlx::query_as(
                r#"SELECT id, status, script, "expiresAt", "failReason", "sonioxVoiceId" FROM "ClassroomVoice" WHERE id = $1"#,
            )
            .bind(&row.id)
            .fetch_optional(&self.cx.db)
            .await
            .map_err(DbError::from)?;
            let Some(again) = again else {
                return Ok(VoiceView::None);
            };
            row = again;
        }
        let id = row.id;
        Ok(match VoiceStatus::of(&row.status) {
            // An old script: the page asks for a new one.
            Some(VoiceStatus::Script) => match script_of(&row.script) {
                Some(sentences) if row.expires_at > now => VoiceView::Script {
                    id,
                    sentences,
                    expires_at: row.expires_at.to_string(),
                },
                _ => VoiceView::None,
            },
            Some(VoiceStatus::Checking) => VoiceView::Checking { id },
            Some(VoiceStatus::Making) => VoiceView::Making { id },
            Some(VoiceStatus::Ready) => {
                let v = encode_component(&id);
                VoiceView::Ready {
                    sample_url: format!("/api/classroom/own-voice/sample?v={v}"),
                    id,
                }
            }
            Some(VoiceStatus::Failed) => VoiceView::Failed {
                id,
                reason: row.fail_reason.unwrap_or_else(|| "soniox".into()),
            },
            None => VoiceView::None,
        })
    }
}

/// `randomInt(0, 1 << 30) / (1 << 30)`. Without the system's randomness, the first sentences.
fn random() -> f64 {
    let mut bytes = [0; 4];
    if getrandom::fill(&mut bytes).is_err() {
        return 0.0;
    }
    f64::from(u32::from_le_bytes(bytes) >> 2) / f64::from(1_u32 << 30)
}

/// Hands out a new script: a new row that replaces a script or a failed one. A voice being checked, made or ready is not
/// replaced; the teacher deletes it first.
///
/// # Errors
/// `voice_exists`, or the database did not answer.
pub async fn issue_script(cx: &Cx, teacher_id: &str, now: DbTime) -> Result<VoiceView, ApiError> {
    let lock = teacher_lock(teacher_id);
    Outside::of(cx).issue(lock, teacher_id, now).await
}

/// Why the writing of a script stopped.
enum Stop {
    Db(DbError),
    /// The row that was just read is gone.
    Vanished,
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

impl From<Stop> for Error {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Db(error) => Self::Db(error),
            Stop::Vanished => Self::Other("the voice row to delete was gone".into()),
        }
    }
}

impl Outside {
    async fn issue(
        &self,
        lock: String,
        teacher_id: &str,
        now: DbTime,
    ) -> Result<VoiceView, ApiError> {
        let script = script_key(&pick_script(random, SCRIPT_LENGTH));
        let minutes = u64::try_from(LIMITS.voice_script_minutes).unwrap_or(0);
        let expires_at = later(now, Duration::from_secs(minutes * 60));
        let teacher = teacher_id.to_owned();
        let written: Result<bool, Stop> = self
            .cx
            .db
            .transaction_with(bounds(), move |tx| {
                Box::pin(async move {
                    tx.lock(&LockKey::extended(lock)).await?;
                    let current: Option<(String, String)> = sqlx::query_as(
                        r#"SELECT id, status FROM "ClassroomVoice" WHERE "teacherProfileId" = $1"#,
                    )
                    .bind(&teacher)
                    .fetch_optional(&mut **tx)
                    .await?;
                    if let Some((id, status)) = current {
                        if matches!(status.as_str(), "ready" | "making" | "checking") {
                            return Ok(false);
                        }
                        let gone = sqlx::query(r#"DELETE FROM "ClassroomVoice" WHERE id = $1"#)
                            .bind(id)
                            .execute(&mut **tx)
                            .await?;
                        if gone.rows_affected() == 0 {
                            return Err(Stop::Vanished);
                        }
                    }
                    sqlx::query(
                        r#"INSERT INTO "ClassroomVoice" (id, "teacherProfileId", status, script, "expiresAt", "updatedAt")
                           VALUES ($1, $2, 'script', $3, $4, $5)"#,
                    )
                    .bind(cuid())
                    .bind(&teacher)
                    .bind(script)
                    .bind(expires_at)
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    Ok(true)
                })
            })
            .await;
        if !written.map_err(fault)? {
            return Err(ApiError::new(code!("voice_exists"), StatusCode::CONFLICT));
        }
        self.view(teacher_id, now).await.map_err(fault)
    }
}

/// The teacher's recording of their script (`row_id`), with the consent they gave on the page. In order, each refusal before the
/// next step: the format and length, the consent's version, the daily limit, the script consumed once, the words heard, the
/// organisation's slots, then Soniox, which makes the voice after this has answered. Returns the new view.
///
/// # Errors
/// The refusal the page reads.
#[allow(clippy::too_many_arguments)]
pub async fn submit_recording(
    cx: &Cx,
    teacher_id: &str,
    profile_id: Uuid,
    row_id: &str,
    wav: Bytes,
    version: &str,
    own_voice: bool,
    now: DbTime,
    wait: Duration,
) -> Result<VoiceView, ApiError> {
    let outside = Outside::of(cx);
    let (teacher, row, version) = (teacher_id.to_owned(), row_id.to_owned(), version.to_owned());
    // To its end even when the visitor leaves: a row left "checking" would wait for the sweep.
    let work = async move {
        let take = Take {
            teacher_id: &teacher,
            profile_id,
            row_id: &row,
            version: &version,
            own_voice,
            now,
            wait,
        };
        Ok::<_, DbError>(outside.submit(take, wav).await)
    };
    let (view, _made) = cx.db.run_to_end(work).await.map_err(fault)??;
    Ok(view)
}

struct Take<'a> {
    teacher_id: &'a str,
    profile_id: Uuid,
    row_id: &'a str,
    version: &'a str,
    own_voice: bool,
    now: DbTime,
    wait: Duration,
}

impl Outside {
    /// The answer, and the end of the task that makes the voice.
    async fn submit(
        &self,
        take: Take<'_>,
        wav: Bytes,
    ) -> Result<(VoiceView, oneshot::Receiver<()>), ApiError> {
        let Take {
            teacher_id,
            profile_id,
            row_id,
            version,
            own_voice,
            now,
            wait,
        } = take;
        let db = &self.cx.db;
        let refused = |code, status| Err(ApiError::new(code, status));
        if !voice_open_for(&self.cx, profile_id).await.map_err(fault)? {
            return refused(code!("classroom_closed"), StatusCode::FORBIDDEN);
        }
        let unavailable =
            ApiError::new(code!("voice_unavailable"), StatusCode::SERVICE_UNAVAILABLE);
        let Some(cfg) = self.soniox.clone() else {
            return Err(unavailable);
        };
        let Some(info) = parse_wav(&wav, VOICE_RATE as u32) else {
            return Err(ApiError::bad_request());
        };
        let ms = i64::from(info.ms);
        if ms < LIMITS.voice_min_seconds * 1000 {
            return refused(code!("voice_too_short"), StatusCode::BAD_REQUEST);
        }
        if ms > LIMITS.voice_max_seconds * 1000 + 500 {
            return refused(code!("voice_too_long"), StatusCode::BAD_REQUEST);
        }
        if info.peak < QUIET_PEAK {
            return refused(code!("voice_too_quiet"), StatusCode::BAD_REQUEST);
        }
        if version != VOICE_NOTICE_VERSION {
            return refused(code!("notice_changed"), StatusCode::CONFLICT);
        }
        if !own_voice {
            return Err(ApiError::bad_request());
        }
        let expired = ApiError::new(code!("voice_script_expired"), StatusCode::CONFLICT);
        // A script already used or expired costs no attempt: asked first, consumed atomically below.
        let open: Option<String> = sqlx::query_scalar(
            r#"SELECT id FROM "ClassroomVoice"
               WHERE id = $1 AND "teacherProfileId" = $2 AND status = 'script' AND "expiresAt" > $3"#,
        )
        .bind(row_id)
        .bind(teacher_id)
        .bind(now)
        .fetch_optional(db)
        .await
        .map_err(|e| fault(DbError::from(e)))?;
        if open.is_none() {
            return Err(expired);
        }
        let attempts = i32::try_from(LIMITS.own_voice_attempts_per_day).unwrap_or(0);
        let limit = db
            .rate_limit_strict("classroom-voice", teacher_id, attempts, Window::days(1))
            .await;
        if !limit.success {
            return refused(code!("voice_rate_limited"), StatusCode::TOO_MANY_REQUESTS);
        }

        // The script, consumed once, with the consent on the row and on the audit chain in the same transaction.
        let script = self.consume((teacher_id, row_id), profile_id, version, now);
        let Some(script) = script.await.map_err(fault)? else {
            return Err(expired);
        };

        // The words of this attempt's script, read. Unheard refuses.
        let pcm = wav.slice(WAV_HEADER..);
        let heard = match (self.hear)(cfg.clone(), pcm).await {
            Ok(heard) => heard,
            Err(status) => {
                // Not the teacher's doing: the same sentences may be read again.
                sqlx::query(
                    r#"UPDATE "ClassroomVoice" SET status = 'script', "updatedAt" = $2 WHERE id = $1 AND status = 'checking'"#,
                )
                .bind(row_id)
                .bind(DbTime::now())
                .execute(db.one_write())
                .await
                .map_err(|e| fault(DbError::from(e)))?;
                warn_status(
                    "[classroom] own voice: the words could not be heard",
                    status,
                );
                return Err(unavailable);
            }
        };
        if script_match(&heard, &script) < SCRIPT_MATCH_MIN {
            fail(
                db,
                row_id,
                &[VoiceStatus::Checking],
                VoiceFailReason::NotScript,
            )
            .await
            .map_err(fault)?;
            return refused(code!("voice_not_script"), StatusCode::UNPROCESSABLE_ENTITY);
        }

        match self.take_slot(row_id).await.map_err(fault)? {
            Slot::Taken => {}
            Slot::Full => {
                fail(
                    db,
                    row_id,
                    &[VoiceStatus::Checking],
                    VoiceFailReason::SlotsFull,
                )
                .await
                .map_err(fault)?;
                return refused(code!("voice_slots_full"), StatusCode::SERVICE_UNAVAILABLE);
            }
            // Deleted, or failed by the sweep, meanwhile.
            Slot::Gone => return Err(expired),
        }

        // The clone runs after the answer: the page is told "making" now and asks again. Anything unexpected there fails the
        // attempt at once; a process that dies leaves a making row, which the sweep fails.
        let (outside, id) = (self.clone(), row_id.to_owned());
        // Tracked, so a stopping service waits for it, and with no limit of its own, as `after()` has none.
        let (ended, made) = oneshot::channel();
        self.cx
            .db
            .spawn_tracked("classroom.voice.make", Duration::MAX, async move {
                if let Err(error) = outside.make(&cfg, &id, wav, wait).await {
                    log_quiet(&error, "classroom.voice.make");
                    let db = &outside.cx.db;
                    let failed = fail(db, &id, &[VoiceStatus::Making], VoiceFailReason::Soniox);
                    if let Err(error) = failed.await {
                        log_quiet(&error, "classroom.voice.make-fail");
                    }
                }
                let _ = ended.send(());
            });
        let view = self.view(teacher_id, DbTime::now()).await.map_err(fault)?;
        Ok((view, made))
    }
}

enum Slot {
    Taken,
    Full,
    Gone,
}

impl Outside {
    /// The sentences of the script, when this call was the one that consumed it.
    async fn consume(
        &self,
        (teacher, row_id): (&str, &str),
        profile_id: Uuid,
        version: &str,
        now: DbTime,
    ) -> Result<Option<Vec<&'static str>>, DbError> {
        let sha = notice_sha(voice_notice_body());
        let (teacher, row_id, version) =
            (teacher.to_owned(), row_id.to_owned(), version.to_owned());
        self.cx
            .db
            .transaction_with(bounds(), move |tx| {
                Box::pin(async move {
                    let script: Option<String> = sqlx::query_scalar(
                        r#"SELECT script FROM "ClassroomVoice" WHERE id = $1 AND "teacherProfileId" = $2"#,
                    )
                    .bind(&row_id)
                    .bind(&teacher)
                    .fetch_optional(&mut **tx)
                    .await?;
                    let taken = sqlx::query(
                        r#"UPDATE "ClassroomVoice" SET status = 'checking', "consentVersion" = $4, "consentSha" = $5,
                               "consentAt" = $3, "updatedAt" = $6
                           WHERE id = $1 AND "teacherProfileId" = $2 AND status = 'script' AND "expiresAt" > $3"#,
                    )
                    .bind(&row_id)
                    .bind(&teacher)
                    .bind(now)
                    .bind(&version)
                    .bind(&sha)
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    let Some(script) = script.filter(|_| taken.rows_affected() > 0) else {
                        return Ok(None);
                    };
                    let detail = json!({ "voiceId": row_id, "version": version, "sha": sha, "ownVoice": true });
                    let account = profile_id.to_string();
                    classroom_audit(tx, &account, "classroom.voice.consent", detail).await?;
                    // A script that does not read leaves the row checking.
                    Ok(script_of(&script))
                })
            })
            .await
    }

    /// A slot of the organisation's, counted and taken under one lock, never held across a Soniox call.
    async fn take_slot(&self, row_id: &str) -> Result<Slot, DbError> {
        let row_id = row_id.to_owned();
        self.cx
            .db
            .transaction_with(bounds(), move |tx| {
                Box::pin(async move {
                    tx.lock(&LockKey::extended(VOICE_LOCK)).await?;
                    let used: i64 = sqlx::query_scalar(
                        r#"SELECT count(*) FROM "ClassroomVoice" WHERE status IN ('making', 'ready')"#,
                    )
                    .fetch_one(&mut **tx)
                    .await?;
                    if used >= LIMITS.own_voices_total {
                        return Ok(Slot::Full);
                    }
                    let moved = sqlx::query(
                        r#"UPDATE "ClassroomVoice" SET status = 'making', "updatedAt" = $2 WHERE id = $1 AND status = 'checking'"#,
                    )
                    .bind(&row_id)
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    Ok(if moved.rows_affected() > 0 {
                        Slot::Taken
                    } else {
                        Slot::Gone
                    })
                })
            })
            .await
    }

    /// The clone itself, its id onto the row, and a short wait for it to be ready.
    async fn make(
        &self,
        cfg: &SonioxConfig,
        row_id: &str,
        wav: Bytes,
        wait: Duration,
    ) -> Result<(), DbError> {
        let db = &self.cx.db;
        let made = match create_voice(&self.cx, cfg, &voice_name(row_id), wav.into()).await {
            Ok(made) => made,
            Err(error) => {
                // An unclear answer may still have made the voice: the trigger queues its name for the sweep.
                let reason = if error.status == 429 {
                    VoiceFailReason::SlotsFull
                } else {
                    VoiceFailReason::Soniox
                };
                fail(db, row_id, &[VoiceStatus::Making], reason).await?;
                let ctx = [
                    ("status", json!(error.status)),
                    ("detail", json!(error.detail)),
                ];
                log_warn(
                    "[classroom] own voice: Soniox did not make it",
                    context(&ctx),
                );
                return Ok(());
            }
        };
        if !is_voice_id(&made.id) {
            fail(db, row_id, &[VoiceStatus::Making], VoiceFailReason::Soniox).await?;
            return Ok(());
        }
        let attached = sqlx::query(
            r#"UPDATE "ClassroomVoice" SET "sonioxVoiceId" = $2, "updatedAt" = $3
               WHERE id = $1 AND status = 'making' AND "sonioxVoiceId" IS NULL"#,
        )
        .bind(row_id)
        .bind(&made.id)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        if attached.rows_affected() == 0 {
            // Deleted or failed while Soniox made it: this voice belongs to nobody.
            if let Err(error) = delete_voice(&self.cx, cfg, &made.id).await {
                let message = "[classroom] own voice: an unclaimed voice was not deleted yet — the sweep will";
                warn_status(message, error.status);
            }
            return Ok(());
        }
        let id = made.id.clone();
        let mut voice = Some(Some(made));
        let until = DbTime::now()
            .millis()
            .saturating_add(wait.as_millis() as i64);
        loop {
            let answer = voice.as_ref().map(Option::as_ref);
            if self.advance(cfg, row_id, Some(&id), answer).await? {
                break;
            }
            if DbTime::now().millis() + POLL_EVERY.as_millis() as i64 > until {
                break;
            }
            tokio::time::sleep(POLL_EVERY).await;
            voice = get_voice(&self.cx, cfg, &id).await.ok();
        }
        Ok(())
    }

    /// A making row and what Soniox says of its voice (`None`: Soniox did not answer, `Some(None)`: it has no such voice) →
    /// ready with our sample line, failed (and deleted at Soniox), or still making. True when settled.
    async fn advance(
        &self,
        cfg: &SonioxConfig,
        row_id: &str,
        held: Option<&str>,
        answer: Option<Option<&SonioxVoice>>,
    ) -> Result<bool, DbError> {
        let db = &self.cx.db;
        let (Some(answer), Some(_)) = (answer, held.filter(|v| !v.is_empty())) else {
            return Ok(false);
        };
        let Some(voice) = answer else {
            fail(db, row_id, &[VoiceStatus::Making], VoiceFailReason::Gone).await?;
            return Ok(true);
        };
        match voice.status {
            Some(VoiceModelStatus::Failed) => {
                // The database queues the voice; deleted now when Soniox answers, else by the sweep.
                if fail(
                    db,
                    row_id,
                    &[VoiceStatus::Making],
                    VoiceFailReason::Unusable,
                )
                .await?
                    > 0
                {
                    self.erase_now(cfg, &voice.id).await?;
                }
                Ok(true)
            }
            // Not prepared for our voice model: asked to prepare it, then polled as usual.
            Some(VoiceModelStatus::NotComputed) | None => {
                if let Err(error) = recompute_voice(&self.cx, cfg, &voice.id).await {
                    warn_status("[classroom] own voice: recompute failed", error.status);
                }
                Ok(false)
            }
            Some(VoiceModelStatus::Processing) => Ok(false),
            Some(VoiceModelStatus::Ready) => {
                let sample = match (self.speak)(voice.id.clone()).await {
                    Ok(sample) => sample,
                    Err(status) => {
                        // Tried again by the next poll.
                        warn_status(
                            "[classroom] own voice: the sample line was not made yet",
                            status,
                        );
                        return Ok(false);
                    }
                };
                if sample.len() > SAMPLE_MAX {
                    return Ok(false);
                }
                sqlx::query(
                    r#"UPDATE "ClassroomVoice" SET status = 'ready', sample = $3, "updatedAt" = $4
                       WHERE id = $1 AND status = 'making' AND "sonioxVoiceId" = $2"#,
                )
                .bind(row_id)
                .bind(&voice.id)
                .bind(sample)
                .bind(DbTime::now())
                .execute(db.one_write())
                .await?;
                Ok(true)
            }
        }
    }

    /// A queued voice deleted at Soniox now and ticked off the queue. False when Soniox did not answer: the sweep retries.
    async fn erase_now(&self, cfg: &SonioxConfig, voice_id: &str) -> Result<bool, DbError> {
        if let Err(error) = delete_voice(&self.cx, cfg, voice_id).await {
            let message =
                "[classroom] own voice: deleting at Soniox failed — the sweep tries again";
            warn_status(message, error.status);
            return Ok(false);
        }
        done(&self.cx.db, voice_id).await?;
        Ok(true)
    }
}

async fn done(db: &Db, id: &str) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE public.classroom_voice_deletion SET done_at = now() WHERE soniox_voice_id = $1 AND done_at IS NULL",
    )
    .bind(id)
    .execute(db.one_write())
    .await?;
    Ok(())
}

async fn tried(db: &Db, id: &str) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE public.classroom_voice_deletion SET attempts = attempts + 1 WHERE soniox_voice_id = $1",
    )
    .bind(id)
    .execute(db.one_write())
    .await?;
    Ok(())
}

async fn fail(
    db: &Db,
    row_id: &str,
    from: &[VoiceStatus],
    reason: VoiceFailReason,
) -> Result<u64, DbError> {
    let from: Vec<&str> = from.iter().map(|s| s.as_str()).collect();
    let moved = sqlx::query(
        r#"UPDATE "ClassroomVoice" SET status = 'failed', "failReason" = $3, sample = NULL, "updatedAt" = $4
           WHERE id = $1 AND status = ANY($2)"#,
    )
    .bind(row_id)
    .bind(from)
    .bind(reason.as_str())
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(moved.rows_affected())
}

/// The teacher's voice, whatever its state, deleted: the row first (every tutor speaks its stock voice from its next line), then at
/// Soniox at once; if Soniox does not answer, the sweep does it. Both kinds of caller are on the audit chain. `lines` is the
/// process' kept voice lines. True when there was a voice.
///
/// # Errors
/// The database did not answer.
pub async fn delete_own_voice(
    cx: &Cx,
    lines: &SessionVoice,
    teacher_id: &str,
    account_id: &str,
    by: DeletedBy,
) -> Result<bool, Error> {
    let (outside, lines) = (Outside::of(cx), lines.clone());
    let (teacher, account) = (teacher_id.to_owned(), account_id.to_owned());
    let work = async move { outside.delete(&lines, &teacher, &account, by).await };
    cx.db.run_to_end(work).await
}

impl Outside {
    async fn delete(
        &self,
        lines: &SessionVoice,
        teacher_id: &str,
        account_id: &str,
        by: DeletedBy,
    ) -> Result<bool, Error> {
        let (teacher, account) = (teacher_id.to_owned(), account_id.to_owned());
        let gone: Result<Option<(String, Option<String>)>, Stop> = self
            .cx
            .db
            .transaction_with(bounds(), move |tx| {
                Box::pin(async move {
                    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
                        r#"SELECT id, "sonioxVoiceId", status FROM "ClassroomVoice" WHERE "teacherProfileId" = $1"#,
                    )
                    .bind(&teacher)
                    .fetch_optional(&mut **tx)
                    .await?;
                    let Some((id, voice, status)) = row else {
                        return Ok(None);
                    };
                    // The trigger queues its Soniox voice in this same statement.
                    let gone = sqlx::query(r#"DELETE FROM "ClassroomVoice" WHERE id = $1"#)
                        .bind(&id)
                        .execute(&mut **tx)
                        .await?;
                    if gone.rows_affected() == 0 {
                        return Err(Stop::Vanished);
                    }
                    sqlx::query(
                        r#"UPDATE "ClassroomAvatar" SET "ownVoiceId" = NULL, "updatedAt" = $3
                           WHERE "teacherProfileId" = $1 AND "ownVoiceId" = $2"#,
                    )
                    .bind(&teacher)
                    .bind(&id)
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    if status != "script" {
                        let detail = json!({ "voiceId": id });
                        match &by {
                            DeletedBy::Teacher => {
                                classroom_audit(tx, &account, "classroom.voice.withdraw", detail).await?;
                            }
                            // The chain names the admin as the actor.
                            DeletedBy::Admin { actor } => {
                                let row = AuditInput {
                                    actor_type: ActorType::Admin,
                                    actor_id: Some(actor),
                                    actor_ip: None,
                                    action: "classroom.voice.removed",
                                    subject_type: SubjectType::Profile,
                                    subject_id: &account,
                                    detail: &detail,
                                    legal_basis: None,
                                };
                                append_audit(tx, row).await?;
                            }
                        }
                    }
                    Ok(Some((id, voice)))
                })
            })
            .await;
        let Some((id, voice)) = gone? else {
            return Ok(false);
        };
        if let Some(voice) = voice.filter(|v| !v.is_empty()) {
            lines.forget_voice_lines(&voice);
            if let Some(cfg) = &self.soniox
                && self.erase_now(cfg, &voice).await?
            {
                let detail = json!({ "voiceId": id });
                let action = "classroom.voice.erased";
                if let Err(error) =
                    classroom_audit_alone(&self.cx.db, account_id, action, detail).await
                {
                    log_quiet(&error, "classroom.voice.erased-audit");
                }
            }
        }
        Ok(true)
    }
}

/// The teacher's ready own voice (its row id, what a tutor names to speak in it), or none.
///
/// # Errors
/// The database did not answer.
pub async fn ready_voice_id(db: &Db, teacher_id: &str) -> Result<Option<String>, Error> {
    let id = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomVoice" WHERE "teacherProfileId" = $1 AND status = 'ready' ORDER BY id LIMIT 1"#,
    )
    .bind(teacher_id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    Ok(id)
}

/// The tutor's voice, read for each line it says: its stock voice, and the teacher's own while the tutor uses it and it is ready,
/// so a withdrawal reaches a live session at its next reply. A read that fails speaks the stock voice.
pub async fn tutor_voice(
    db: &Db,
    voice: &str,
    own_voice_id: Option<&str>,
    teacher_id: &str,
) -> TutorVoice {
    let stock = voice.to_owned();
    let Some(row_id) = own_voice_id.filter(|id| !id.is_empty()) else {
        return TutorVoice { stock, own: None };
    };
    // The voice the tutor named: a later one of the same teacher is never picked up by an old choice.
    let row: Result<Option<(String, Option<String>)>, sqlx::Error> = sqlx::query_as(
        r#"SELECT status, "sonioxVoiceId" FROM "ClassroomVoice" WHERE id = $1 AND "teacherProfileId" = $2"#,
    )
    .bind(row_id)
    .bind(teacher_id)
    .fetch_optional(db)
    .await;
    let own = match row {
        Ok(Some((status, Some(own)))) if status == "ready" && is_voice_id(&own) => Some(own),
        Ok(_) => None,
        Err(error) => {
            log_quiet(&error.into(), "classroom.voice.read");
            None
        }
    };
    TutorVoice { stock, own }
}

/// One pass of the sweep, safe to run anywhere at once: every move is a conditional update, and deleting a voice already gone
/// is a success.
/// 1. Rows stuck in checking or making are failed; scripts long expired are let go.
/// 2. The queue: every voice this database held and let go is deleted at Soniox and ticked off; a refusal counts a try. An entry
///    by name deletes every voice of that name, and is done once the create window has passed with none left.
/// 3. One list of our voices at Soniox, each judged only by the row here that holds it.
/// 4. A making or ready row whose voice is not listed is asked for; only "no such voice" fails it as gone.
///
/// # Errors
/// The database did not answer.
pub async fn reconcile_voices(
    cx: &Cx,
    now: DbTime,
    budget: Duration,
) -> Result<ReconcileResult, Error> {
    let outside = Outside::of(cx);
    let work = async move { outside.reconcile(now, budget).await };
    cx.db.run_to_end(work).await
}

impl Outside {
    async fn list(&self, cfg: &SonioxConfig) -> Option<Vec<SonioxVoice>> {
        match list_our_voices(&self.cx, cfg, VOICE_PREFIX).await {
            Ok(listed) => Some(listed),
            Err(error) => {
                warn_status(
                    "[classroom] own voice: Soniox's list could not be read",
                    error.status,
                );
                None
            }
        }
    }

    async fn reconcile(&self, now: DbTime, budget: Duration) -> Result<ReconcileResult, Error> {
        let db = &self.cx.db;
        let stuck = sqlx::query(
            r#"UPDATE "ClassroomVoice" SET status = 'failed', "failReason" = 'timeout', sample = NULL, "updatedAt" = $2
               WHERE status IN ('checking', 'making') AND "updatedAt" < $1"#,
        )
        .bind(earlier(now, STUCK))
        .bind(DbTime::now())
        .execute(db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
        let mut out = ReconcileResult {
            stuck,
            ..ReconcileResult::default()
        };
        sqlx::query(r#"DELETE FROM "ClassroomVoice" WHERE status = 'script' AND "expiresAt" < $1"#)
            .bind(earlier(now, Duration::from_secs(24 * 3600)))
            .execute(db.one_write())
            .await
            .map_err(DbError::from)?;
        let Some(cfg) = &self.soniox else {
            return Ok(out);
        };

        // Ages in SQL: the column has a time zone. `now` may run ahead of the clock (tests): the difference is added to each.
        // Every pending entry, every run, fewest failed tries first, so nothing waits behind anything.
        let due: Vec<(String, f64)> = sqlx::query_as(
            "SELECT soniox_voice_id, extract(epoch FROM now() - queued_at)::float8 AS age_s
               FROM public.classroom_voice_deletion WHERE done_at IS NULL
              ORDER BY attempts, queued_at, soniox_voice_id LIMIT $1",
        )
        .bind(QUEUE_CAP)
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
        let ahead = (now.millis() - DbTime::now().millis()) as f64 / 1000.0;
        // Read once and before the loop: unreadable, the entries by name wait at no cost and the steps below are skipped.
        let mut listed = self.list(cfg).await;
        let budget_ends = DbTime::now()
            .millis()
            .saturating_add(budget.as_millis() as i64);
        // One loop over both kinds: every entry that spends time either leaves the queue or gains a try and sinks.
        for (id, age) in due {
            if DbTime::now().millis() > budget_ends {
                break;
            }
            let Some(name) = id.strip_prefix(NAME_MARK) else {
                // An entry that cannot be ticked off counts a try like a refused one: the run goes on with the others.
                if delete_voice(&self.cx, cfg, &id).await.is_ok() && done(db, &id).await.is_ok() {
                    out.deleted += 1;
                } else {
                    tried(db, &id).await?;
                    out.delete_failed += 1;
                }
                continue;
            };
            let Some(listed) = listed.as_mut() else {
                continue;
            };
            // Every voice of that name goes; the entry stays until a create still in flight can no longer land.
            let mut left = false;
            for voice in listed.iter_mut().filter(|v| v.name == name) {
                if delete_voice(&self.cx, cfg, &voice.id).await.is_ok() {
                    voice.name.clear();
                    out.deleted += 1;
                } else {
                    left = true;
                    out.delete_failed += 1;
                }
            }
            if left {
                tried(db, &id).await?;
            } else if age + ahead > LOST_CREATE.as_secs_f64() {
                done(db, &id).await?;
            }
        }
        let Some(listed) = listed else {
            return Ok(out);
        };
        self.judge(cfg, &listed, &mut out).await?;
        if out.delete_failed > 0 {
            let ctx = context(&[("n", json!(out.delete_failed))]);
            log_warn(
                "[classroom] own voice: voices still to delete at Soniox",
                ctx,
            );
        }
        Ok(out)
    }

    async fn judge(
        &self,
        cfg: &SonioxConfig,
        listed: &[SonioxVoice],
        out: &mut ReconcileResult,
    ) -> Result<(), DbError> {
        let db = &self.cx.db;
        // The name of an attempt's voice is the prefix and its row's id; an emptied name was deleted above.
        let row_of = |v: &SonioxVoice| v.name.get(VOICE_PREFIX.len()..).unwrap_or("").to_owned();
        let ids: Vec<String> = listed
            .iter()
            .filter(|v| !v.name.is_empty())
            .map(row_of)
            .collect();
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            r#"SELECT id, status, "sonioxVoiceId" FROM "ClassroomVoice" WHERE id = ANY($1)"#,
        )
        .bind(ids)
        .fetch_all(db)
        .await?;
        let rows: HashMap<String, (String, Option<String>)> = rows
            .into_iter()
            .map(|(id, status, voice)| (id, (status, voice)))
            .collect();
        for v in listed.iter().filter(|v| !v.name.is_empty()) {
            let row_id = row_of(v);
            // Judged only by the row of this database that holds it: anything else is the queue's, or not ours.
            let Some((status, held)) = rows.get(&row_id) else {
                continue;
            };
            if held.as_deref() != Some(v.id.as_str()) {
                continue;
            }
            let held = held.as_deref();
            let unprepared = matches!(v.status, Some(VoiceModelStatus::NotComputed) | None);
            if status == "making" {
                let settled = matches!(
                    v.status,
                    Some(VoiceModelStatus::Ready | VoiceModelStatus::Failed)
                );
                if settled && self.advance(cfg, &row_id, held, Some(Some(v))).await? {
                    if v.status == Some(VoiceModelStatus::Ready) {
                        out.ready += 1;
                    } else {
                        out.failed += 1;
                    }
                } else if unprepared {
                    self.advance(cfg, &row_id, held, Some(Some(v))).await?;
                }
            } else if status == "ready" && v.status == Some(VoiceModelStatus::Failed) {
                // The trigger queues it; deleted next run.
                if fail(
                    db,
                    &row_id,
                    &[VoiceStatus::Ready],
                    VoiceFailReason::Unusable,
                )
                .await?
                    > 0
                {
                    out.failed += 1;
                }
            } else if status == "ready" && unprepared {
                match recompute_voice(&self.cx, cfg, &v.id).await {
                    Ok(()) => out.recomputed += 1,
                    Err(error) => {
                        warn_status("[classroom] own voice: recompute failed", error.status);
                    }
                }
            }
        }
        let listed: HashSet<&str> = listed.iter().map(|v| v.id.as_str()).collect();
        // Read again: a voice attached after the list was read must not be failed for missing from it.
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT id, "sonioxVoiceId", status FROM "ClassroomVoice"
               WHERE status IN ('making', 'ready') AND "sonioxVoiceId" IS NOT NULL ORDER BY id"#,
        )
        .fetch_all(db)
        .await?;
        for (id, voice, status) in rows {
            if listed.contains(voice.as_str()) {
                continue;
            }
            let Some(from) = VoiceStatus::of(&status) else {
                continue;
            };
            if let Ok(None) = get_voice(&self.cx, cfg, &voice).await
                && fail(db, &id, &[from], VoiceFailReason::Gone).await? > 0
            {
                out.failed += 1;
            }
        }
        Ok(())
    }
}

/// For Admin › Classroom: how many voices wait to be deleted at Soniox, the oldest, the most tries. An entry by name is counted
/// only past the create window it waits out.
///
/// # Errors
/// The database did not answer.
pub async fn pending_voice_deletions(db: &Db) -> Result<Pending, Error> {
    let (count, oldest, attempts): (i32, Option<f64>, Option<i32>) = sqlx::query_as(
        "SELECT count(*)::int AS n, (extract(epoch FROM now() - min(queued_at)) / 60)::float8 AS oldest_min, max(attempts)::int AS attempts
           FROM public.classroom_voice_deletion
          WHERE done_at IS NULL AND (soniox_voice_id NOT LIKE 'name:%' OR queued_at < now() - make_interval(secs => $1))",
    )
    .bind(LOST_CREATE.as_secs_f64())
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    Ok(Pending {
        count: i64::from(count),
        oldest_minutes: js_compat::number::round(oldest.unwrap_or(0.0)) as i64,
        attempts: i64::from(attempts.unwrap_or(0)),
    })
}

#[cfg(test)]
#[path = "own_voice_tests.rs"]
mod tests;
