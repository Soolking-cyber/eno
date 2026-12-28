//! `src/lib/classroom/soniox-tts.ts`; unit `shared:lib/classroom#6`, note `shared-lib_classroom-6.md`.
//!
//! The avatar's voice. Lines share a few WebSockets, kept warm while sessions talk, each line a stream of its own:
//! → `{stream_id, model, language, voice, audio_format, sample_rate, speed}`, then `{stream_id, text, text_end: true}`;
//! ← `{stream_id, audio}` …, `{stream_id, audio_end: true}`, `{stream_id, terminated: true}`, or `{stream_id, error_code}`, which ends that
//! stream only. The words are never logged; an error carries its code only.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, VecDeque},
    future::pending,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::body::Bytes;
use eno_base::log::mask_string;
use eno_core::cx::Cx;
use eno_fetch::{
    Fetch,
    socket::{Listener, Message, Talker},
};
use futures_util::{
    StreamExt,
    stream::{self, BoxStream},
};
use js_compat::{base64, json, number, text::utf16_truncate, value};
use serde::Serialize;
use serde_json::Value;
use tokio::{
    sync::{Notify, watch},
    time::{Instant, interval_at, sleep, timeout, timeout_at},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{
    azure_speech::{SpeechError, Stage},
    pace::{VoicePace, VoiceStyle},
    soniox::{SonioxConfig, soniox_config},
    speech_local::spoken_part,
    wav::encode_wav,
};

/// One line of speech as it arrives: PCM16, mono, little-endian.
pub struct VoiceStream {
    pub rate: f64,
    pub chunks: BoxStream<'static, Result<Bytes, SpeechError>>,
    /// The breath before this line when it follows another sentence of the same reply.
    pub pause_ms: u32,
    pub preroll_ms: Option<u32>,
}

/// The voice's whole wait for its first sound.
pub const TTS_BUDGET: Duration = Duration::from_secs(10);
/// The rate the page plays at.
pub const TTS_RATE: u32 = 24_000;
/// A child's whole line, as WAV: plenty for a voice, and it keeps the answer small.
const LOUD_LINE_RATE: u32 = 16_000;
/// What Soniox allows on one socket. A sixth line opens another.
const STREAMS_PER_SOCKET: usize = 5;
const MAX_SOCKETS: usize = 4;

#[derive(Clone, Copy)]
struct Times {
    open: Duration,
    /// Soniox closes a socket that is silent for 40 s.
    keep_alive: Duration,
    /// An idle socket counts against Soniox's limit too.
    idle_close: Duration,
    /// How long a stream that is over for us still counts, unless Soniox says `terminated`.
    reap: Duration,
    /// Within a line, the longest wait for its next piece.
    stall: Duration,
}

const TIMES: Times = Times {
    open: Duration::from_secs(5),
    keep_alive: Duration::from_secs(20),
    idle_close: Duration::from_secs(300),
    reap: Duration::from_secs(15),
    stall: Duration::from_secs(4),
};

const fn failed(status: u16) -> SpeechError {
    SpeechError {
        status,
        stage: Stage::Tts,
    }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Resolves when the caller stops the line; never without a token.
pub(crate) async fn stopped(cancel: Option<&CancellationToken>) {
    match cancel {
        Some(token) => token.cancelled().await,
        None => pending().await,
    }
}

/// PCM16 is whole 2-byte samples: a piece cut in the middle of one leaves its odd byte for the next.
pub(crate) fn whole_samples(carry: &mut Option<u8>, piece: &[u8]) -> Vec<u8> {
    let mut sound: Vec<u8> = carry
        .take()
        .into_iter()
        .chain(piece.iter().copied())
        .collect();
    if !sound.len().is_multiple_of(2) {
        *carry = sound.pop();
    }
    sound
}

/// What has arrived of one line. One reader.
#[derive(Default)]
struct Line {
    heard: Mutex<Heard>,
    wake: Notify,
}

#[derive(Default)]
struct Heard {
    queue: VecDeque<Vec<u8>>,
    done: bool,
    failure: Option<SpeechError>,
}

impl Line {
    fn change(&self, how: impl FnOnce(&mut Heard)) {
        how(&mut locked(&self.heard));
        self.wake.notify_one();
    }

    fn push(&self, piece: Vec<u8>) {
        self.change(|heard| heard.queue.push_back(piece));
    }

    fn end(&self) {
        self.change(|heard| heard.done = true);
    }

    fn fail(&self, error: SpeechError) {
        self.change(|heard| {
            heard.failure = Some(error);
            heard.done = true;
        });
    }

    /// Talked over: what had arrived is not played either.
    fn silence(&self) {
        self.change(|heard| {
            heard.queue.clear();
            heard.done = true;
        });
    }

    /// The next piece, None at the end. What arrived before a failure comes before it.
    async fn next(&self) -> Result<Option<Vec<u8>>, SpeechError> {
        loop {
            {
                let mut heard = locked(&self.heard);
                if let Some(piece) = heard.queue.pop_front() {
                    return Ok(Some(piece));
                }
                if heard.done {
                    return heard.failure.map_or(Ok(None), Err);
                }
            }
            self.wake.notified().await;
        }
    }

    /// All of it, once it has ended.
    async fn whole(&self) -> Result<Vec<u8>, SpeechError> {
        loop {
            {
                let mut heard = locked(&self.heard);
                if heard.done {
                    let parts: Vec<Vec<u8>> = heard.queue.drain(..).collect();
                    return heard.failure.map_or(Ok(parts.concat()), Err);
                }
            }
            self.wake.notified().await;
        }
    }
}

struct Slot {
    line: Arc<Line>,
    /// Over for us (ended, failed, cancelled), but Soniox's until its `terminated`.
    settled: Option<Instant>,
}

#[derive(Default)]
struct State {
    live: Option<Talker>,
    /// The one opening that every waiting line shares.
    opening: Option<watch::Receiver<Opened>>,
    slots: HashMap<String, Slot>,
    last_used: Option<Instant>,
}

type Opened = Option<Result<Talker, SpeechError>>;

/// One socket.
struct Link {
    http: Fetch,
    url: &'static str,
    key: String,
    times: Times,
    state: Mutex<State>,
}

impl Link {
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = locked(&self.state);
        state.slots.retain(|_, slot| {
            slot.settled
                .is_none_or(|since| since.elapsed() < self.times.reap)
        });
        state
    }

    async fn socket(self: &Arc<Self>) -> Result<Talker, SpeechError> {
        let mut opening = {
            let mut state = self.state();
            if let Some(live) = &state.live {
                return Ok(live.clone());
            }
            if let Some(opening) = &state.opening {
                opening.clone()
            } else {
                let (tell, told) = watch::channel(None);
                state.opening = Some(told.clone());
                tokio::spawn(self.clone().open(tell));
                told
            }
        };
        let opened = opening.wait_for(Option::is_some).await;
        opened
            .ok()
            .and_then(|opened| (*opened).clone())
            .unwrap_or(Err(failed(502)))
    }

    async fn open(self: Arc<Self>, tell: watch::Sender<Opened>) {
        let protocols = ["soniox-api-key", self.key.as_str()];
        let opened = timeout(self.times.open, self.http.socket(self.url, &protocols)).await;
        let opened = opened
            .map_err(|_| failed(504))
            .and_then(|opened| opened.map_err(|_| failed(502)));
        {
            let mut state = self.state();
            state.opening = None;
            state.live = opened.as_ref().ok().map(|(talker, _)| talker.clone());
        }
        match opened {
            Ok((talker, listener)) => {
                tell.send_replace(Some(Ok(talker.clone())));
                self.listen(&talker, listener).await;
            }
            Err(error) => {
                tell.send_replace(Some(Err(error)));
            }
        }
    }

    /// The life of an open socket.
    async fn listen(&self, talker: &Talker, mut listener: Listener) {
        let every = self.times.keep_alive;
        let mut tick = interval_at(Instant::now() + every, every);
        loop {
            tokio::select! {
                message = listener.next() => match message {
                    Some(message) => self.message(message),
                    None => break,
                },
                _ = tick.tick() => {
                    let mut state = self.state();
                    let idle = state.last_used.is_none_or(|at| at.elapsed() > self.times.idle_close);
                    if state.slots.is_empty() && idle {
                        state.live = None;
                        talker.close();
                        return;
                    }
                    talker.text(r#"{"keep_alive":true}"#.to_owned());
                }
            }
        }
        // Closed or broken: every stream on it that still ran has failed.
        let mut state = self.state();
        state.live = None;
        for (_, slot) in state.slots.drain() {
            if slot.settled.is_none() {
                slot.line.fail(failed(502));
            }
        }
    }

    fn message(&self, message: Message) {
        let text = match message {
            Message::Text(text) => text,
            Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        };
        let Ok(message) = json::parse(&text) else {
            return;
        };
        let is = |name| message.get(name) == Some(&Value::Bool(true));
        let id = message.get("stream_id").and_then(Value::as_str);
        let id = id.unwrap_or_default();
        let mut state = self.state();
        if is("terminated") {
            if let Some(slot) = state.slots.remove(id)
                && slot.settled.is_none()
            {
                slot.line.end();
            }
            return;
        }
        let Some(slot) = state.slots.get_mut(id) else {
            return;
        };
        if slot.settled.is_some() {
            return;
        }
        if let Some(code) = message.get("error_code") {
            slot.settled = Some(Instant::now());
            tracing::warn!(
                code = utf16_truncate(&mask_string(&value::to_text(Some(code))), 40),
                "[classroom] soniox voice refused a line"
            );
            slot.line.fail(failed(status_of(code)));
            return;
        }
        if let Some(audio) = message.get("audio").and_then(Value::as_str)
            && !audio.is_empty()
        {
            slot.line.push(base64::decode_lenient(audio));
        }
        if is("audio_end") {
            slot.settled = Some(Instant::now());
            slot.line.end();
        }
    }

    /// Sends one line that already has its slot (see [`Pool::take`]).
    async fn speak(
        self: Arc<Self>,
        line: Words,
        given_up: CancellationToken,
        cancel: Option<CancellationToken>,
    ) -> Result<Stop, SpeechError> {
        let opened = self.socket().await;
        let mut state = self.state();
        let talker = match opened {
            Ok(talker) => talker,
            Err(error) => {
                state.slots.remove(&line.id);
                return Err(error);
            }
        };
        // The socket died while it opened.
        if !state.slots.contains_key(&line.id) {
            return Err(failed(502));
        }
        // Talked over or given up while it opened: the words are never sent.
        if given_up.is_cancelled() || cancel.is_some_and(|token| token.is_cancelled()) {
            state.slots.remove(&line.id);
            return Err(failed(499));
        }
        state.last_used = Some(Instant::now());
        talker.text(line.config);
        talker.text(line.text);
        drop(state);
        Ok(Stop {
            link: self,
            id: line.id,
            talker,
        })
    }
}

/// The code of a refused line, if it is the status of an error.
fn status_of(code: &Value) -> u16 {
    code.as_f64()
        .filter(|code| (400.0..600.0).contains(code) && code.fract() == 0.0)
        .map_or(502, |code| code as u16)
}

/// Cancels a line at Soniox unless it is over; so does dropping it.
struct Stop {
    link: Arc<Link>,
    id: String,
    talker: Talker,
}

impl Stop {
    fn now(&self) {
        let mut state = self.link.state();
        if let Some(slot) = state.slots.get_mut(&self.id)
            && slot.settled.is_none()
        {
            slot.settled = Some(Instant::now());
            // The id is ours: a letter and a number.
            self.talker
                .text(format!(r#"{{"stream_id":"{}","cancel":true}}"#, self.id));
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.now();
    }
}

/// The two messages of one line.
struct Words {
    id: String,
    config: String,
    text: String,
}

#[derive(Serialize)]
struct LineConfig<'a> {
    stream_id: &'a str,
    model: &'a str,
    language: &'a str,
    voice: &'a str,
    audio_format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sample_rate: Option<u32>,
    speed: f64,
}

#[derive(Serialize)]
struct LineText<'a> {
    stream_id: &'a str,
    text: String,
    text_end: bool,
}

impl Words {
    /// `rate`: raw PCM at it; None is MP3.
    fn new(
        id: String,
        cfg: &SonioxConfig,
        text: &str,
        voice: &str,
        style: &VoiceStyle,
        rate: Option<u32>,
    ) -> Result<Self, SpeechError> {
        let config = LineConfig {
            stream_id: &id,
            model: &cfg.tts_model,
            language: style.language.as_deref().unwrap_or("en"),
            voice,
            audio_format: if rate.is_some() { "pcm_s16le" } else { "mp3" },
            sample_rate: rate,
            // Soniox takes 0.7 to 1.3; these are the steps of our own speech server.
            speed: match style.pace {
                VoicePace::Slowest => 0.82,
                VoicePace::Gentle => 0.91,
                VoicePace::Natural => 1.0,
                VoicePace::Quick => 1.12,
            },
        };
        let words = LineText {
            stream_id: &id,
            text: spoken_part(text),
            text_end: true,
        };
        Ok(Self {
            config: json::stringify(&config).map_err(|_| failed(502))?,
            text: json::stringify(&words).map_err(|_| failed(502))?,
            id,
        })
    }
}

/// The sockets of this process.
struct Pool {
    links: Mutex<Vec<Arc<Link>>>,
    lines: AtomicU64,
    times: Times,
}

static POOL: Pool = Pool::new(TIMES);

impl Pool {
    const fn new(times: Times) -> Self {
        Self {
            links: Mutex::new(Vec::new()),
            lines: AtomicU64::new(0),
            times,
        }
    }

    fn next_id(&self) -> String {
        format!("l{}", self.lines.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// A place for one more stream: on the first socket that has one, else on a new socket, else 429. It counts at once, before the socket
    /// opens, so that lines asked for together see each other. Another key or address starts sockets of its own; the old ones close
    /// themselves once they are idle.
    fn take(
        &self,
        http: &Fetch,
        cfg: &SonioxConfig,
        id: &str,
        line: &Arc<Line>,
    ) -> Result<Arc<Link>, SpeechError> {
        let mut links = locked(&self.links);
        links.retain(|link| link.url == cfg.tts && link.key == cfg.key);
        let free = links
            .iter()
            .find(|link| link.state().slots.len() < STREAMS_PER_SOCKET);
        let link = match free {
            Some(link) => link.clone(),
            None if links.len() < MAX_SOCKETS => {
                let link = Arc::new(Link {
                    http: http.clone(),
                    url: cfg.tts,
                    key: cfg.key.clone(),
                    times: self.times,
                    state: Mutex::new(State {
                        last_used: Some(Instant::now()),
                        ..State::default()
                    }),
                });
                links.push(link.clone());
                link
            }
            None => return Err(failed(429)),
        };
        let slot = Slot {
            line: line.clone(),
            settled: None,
        };
        link.state().slots.insert(id.to_owned(), slot);
        Ok(link)
    }

    async fn speak_stream(
        &self,
        http: &Fetch,
        cfg: &SonioxConfig,
        (text, voice, style): (&str, &str, &VoiceStyle),
        cancel: Option<CancellationToken>,
        first_sound: Duration,
    ) -> Result<VoiceStream, SpeechError> {
        let is_stopped = || cancel.as_ref().is_some_and(CancellationToken::is_cancelled);
        if is_stopped() {
            return Err(failed(499));
        }
        // One clock from the ask: the opening of the socket counts against the first sound.
        let asked = Instant::now();
        let id = self.next_id();
        let words = Words::new(id, cfg, text, voice, style, Some(TTS_RATE))?;
        let line = Arc::new(Line::default());
        let link = self.take(http, cfg, &words.id, &line)?;
        // Also when this future is dropped: the words must not go out after the caller has turned elsewhere.
        let given_up = CancellationToken::new();
        let _unless_answered = given_up.clone().drop_guard();
        let mut speaking = tokio::spawn(link.speak(words, given_up.clone(), cancel.clone()));
        let (status, late) = tokio::select! {
            biased;
            started = &mut speaking => {
                let stop = started.unwrap_or(Err(failed(502)))?;
                return self.listen_to(line, stop, style, cancel, first_sound.saturating_sub(asked.elapsed())).await;
            }
            () = stopped(cancel.as_ref()) => (499, "[classroom] a talked-over soniox line failed to open"),
            () = sleep(first_sound) => (504, "[classroom] a late soniox line failed to open"),
        };
        given_up.cancel();
        tokio::spawn(async move {
            // A line that slipped through is cancelled when its `Stop` is dropped here.
            if let Ok(Err(error)) = speaking.await
                && error.status != 499
            {
                tracing::warn!(status = error.status, "{late}");
            }
        });
        Err(failed(status))
    }

    /// A line that was sent: waits for its first sound.
    async fn listen_to(
        &self,
        line: Arc<Line>,
        stop: Stop,
        style: &VoiceStyle,
        cancel: Option<CancellationToken>,
        left: Duration,
    ) -> Result<VoiceStream, SpeechError> {
        let mut sound = Sound::new(line, stop, cancel);
        if sound.is_stopped() {
            return Err(failed(499));
        }
        let first = sound.next(left.max(Duration::from_millis(1))).await?;
        if first.is_none() && !sound.is_stopped() {
            return Err(failed(502));
        }
        let (loud, stall) = (style.loud, self.times.stall);
        let chunks = stream::unfold(Some((sound, first, None)), move |line| async move {
            let (mut sound, mut first, mut carry) = line?;
            loop {
                let piece = match first.take() {
                    // Talked over before the first one was taken: nothing plays.
                    Some(_) if sound.is_stopped() => return None,
                    Some(piece) => piece,
                    None => match sound.next(stall).await {
                        Ok(piece) => piece?,
                        Err(error) => return Some((Err(error), None)),
                    },
                };
                let whole = whole_samples(&mut carry, &piece);
                if !whole.is_empty() {
                    let whole = if loud { louder(&whole) } else { whole };
                    return Some((Ok(Bytes::from(whole)), Some((sound, None, carry))));
                }
            }
        });
        Ok(VoiceStream {
            rate: f64::from(TTS_RATE),
            chunks: chunks.boxed(),
            pause_ms: style.pause_ms,
            preroll_ms: None,
        })
    }

    /// The bytes as Soniox sent them: PCM at [`LOUD_LINE_RATE`] for a loud line, else MP3.
    async fn speak_line(
        &self,
        http: &Fetch,
        cfg: &SonioxConfig,
        (text, voice, style): (&str, &str, &VoiceStyle),
        budget: Duration,
    ) -> Result<Vec<u8>, SpeechError> {
        let rate = style.loud.then_some(LOUD_LINE_RATE);
        let words = Words::new(self.next_id(), cfg, text, voice, style, rate)?;
        let line = Arc::new(Line::default());
        let link = self.take(http, cfg, &words.id, &line)?;
        // Out of time before the socket opened: never sent. After: cancelled, when the `Stop` is dropped.
        let given_up = CancellationToken::new();
        let _when_done = given_up.clone().drop_guard();
        let speaking = tokio::spawn(link.speak(words, given_up, None));
        let spoken = timeout(budget, async {
            let _stop = speaking.await.unwrap_or(Err(failed(502)))?;
            line.whole().await
        });
        let bytes = spoken.await.unwrap_or(Err(failed(504)))?;
        if bytes.len() < 200 {
            return Err(failed(502));
        }
        Ok(bytes)
    }
}

/// A line that is being heard. A task beside it stops it at Soniox the moment the caller talks over it, also while nobody asks for more.
struct Sound {
    line: Arc<Line>,
    stop: Arc<Stop>,
    cancel: Option<CancellationToken>,
    _over: DropGuard,
}

impl Sound {
    fn new(line: Arc<Line>, stop: Stop, cancel: Option<CancellationToken>) -> Self {
        let stop = Arc::new(stop);
        let over = CancellationToken::new();
        if let Some(cancel) = cancel.clone() {
            let (line, stop, over) = (line.clone(), stop.clone(), over.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = cancel.cancelled() => {
                        stop.now();
                        line.silence();
                    }
                    () = over.cancelled() => {}
                }
            });
        }
        Self {
            line,
            stop,
            cancel,
            _over: over.drop_guard(),
        }
    }

    fn is_stopped(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    /// The next piece within this time; None at the end and once the caller has stopped it.
    async fn next(&mut self, within: Duration) -> Result<Option<Vec<u8>>, SpeechError> {
        let until = Instant::now() + within;
        tokio::select! {
            biased;
            () = stopped(self.cancel.as_ref()) => {
                self.stop.now();
                Ok(None)
            }
            piece = timeout_at(until, self.line.next()) => piece.unwrap_or_else(|_| {
                self.stop.now();
                Err(failed(504))
            }),
        }
    }
}

/// +6 dB for a child, with a soft knee, so that a peak bends instead of clipping. PCM16, little-endian; an odd last byte becomes 0.
fn louder(bytes: &[u8]) -> Vec<u8> {
    const GAIN: f64 = 2.0;
    const KNEE: f64 = 22_000.0;
    const ROOM: f64 = 32_767.0 - KNEE;
    let (samples, odd) = bytes.as_chunks();
    let mut out = Vec::with_capacity(bytes.len());
    for sample in samples {
        let sample = f64::from(i16::from_le_bytes(*sample)) * GAIN;
        let size = sample.abs();
        let bent = if size <= KNEE {
            size
        } else {
            KNEE + ROOM * ((size - KNEE) / ROOM).tanh()
        };
        // Within ±32767, so the cast loses nothing.
        let louder = number::round(bent.min(32_767.0).copysign(sample)) as i16;
        out.extend(louder.to_le_bytes());
    }
    out.resize(out.len() + odd.len(), 0);
    out
}

/// One line in `voice`, streamed as Soniox makes it. Answers once the first sound is in, within `first_sound`: a voice that cannot start
/// fails here. Later pieces come within 4 s each, or the line ends there with a 504. `cancel` stops it: the learner talked over the avatar.
pub async fn soniox_speak_stream(
    cx: &Cx,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    cancel: Option<CancellationToken>,
    first_sound: Duration,
) -> Result<VoiceStream, SpeechError> {
    let cfg = soniox_config(&cx.config).ok_or(failed(503))?;
    POOL.speak_stream(&cx.fetch, &cfg, (text, voice, style), cancel, first_sound)
        .await
}

/// One line in `voice`, whole: the session's opening line and the wizard's samples. MP3; a child's louder voice comes as WAV, because an MP3
/// cannot be made louder without decoding it.
pub async fn soniox_speak_line(
    cx: &Cx,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    budget: Duration,
) -> Result<Vec<u8>, SpeechError> {
    let cfg = soniox_config(&cx.config).ok_or(failed(503))?;
    let line = (text, voice, style);
    let bytes = POOL.speak_line(&cx.fetch, &cfg, line, budget).await?;
    if style.loud {
        Ok(encode_wav(&louder_samples(&bytes), LOUD_LINE_RATE))
    } else {
        Ok(bytes)
    }
}

/// The samples of a whole loud line; an odd last byte is dropped.
fn louder_samples(bytes: &[u8]) -> Vec<i16> {
    let loud = louder(bytes);
    let (samples, _) = loud.as_chunks();
    samples
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect()
}

#[cfg(test)]
#[path = "soniox_tts_tests.rs"]
mod tests;
