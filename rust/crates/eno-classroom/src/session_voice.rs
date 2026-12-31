//! `src/lib/classroom/session-voice.ts`; unit `shared:lib/classroom#5`, note `shared-lib_classroom-5.md`.
//!
//! Who speaks each line: Soniox first, eno's own speech server ("the box") behind it. `guide`: the voice guide's lines,
//! which the box may also say in Vietnamese. `first`: the box first, Soniox for what it cannot say (no caller now). Everything kept here (rests, broken voices, made lines) lives in one process: make one [`SessionVoice`].
//!
//! The work runs in tasks of its own: a caller who leaves stops neither a line nor the count of a failure.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use eno_core::cx::Cx;
use futures_util::future::BoxFuture;
use futures_util::stream;
use futures_util::{FutureExt, StreamExt};
use indexmap::IndexMap;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use crate::azure_speech::{SpeechError, Stage};
use crate::pace::{VoicePace, VoiceStyle};
use crate::soniox::soniox_config;
use crate::soniox_tts::{self, VoiceStream, soniox_speak_line, soniox_speak_stream};
use crate::speech_local::{
    LocalSpeechConfig, SynthOpts, local_speech_config, synthesize, synthesize_stream,
};
use crate::turn_stream::{SpeakOpts, Speaker, SpeechFail};
use crate::voices::{TutorVoice, Voice, default_voice, voice_for};

#[cfg(test)]
mod tests;

/// How long a line may wait for Soniox's first sound before the box takes it, when the box can.
pub const SONIOX_FIRST_SOUND_MS: u64 = 3_000;
/// After a failure of Soniox the box speaks this long before Soniox is tried again.
pub const SONIOX_REST_MS: u64 = 60_000;
/// Sentences voiced ahead of the one being heard, on Soniox.
pub const SONIOX_AHEAD: usize = 2;
/// A free voice on the box sounds in about 0.1 s: silence past this is a slow or stuck box.
pub const BOX_FIRST_SOUND_MS: u64 = 1_500;
/// How much of a Vietnamese line of the box is held before its first sound goes out. `VI_HOLD_S` in the box's `server.py` is the same.
pub const VI_PREROLL_MS: u32 = 350;
/// After the box fails the guide's lines go straight to Soniox this long.
pub const BOX_REST_MS: u64 = 60_000;
/// How long Soniox may take for a whole line; also the usual wait of [`SessionVoice::speak_line`].
pub const LINE_MAKE_MS: u64 = 30_000;

const SONIOX_FIRST_SOUND: Duration = Duration::from_millis(SONIOX_FIRST_SOUND_MS);
const SONIOX_REST: Duration = Duration::from_millis(SONIOX_REST_MS);
const BOX_FIRST_SOUND: Duration = Duration::from_millis(BOX_FIRST_SOUND_MS);
const BOX_REST: Duration = Duration::from_millis(BOX_REST_MS);
const LINE_MAKE: Duration = Duration::from_millis(LINE_MAKE_MS);
/// A line can carry what a learner said: it is let go after this, asked for again or not.
const LINE_KEEP: Duration = Duration::from_secs(10 * 60);
const LINE_KEEP_MAX: usize = 200;
const BROKEN: Duration = Duration::from_secs(10 * 60);
const BROKEN_MAX: usize = 200;
/// Bounds a line made by an older voice after the speech server is rebuilt.
const GUIDE_KEEP: Duration = Duration::from_secs(24 * 60 * 60);
const GUIDE_KEEP_MAX: usize = 20;
/// A caller who waits as long as Soniox may take hears Soniox's own time-out, not its own: in TypeScript that timer starts first.
const LINE_MAKE_GRACE: Duration = Duration::from_millis(50);

const GUIDE_LINE: SynthOpts = SynthOpts {
    busy_retry: Some(false),
    guide: true,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct BoxOpts {
    pub busy_retry: Option<bool>,
    /// The voice guide's lines: the box stands behind Soniox in Vietnamese too, and each line is marked as a guide's there.
    pub guide: bool,
    /// The box first for a line it can say. No caller since 2026-12-31, as in the TypeScript.
    pub first: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum VoiceRef<'a> {
    Id(&'a str),
    Tutor(&'a TutorVoice),
    /// The mascot's, which no picker lists.
    Voice(&'static Voice),
}

/// Read for every attempt: the pace changes inside a reply.
pub type StyleFn = Arc<dyn Fn() -> VoiceStyle + Send + Sync>;

/// The two voices and the list of them, so that a test can count the calls.
pub trait Engines: Send + Sync {
    /// The voice a saved id speaks with; an unknown one is the first voice of the list.
    fn voice(&self, id: &str) -> &'static Voice;
    fn soniox_set_up(&self) -> bool;
    fn box_config(&self) -> Option<LocalSpeechConfig>;
    /// `first_sound`: None is Soniox's own long wait.
    fn soniox_stream<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        first_sound: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>>;
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        budget: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>>;
    fn box_stream<'a>(
        &'a self,
        cfg: &'a LocalSpeechConfig,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>>;
    fn box_line<'a>(
        &'a self,
        cfg: &'a LocalSpeechConfig,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>>;
}

/// Soniox and the box themselves.
struct Live {
    cx: Cx,
}

impl Engines for Live {
    fn voice(&self, id: &str) -> &'static Voice {
        // The voice for no nationality is the first of the list.
        voice_for(id).unwrap_or_else(|| default_voice(None))
    }

    fn soniox_set_up(&self) -> bool {
        soniox_config(&self.cx.config).is_some()
    }

    fn box_config(&self) -> Option<LocalSpeechConfig> {
        local_speech_config(&self.cx.config)
    }

    fn soniox_stream<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        first_sound: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        let wait = first_sound.unwrap_or(soniox_tts::TTS_BUDGET);
        Box::pin(soniox_speak_stream(
            &self.cx,
            text,
            voice,
            style,
            Some(cancel),
            wait,
        ))
    }

    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        budget: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        Box::pin(async move {
            let audio = soniox_speak_line(&self.cx, text, voice, style, budget).await?;
            Ok(Bytes::from(audio))
        })
    }

    fn box_stream<'a>(
        &'a self,
        cfg: &'a LocalSpeechConfig,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        Box::pin(async move {
            synthesize_stream(&self.cx, cfg, text, voice, style, Some(cancel), &opts).await
        })
    }

    fn box_line<'a>(
        &'a self,
        cfg: &'a LocalSpeechConfig,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        Box::pin(async move {
            let audio = synthesize(&self.cx, cfg, text, voice, style, opts).await?;
            Ok(Bytes::from(audio))
        })
    }
}

/// A voice as spoken. `stock` is set when `soniox` is the teacher's own cloned voice: the Soniox voice that stands behind it.
#[derive(Clone)]
struct Spoken {
    id: &'static str,
    soniox: String,
    stock: Option<&'static str>,
}

/// Everything that shapes the audio of a whole line. The pauses are not in Soniox's key: it is not asked for them.
#[derive(Clone, PartialEq, Eq, Hash)]
struct LineKey {
    soniox: String,
    pace: VoicePace,
    loud: bool,
    lang: String,
    text: String,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct GuideKey {
    voice: &'static str,
    pace: VoicePace,
    loud: bool,
    gap_ms: u32,
    lang: String,
    text: String,
}

/// A whole line being made or made; every asker shares the one make.
type Made = watch::Receiver<Option<Result<Bytes, SpeechError>>>;

struct Line {
    /// Tells this make from a later one of the same line.
    make: u64,
    at: Instant,
    made: Made,
}

/// A teacher's own voice that refused a line; a flag of its own for its Vietnamese, so that never moves its English to the stock voice.
#[derive(Clone, PartialEq, Eq, Hash)]
struct OwnVoice {
    own: String,
    vi: bool,
}

#[derive(Default)]
struct State {
    makes: u64,
    lines: IndexMap<LineKey, Line>,
    guide_lines: IndexMap<GuideKey, Line>,
    broken_until: IndexMap<OwnVoice, Instant>,
    soniox_rest_until: Option<Instant>,
    slow_lines: u32,
    /// Per language: the box's English and its Vietnamese are separate voices.
    box_rest_until: HashMap<String, Instant>,
    box_slow: HashMap<String, u32>,
}

impl State {
    fn next_make(&mut self) -> u64 {
        self.makes += 1;
        self.makes
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoxMiss {
    Busy,
    Refused,
    Slow,
    Down,
    Unsupported,
}

impl BoxMiss {
    fn of(status: u16) -> Self {
        match status {
            404 => Self::Unsupported,
            503 => Self::Busy,
            401 | 403 => Self::Down,
            400..=499 => Self::Refused,
            _ => Self::Down,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Refused => "refused",
            Self::Slow => "slow",
            Self::Down => "down",
            Self::Unsupported => "unsupported",
        }
    }
}

fn no_voice(status: u16) -> SpeechError {
    SpeechError {
        status,
        stage: Stage::Tts,
    }
}

/// A refusal of the voice, not of Soniox.
fn voice_problem(e: &SpeechError) -> bool {
    matches!(e.status, 404 | 409 | 503)
}

fn lang_of(style: &VoiceStyle) -> &str {
    style.language.as_deref().unwrap_or("en")
}

fn up_from(until: Option<&Instant>) -> bool {
    until.is_none_or(|until| Instant::now() >= *until)
}

/// Starts the work and lets it end, whoever still waits. As in an async function of TypeScript, all up to its first wait is done when this
/// returns: two lines asked for one after the other reach the engine in that order. So never call it with the state locked.
fn run<T: Send + 'static>(
    work: impl Future<Output = Result<T, SpeechError>> + Send + 'static,
) -> impl Future<Output = Result<T, SpeechError>> + Send + 'static {
    let mut work = Box::pin(work);
    let first = AssertUnwindSafe(|| work.as_mut().now_or_never());
    let started = match catch_unwind(first) {
        // The task polls it again at once, with a waker that counts.
        Ok(None) => Err(tokio::spawn(work)),
        Ok(Some(done)) => Ok(done),
        // As a task that panics.
        Err(_) => Ok(Err(no_voice(502))),
    };
    async move {
        match started {
            Ok(done) => done,
            Err(task) => task.await.unwrap_or_else(|_| Err(no_voice(502))),
        }
    }
}

/// One make for all who wait on `tx`. `then` keeps the books before any of them sees the result.
fn share(
    tx: watch::Sender<Option<Result<Bytes, SpeechError>>>,
    work: impl Future<Output = Result<Bytes, SpeechError>> + Send + 'static,
    then: impl FnOnce(&Result<Bytes, SpeechError>) + Send + 'static,
) {
    let work = run(work);
    tokio::spawn(async move {
        let result = work.await;
        then(&result);
        tx.send_replace(Some(result));
    });
}

async fn heard(mut made: Made) -> Result<Bytes, SpeechError> {
    let result = made.wait_for(Option::is_some).await;
    match result.as_deref() {
        Ok(Some(result)) => result.clone(),
        _ => Err(no_voice(502)),
    }
}

/// As `setTimeout`, which waits a millisecond at least: a line that is there already is always heard.
async fn time_out(wait: Duration) {
    sleep(wait.max(Duration::from_millis(1))).await;
}

/// The line within `wait`, or None: slow, not failed.
async fn in_time(made: Made, wait: Duration) -> Result<Option<Bytes>, SpeechError> {
    let wait = if wait >= LINE_MAKE {
        wait + LINE_MAKE_GRACE
    } else {
        wait
    };
    tokio::select! {
        biased;
        audio = heard(made) => audio.map(Some),
        () = time_out(wait) => Ok(None),
    }
}

/// One per process: a rest that one session causes holds for all.
#[derive(Clone)]
pub struct SessionVoice {
    engines: Arc<dyn Engines>,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for SessionVoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionVoice").finish_non_exhaustive()
    }
}

impl SessionVoice {
    #[must_use]
    pub fn new(cx: Cx) -> Self {
        Self::with(Arc::new(Live { cx }))
    }

    #[must_use]
    pub fn with(engines: Arc<dyn Engines>) -> Self {
        Self {
            engines,
            state: Arc::default(),
        }
    }

    /// Never held across an await.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts making a whole line for an ask that is about to come. The guide's is made on the box, on Soniox only when the box cannot.
    pub fn warm_line(&self, text: &str, voice: VoiceRef<'_>, style: &VoiceStyle, opts: BoxOpts) {
        if text.is_empty() {
            return;
        }
        let v = self.voice_of(voice);
        let cfg = self.box_for(style, opts).filter(|_| opts.first);
        if let Some(cfg) = cfg
            && self.box_up(lang_of(style))
        {
            let made = self.guide_box_whole(cfg, text, &v, style);
            let (this, text, style) = (self.clone(), text.to_owned(), style.clone());
            tokio::spawn(async move {
                if heard(made).await.is_err() && this.soniox_up() {
                    this.make_ahead(&text, &v, &style);
                }
            });
        } else if self.soniox_up() {
            self.make_ahead(text, &v, style);
        }
    }

    /// One line as base64: MP3, or WAV for a child's louder voice. An error: the words go without the voice.
    pub async fn speak_line(
        &self,
        text: &str,
        voice: VoiceRef<'_>,
        style: &VoiceStyle,
        wait: Duration,
        opts: BoxOpts,
    ) -> Result<String, SpeechError> {
        let v = self.voice_of(voice);
        let cfg = self.box_for(style, opts);
        let (this, text, style) = (self.clone(), text.to_owned(), style.clone());
        let audio = run(async move {
            match cfg {
                Some(cfg) if opts.first => this.guide_line(cfg, &text, &v, &style, wait).await,
                cfg => this.lesson_line(cfg, &text, &v, &style, wait, opts).await,
            }
        });
        Ok(js_compat::base64::encode(&audio.await?))
    }

    /// The voice for one turn's sentences. None when neither Soniox nor the box is set up: the words still reach the screen.
    pub fn speaker_for(
        &self,
        voice: VoiceRef<'_>,
        style: StyleFn,
        opts: BoxOpts,
    ) -> Option<Arc<dyn Speaker>> {
        let v = self.voice_of(voice);
        let now = style();
        let cfg = self.box_for(&now, opts);
        if cfg.is_none() && !self.engines.soniox_set_up() {
            return None;
        }
        let voices = self.clone();
        Some(match cfg {
            Some(cfg) if opts.first => Arc::new(GuideSpeaker {
                voices,
                v,
                style,
                cfg,
                lang: lang_of(&now).to_owned(),
                on_soniox: Arc::default(),
            }),
            cfg => Arc::new(LessonSpeaker {
                voices,
                v,
                style,
                cfg,
                opts,
                boxed: Arc::default(),
            }),
        })
    }

    /// A withdrawn voice: every kept line made in it goes at once.
    pub fn forget_voice_lines(&self, own: &str) {
        let mut state = self.state();
        state.lines.retain(|key, _| key.soniox != own);
        state.broken_until.retain(|key, _| key.own != own);
    }

    /// A tutor's own voice while it is in use and not broken here, else the stock voice.
    fn voice_of(&self, voice: VoiceRef<'_>) -> Spoken {
        let (stock, own) = match voice {
            VoiceRef::Id(id) => (self.engines.voice(id), None),
            VoiceRef::Tutor(tutor) => (self.engines.voice(&tutor.stock), tutor.own.as_deref()),
            VoiceRef::Voice(voice) => (voice, None),
        };
        match own.filter(|own| !own.is_empty() && !self.broken(own, false)) {
            Some(own) => Spoken {
                id: stock.id,
                soniox: own.to_owned(),
                stock: Some(stock.soniox),
            },
            None => Spoken {
                id: stock.id,
                soniox: stock.soniox.to_owned(),
                stock: None,
            },
        }
    }

    /// The box speaks English, and Vietnamese for the guide alone. Nothing else ever goes there.
    fn box_for(&self, style: &VoiceStyle, opts: BoxOpts) -> Option<LocalSpeechConfig> {
        match lang_of(style) {
            "en" => self.engines.box_config(),
            "vi" if opts.first || opts.guide => self.engines.box_config(),
            _ => None,
        }
    }

    fn broken(&self, own: &str, vi: bool) -> bool {
        let key = OwnVoice {
            own: own.to_owned(),
            vi,
        };
        let mut state = self.state();
        let Some(until) = state.broken_until.get(&key) else {
            return false;
        };
        if Instant::now() < *until {
            return true;
        }
        state.broken_until.shift_remove(&key);
        false
    }

    fn mark_broken(&self, own: &str, vi: bool) {
        let key = OwnVoice {
            own: own.to_owned(),
            vi,
        };
        {
            let mut state = self.state();
            state.broken_until.insert(key, Instant::now() + BROKEN);
            if state.broken_until.len() > BROKEN_MAX {
                state.broken_until.shift_remove_index(0);
            }
        }
        tracing::warn!(
            "[classroom] a teacher's own voice refused a line — the stock voice speaks for now"
        );
    }

    fn soniox_up(&self) -> bool {
        self.engines.soniox_set_up() && up_from(self.state().soniox_rest_until.as_ref())
    }

    /// Soniox itself in trouble (the key, the credit, its server) rests it for everyone; so do two slow lines in a row. One line refused on its
    /// own falls back alone.
    fn soniox_failed(&self, e: &SpeechError, what: &'static str) {
        let status = e.status;
        let rest = {
            let mut state = self.state();
            state.slow_lines = if status == 504 {
                state.slow_lines + 1
            } else {
                0
            };
            let rest = matches!(status, 401..=403)
                || (status >= 500 && status != 504)
                || state.slow_lines >= 2;
            if rest {
                state.soniox_rest_until = Some(Instant::now() + SONIOX_REST);
                state.slow_lines = 0;
            }
            rest
        };
        if rest {
            tracing::warn!(
                what,
                status,
                "[classroom] soniox voice failed — the box speaks for a minute"
            );
        } else {
            tracing::warn!(
                what,
                status,
                "[classroom] soniox missed a line — the box says it"
            );
        }
    }

    fn box_up(&self, lang: &str) -> bool {
        up_from(self.state().box_rest_until.get(lang))
    }

    fn box_answered(&self, lang: &str) {
        self.state().box_slow.insert(lang.to_owned(), 0);
    }

    /// A miss of a guide line. Busy and refused rest nothing; down, a language the box does not speak, or two slow lines in a row rest that
    /// language for every guide speaker. Lessons never read it.
    fn box_missed(&self, miss: BoxMiss, what: &'static str, lang: &str) {
        let rest = {
            let mut state = self.state();
            let slow = match miss {
                BoxMiss::Slow => state.box_slow.get(lang).copied().unwrap_or(0) + 1,
                _ => 0,
            };
            let rest = matches!(miss, BoxMiss::Down | BoxMiss::Unsupported) || slow >= 2;
            if rest {
                let until = Instant::now() + BOX_REST;
                state.box_rest_until.insert(lang.to_owned(), until);
            }
            state
                .box_slow
                .insert(lang.to_owned(), if rest { 0 } else { slow });
            rest
        };
        let kind = miss.name();
        if rest {
            tracing::warn!(
                what,
                kind,
                lang,
                "[concierge] the box failed — Soniox speaks for a minute"
            );
        } else {
            tracing::warn!(
                what,
                kind,
                lang,
                "[concierge] the box missed a line — Soniox says it"
            );
        }
    }

    /// Soniox's whole line, kept a while for the next ask.
    fn soniox_whole(&self, text: &str, v: &Spoken, style: &VoiceStyle) -> Made {
        let key = line_key(text, v, style);
        let now = Instant::now();
        let mut state = self.state();
        state.lines.retain(|_, line| now - line.at < LINE_KEEP);
        if let Some(line) = state.lines.get(&key) {
            return line.made.clone();
        }
        let make = state.next_make();
        let (tx, made) = watch::channel(None);
        let line = Line {
            make,
            at: now,
            made: made.clone(),
        };
        state.lines.insert(key.clone(), line);
        if state.lines.len() > LINE_KEEP_MAX {
            state.lines.shift_remove_index(0);
        }
        drop(state);
        let (this, text, v, style) = (self.clone(), text.to_owned(), v.clone(), style.clone());
        let (books, failed) = (self.clone(), key.clone());
        share(
            tx,
            async move { this.make_soniox_line(&text, &v, &style).await },
            move |result| {
                if result.is_err() {
                    books.let_go(&failed, make);
                }
            },
        );
        let this = self.clone();
        tokio::spawn(async move {
            sleep(LINE_KEEP).await;
            this.let_go(&key, make);
        });
        made
    }

    fn let_go(&self, key: &LineKey, make: u64) {
        let mut state = self.state();
        if state.lines.get(key).is_some_and(|line| line.make == make) {
            state.lines.shift_remove(key);
        }
    }

    /// Kept under the own voice even when the stock voice said it.
    async fn make_soniox_line(
        &self,
        text: &str,
        v: &Spoken,
        style: &VoiceStyle,
    ) -> Result<Bytes, SpeechError> {
        let engines = &self.engines;
        let audio = engines.soniox_line(text, &v.soniox, style, LINE_MAKE).await;
        match (audio, v.stock) {
            (Err(e), Some(stock)) if voice_problem(&e) => {
                self.mark_broken(&v.soniox, false);
                engines.soniox_line(text, stock, style, LINE_MAKE).await
            }
            (audio, _) => audio,
        }
    }

    /// A line made or being made, never a new one.
    fn kept_soniox_line(&self, text: &str, v: &Spoken, style: &VoiceStyle) -> Option<Made> {
        let state = self.state();
        let line = state.lines.get(&line_key(text, v, style))?;
        (line.at.elapsed() < LINE_KEEP).then(|| line.made.clone())
    }

    /// Nobody waits: a failure is only logged, it rests nothing.
    fn make_ahead(&self, text: &str, v: &Spoken, style: &VoiceStyle) {
        let made = self.soniox_whole(text, v, style);
        tokio::spawn(async move {
            if let Err(e) = heard(made).await {
                tracing::warn!(
                    status = e.status,
                    "[classroom] soniox line made ahead failed"
                );
            }
        });
    }

    async fn lesson_line(
        &self,
        cfg: Option<LocalSpeechConfig>,
        text: &str,
        v: &Spoken,
        style: &VoiceStyle,
        wait: Duration,
        opts: BoxOpts,
    ) -> Result<Bytes, SpeechError> {
        if self.soniox_up() {
            match in_time(self.soniox_whole(text, v, style), wait).await {
                Ok(Some(audio)) => return Ok(audio),
                // Slow, not failed: nothing rests and the line goes on being made for the next ask.
                Ok(None) if cfg.is_none() => return Err(no_voice(504)),
                Ok(None) => {}
                Err(e) => {
                    self.soniox_failed(&e, "line");
                    if cfg.is_none() {
                        return Err(e);
                    }
                }
            }
            let wait = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
            tracing::warn!(
                waitMs = wait,
                "[classroom] soniox line not ready in time — the box says this one"
            );
        }
        let cfg = cfg.ok_or(no_voice(503))?;
        let opts = SynthOpts {
            busy_retry: opts.busy_retry,
            guide: opts.guide,
        };
        self.engines.box_line(&cfg, text, v.id, style, opts).await
    }

    /// The guide's opening: the box's, kept; Soniox's only when the box failed it or rests. A box line merely slow is not made twice.
    async fn guide_line(
        &self,
        cfg: LocalSpeechConfig,
        text: &str,
        v: &Spoken,
        style: &VoiceStyle,
        wait: Duration,
    ) -> Result<Bytes, SpeechError> {
        let start = Instant::now();
        let ready = self.kept_soniox_line(text, v, style);
        let on_box = if self.box_up(lang_of(style)) {
            Some(self.guide_box_whole(cfg, text, v, style))
        } else {
            self.kept_guide_line(text, v, style)
        };
        if let Some(on_box) = on_box {
            match first_audio(on_box, ready, wait).await {
                FirstAudio::Heard(audio) => return Ok(audio),
                FirstAudio::BoxFailed => {}
                FirstAudio::Late => return Err(no_voice(504)),
            }
        }
        if !self.soniox_up() {
            return Err(no_voice(503));
        }
        let left = wait.saturating_sub(start.elapsed());
        match in_time(self.soniox_whole(text, v, style), left).await {
            Ok(audio) => audio.ok_or(no_voice(504)),
            Err(e) => {
                self.soniox_failed(&e, "line");
                Err(e)
            }
        }
    }

    /// The box's line kept for this text, never a new make.
    fn kept_guide_line(&self, text: &str, v: &Spoken, style: &VoiceStyle) -> Option<Made> {
        let state = self.state();
        let line = state.guide_lines.get(&guide_key(text, v, style))?;
        (line.at.elapsed() < GUIDE_KEEP).then(|| line.made.clone())
    }

    /// The guide's own words, the same for every visitor: no visitor's words come through here.
    fn guide_box_whole(
        &self,
        cfg: LocalSpeechConfig,
        text: &str,
        v: &Spoken,
        style: &VoiceStyle,
    ) -> Made {
        let key = guide_key(text, v, style);
        let mut state = self.state();
        if let Some(line) = state.guide_lines.get(&key)
            && line.at.elapsed() < GUIDE_KEEP
        {
            return line.made.clone();
        }
        let make = state.next_make();
        let (tx, made) = watch::channel(None);
        let line = Line {
            make,
            at: Instant::now(),
            made: made.clone(),
        };
        state.guide_lines.insert(key.clone(), line);
        if state.guide_lines.len() > GUIDE_KEEP_MAX {
            state.guide_lines.shift_remove_index(0);
        }
        drop(state);
        let (this, text, id, style) = (self.clone(), text.to_owned(), v.id, style.clone());
        let books = self.clone();
        share(
            tx,
            async move {
                let engines = &this.engines;
                engines.box_line(&cfg, &text, id, &style, GUIDE_LINE).await
            },
            move |result| books.guide_line_made(&key, make, result),
        );
        made
    }

    /// Counted once for a make, not for each who waits. A line made is the box answering: it ends a run of slow lines.
    fn guide_line_made(&self, key: &GuideKey, make: u64, result: &Result<Bytes, SpeechError>) {
        let Err(e) = result else {
            return self.box_answered(&key.lang);
        };
        {
            let mut state = self.state();
            let same = |line: &Line| line.make == make;
            if state.guide_lines.get(key).is_some_and(same) {
                state.guide_lines.shift_remove(key);
            }
        }
        self.box_missed(BoxMiss::of(e.status), "line", &key.lang);
    }

    /// One guide line on the box with its first sound read here; None is a miss. An error only when the visitor talked over it: nobody waits
    /// for any voice then, and nothing rests.
    async fn guide_box_line(
        &self,
        cfg: &LocalSpeechConfig,
        text: &str,
        v: &Spoken,
        style: &VoiceStyle,
        cancel: &CancellationToken,
    ) -> Result<Option<VoiceStream>, SpeechError> {
        if cancel.is_cancelled() {
            return Err(no_voice(499));
        }
        let lang = lang_of(style);
        let own = cancel.child_token();
        let first_sound = async {
            let asked = self
                .engines
                .box_stream(cfg, text, v.id, style, own.clone(), GUIDE_LINE);
            let mut made = asked.await?;
            let first = made.chunks.next().await.transpose()?;
            Ok::<_, SpeechError>(first.map(|first| (first, made)))
        };
        // Dropping what was asked for lets the box's stream go.
        let got = tokio::select! {
            biased;
            got = first_sound => got,
            () = sleep(BOX_FIRST_SOUND) => Ok(None),
        };
        if cancel.is_cancelled() {
            return Err(no_voice(499));
        }
        let miss = match got {
            Ok(Some((first, made))) => {
                self.box_answered(lang);
                let chunks = stream::iter([Ok(first)]).chain(made.chunks);
                return Ok(Some(VoiceStream {
                    chunks: chunks.boxed(),
                    preroll_ms: (lang == "vi").then_some(VI_PREROLL_MS),
                    ..made
                }));
            }
            Ok(None) => BoxMiss::Slow,
            Err(e) => BoxMiss::of(e.status),
        };
        own.cancel();
        self.box_missed(miss, "stream", lang);
        Ok(None)
    }

    /// A stream of Soniox that started ends a run of slow lines.
    async fn soniox_stream(
        &self,
        text: &str,
        voice: &str,
        style: &VoiceStyle,
        cancel: &CancellationToken,
        first_sound: Option<Duration>,
    ) -> Result<VoiceStream, SpeechError> {
        let asked = self
            .engines
            .soniox_stream(text, voice, style, cancel.clone(), first_sound);
        let voiced = asked.await?;
        self.state().slow_lines = 0;
        Ok(voiced)
    }
}

fn line_key(text: &str, v: &Spoken, style: &VoiceStyle) -> LineKey {
    LineKey {
        soniox: v.soniox.clone(),
        pace: style.pace,
        loud: style.loud,
        lang: lang_of(style).to_owned(),
        text: text.to_owned(),
    }
}

fn guide_key(text: &str, v: &Spoken, style: &VoiceStyle) -> GuideKey {
    GuideKey {
        voice: v.id,
        pace: style.pace,
        loud: style.loud,
        gap_ms: style.gap_ms,
        lang: lang_of(style).to_owned(),
        text: text.to_owned(),
    }
}

enum FirstAudio {
    Heard(Bytes),
    /// Nothing to hear, and the box has failed the line.
    BoxFailed,
    /// Nothing to hear yet; the box is still at it.
    Late,
}

/// The first of the two lines to give audio within `wait`. With both there already, Soniox's: TypeScript hears the box's one step later.
async fn first_audio(on_box: Made, ready: Option<Made>, wait: Duration) -> FirstAudio {
    let mut box_failed = false;
    let mut ready_open = ready.is_some();
    let on_soniox = async {
        match ready {
            Some(ready) => heard(ready).await,
            None => std::future::pending().await,
        }
    };
    let late = time_out(wait);
    tokio::pin!(on_soniox, late);
    let on_box = heard(on_box);
    tokio::pin!(on_box);
    while ready_open || !box_failed {
        tokio::select! {
            biased;
            audio = &mut on_soniox, if ready_open => match audio {
                Ok(audio) => return FirstAudio::Heard(audio),
                Err(_) => ready_open = false,
            },
            audio = &mut on_box, if !box_failed => match audio {
                Ok(audio) => return FirstAudio::Heard(audio),
                Err(_) => box_failed = true,
            },
            () = &mut late => break,
        }
    }
    if box_failed {
        FirstAudio::BoxFailed
    } else {
        FirstAudio::Late
    }
}

/// Soniox first; the box for the line in its turn that Soniox cannot say.
#[derive(Clone)]
struct LessonSpeaker {
    voices: SessionVoice,
    v: Spoken,
    style: StyleFn,
    cfg: Option<LocalSpeechConfig>,
    opts: BoxOpts,
    /// The guide's reply was spoken by our own server once: its other voice says the rest too, one voice an answer.
    boxed: Arc<AtomicBool>,
}

impl LessonSpeaker {
    async fn say(
        &self,
        text: &str,
        cancel: &CancellationToken,
        o: SpeakOpts,
    ) -> Result<VoiceStream, SpeechError> {
        if o.vi {
            return self.vietnamese(text, cancel, o.ahead).await;
        }
        // Its turn came after a voice made ahead failed: the box says it at once.
        let boxed = self.boxed();
        if !o.ahead && (o.boxed || boxed) && self.cfg.is_some() {
            return self.on_box(text, cancel).await;
        }
        if self.voices.soniox_up() && !boxed {
            // A line asked for ahead may queue behind the one being heard: that is never Soniox being slow.
            let budget = (self.cfg.is_some() && !o.ahead).then_some(SONIOX_FIRST_SOUND);
            let e = match self.on_soniox(text, cancel, budget).await {
                Ok(voiced) => return Ok(voiced),
                Err(e) => e,
            };
            // Talked over: nobody waits for this line.
            if cancel.is_cancelled() {
                return Err(e);
            }
            // Nor does a guide's line missing its short wait rest Soniox for the lessons.
            let guide = self.opts.guide && self.cfg.is_some();
            if !((o.ahead || guide) && e.status == 504) {
                self.voices.soniox_failed(&e, "stream");
            }
            // A line asked for ahead is asked for again in its turn: the box only ever makes the line being heard.
            if self.cfg.is_none() || o.ahead {
                return Err(e);
            }
        }
        if o.ahead {
            return Err(no_voice(503));
        }
        self.on_box(text, cancel).await
    }

    /// The teacher's own voice while it holds; once it refused a line, the stock voice, for this line too.
    async fn on_soniox(
        &self,
        text: &str,
        cancel: &CancellationToken,
        budget: Option<Duration>,
    ) -> Result<VoiceStream, SpeechError> {
        let (voices, v) = (&self.voices, &self.v);
        let ask = async |voice: &str| {
            let style = (self.style)();
            voices
                .soniox_stream(text, voice, &style, cancel, budget)
                .await
        };
        let Some(stock) = v.stock else {
            return ask(&v.soniox).await;
        };
        if voices.broken(&v.soniox, false) {
            return ask(stock).await;
        }
        match ask(&v.soniox).await {
            Err(e) if voice_problem(&e) && !cancel.is_cancelled() => {
                voices.mark_broken(&v.soniox, false);
                ask(stock).await
            }
            voiced => voiced,
        }
    }

    async fn on_box(
        &self,
        text: &str,
        cancel: &CancellationToken,
    ) -> Result<VoiceStream, SpeechError> {
        let cfg = self.cfg.as_ref().ok_or(no_voice(503))?;
        let opts = SynthOpts {
            busy_retry: self.opts.busy_retry,
            guide: self.opts.guide,
        };
        let (engines, style) = (&self.voices.engines, (self.style)());
        let made = engines
            .box_stream(cfg, text, self.v.id, &style, cancel.clone(), opts)
            .await?;
        // From its first sound: a server that answers and then says nothing keeps no reply.
        let chunks = if self.opts.guide {
            let boxed = Arc::clone(&self.boxed);
            let heard = made.chunks.inspect(move |chunk| {
                if chunk.is_ok() {
                    boxed.store(true, Ordering::Relaxed);
                }
            });
            heard.boxed()
        } else {
            made.chunks
        };
        // The box's Vietnamese comes in bursts: some of it is held before the first sound.
        let hold = (lang_of(&style) == "vi").then_some(VI_PREROLL_MS);
        Ok(VoiceStream {
            preroll_ms: hold.or(made.preroll_ms),
            chunks,
            ..made
        })
    }

    /// One line of the tutor's Vietnamese help: Soniox only, the box speaks English. A refused voice or a slow line rests nothing, and the run
    /// of slow English lines is left alone.
    async fn vietnamese(
        &self,
        text: &str,
        cancel: &CancellationToken,
        ahead: bool,
    ) -> Result<VoiceStream, SpeechError> {
        let (voices, v) = (&self.voices, &self.v);
        let style = VoiceStyle {
            language: Some("vi".to_owned()),
            ..(self.style)()
        };
        if !voices.soniox_up() {
            return Err(no_voice(503));
        }
        let budget = (!ahead).then_some(SONIOX_FIRST_SOUND);
        let ask = |voice| {
            let engines = &voices.engines;
            engines.soniox_stream(text, voice, &style, cancel.clone(), budget)
        };
        let own = v
            .stock
            .filter(|_| !voices.broken(&v.soniox, false) && !voices.broken(&v.soniox, true));
        let voiced = match own {
            None => ask(v.stock.unwrap_or(&v.soniox)).await,
            Some(stock) => match ask(&v.soniox).await {
                Err(e) if voice_problem(&e) && !cancel.is_cancelled() => {
                    voices.mark_broken(&v.soniox, true);
                    ask(stock).await
                }
                voiced => voiced,
            },
        };
        if let Err(e) = &voiced
            && matches!(e.status, 401..=403 | 502)
            && !cancel.is_cancelled()
        {
            voices.soniox_failed(e, "stream-vi");
        }
        voiced
    }
}

impl Speaker for LessonSpeaker {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        opts: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        let this = self.clone();
        spoken(async move { this.say(&text, &cancel, opts).await })
    }

    fn ahead(&self) -> usize {
        if self.voices.soniox_up() && !self.boxed() {
            SONIOX_AHEAD
        } else {
            0
        }
    }

    fn boxed(&self) -> bool {
        self.boxed.load(Ordering::Relaxed)
    }

    fn turn_ms(&self) -> Option<u64> {
        self.cfg.is_some().then_some(SONIOX_FIRST_SOUND_MS)
    }

    fn vi_turn_ms(&self) -> Option<u64> {
        Some(SONIOX_FIRST_SOUND_MS)
    }
}

/// One reply of the voice guide. A miss of the box moves the rest of the reply to Soniox: one voice an answer.
#[derive(Clone)]
struct GuideSpeaker {
    voices: SessionVoice,
    v: Spoken,
    style: StyleFn,
    cfg: LocalSpeechConfig,
    /// Fixed for a speaker: a reply is in one language.
    lang: String,
    on_soniox: Arc<AtomicBool>,
}

impl GuideSpeaker {
    async fn say(
        &self,
        text: &str,
        cancel: &CancellationToken,
        o: SpeakOpts,
    ) -> Result<VoiceStream, SpeechError> {
        let voices = &self.voices;
        if o.ahead {
            if !voices.soniox_up() {
                return Err(no_voice(503));
            }
            let voiced = self.on_soniox(text, cancel, None).await;
            if let Err(e) = &voiced
                && e.status != 504
                && !cancel.is_cancelled()
            {
                voices.soniox_failed(e, "stream");
            }
            return voiced;
        }
        // Also for a line whose voice made ahead failed: the box answers at once or not at all.
        let mut tried = false;
        if (o.boxed || !self.on_soniox.load(Ordering::Relaxed)) && voices.box_up(&self.lang) {
            tried = true;
            if let Some(voiced) = self.on_box(text, cancel).await? {
                return Ok(voiced);
            }
        }
        self.on_soniox.store(true, Ordering::Relaxed);
        if voices.soniox_up() {
            let budget = voices.box_up(&self.lang).then_some(SONIOX_FIRST_SOUND);
            let e = match self.on_soniox(text, cancel, budget).await {
                Ok(voiced) => return Ok(voiced),
                Err(e) => e,
            };
            if cancel.is_cancelled() {
                return Err(e);
            }
            // Missing the short wait says nothing about Soniox for the lessons.
            if !(budget.is_some() && e.status == 504) {
                voices.soniox_failed(&e, "stream");
            }
            if voices.box_up(&self.lang)
                && let Some(voiced) = self.on_box(text, cancel).await?
            {
                return Ok(voiced);
            }
            return Err(e);
        }
        if !tried
            && voices.box_up(&self.lang)
            && let Some(voiced) = self.on_box(text, cancel).await?
        {
            return Ok(voiced);
        }
        Err(no_voice(503))
    }

    async fn on_soniox(
        &self,
        text: &str,
        cancel: &CancellationToken,
        first_sound: Option<Duration>,
    ) -> Result<VoiceStream, SpeechError> {
        let style = (self.style)();
        self.voices
            .soniox_stream(text, &self.v.soniox, &style, cancel, first_sound)
            .await
    }

    async fn on_box(
        &self,
        text: &str,
        cancel: &CancellationToken,
    ) -> Result<Option<VoiceStream>, SpeechError> {
        let style = (self.style)();
        self.voices
            .guide_box_line(&self.cfg, text, &self.v, &style, cancel)
            .await
    }
}

impl Speaker for GuideSpeaker {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        opts: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        let this = self.clone();
        spoken(async move { this.say(&text, &cancel, opts).await })
    }

    fn ahead(&self) -> usize {
        if self.on_soniox.load(Ordering::Relaxed) && self.voices.soniox_up() {
            SONIOX_AHEAD
        } else {
            0
        }
    }

    fn turn_ms(&self) -> Option<u64> {
        Some(SONIOX_FIRST_SOUND_MS)
    }
}

fn spoken(
    say: impl Future<Output = Result<VoiceStream, SpeechError>> + Send + 'static,
) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
    let voiced = run(say);
    Box::pin(async move {
        voiced.await.map_err(|e| SpeechFail {
            status: Some(e.status),
        })
    })
}
