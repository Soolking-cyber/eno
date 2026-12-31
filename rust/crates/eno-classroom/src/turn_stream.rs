//! `src/lib/classroom/turn-stream.ts`; unit `shared:lib/classroom#7`, note `shared-lib_classroom-7.md`.
//!
//! One turn's answer, line by line: each sentence as the brain writes it, then its voice as it is made, then the turn as saved. The turn
//! does not depend on its reader: it is saved even when the page has left, only the voice stops. Nothing said is ever logged.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt, StreamExt};
use js_compat::{base64, number, text};
use serde::{Serialize, Serializer};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::contact_gate::may_be_spoken;
use crate::language::vietnamese_sentence;
use crate::pace::{PaceChange, VoicePace};
use crate::quiet_error::quiet_error;
use crate::reply_parts::reply_parts;
use crate::soniox_tts::VoiceStream;
use crate::tutor_ai::{BrainError, HeardAs, TutorEvent, TutorReply};

/// Voice per `pcm` line after the first: about 100 ms at 24 kHz.
pub const PCM_LINE_BYTES: usize = 4_800;

/// The language of a `say` line that is not English.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Lang {
    #[serde(rename = "vi")]
    Vi,
}

/// One JSON object a line; the route adds the line break.
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TurnLine {
    Heard {
        learner_text: String,
    },
    Say {
        part: u32,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        lang: Option<Lang>,
    },
    Pcm {
        part: u32,
        rate: f64,
        data: String,
    },
    /// `last`: the voice of the whole reply is complete, and nothing is voiced after it.
    PartEnd {
        part: u32,
        last: bool,
    },
    Drill {
        expect: String,
    },
    AudioFailed {
        part: u32,
    },
    Reply(SavedReply),
    Error {
        error: &'static str,
    },
    /// The drill of the saved reply is withdrawn.
    NoDrill,
    /// A stream without it was cut off.
    End,
}

/// The turn as saved.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedReply {
    pub seq: i32,
    pub learner_text: String,
    pub reply: String,
    /// The Vietnamese help, said before `reply`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
    pub hint: String,
    pub hint_vi: String,
    pub expect: Option<String>,
    pub heard_as: Vec<HeardAs>,
    pub seconds_left: i64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "pace_as_text"
    )]
    pub pace: Option<VoicePace>,
}

fn pace_as_text<S: Serializer>(pace: &Option<VoicePace>, to: S) -> Result<S::Ok, S::Error> {
    pace.map(|pace| match pace {
        VoicePace::Slowest => "slowest",
        VoicePace::Gentle => "gentle",
        VoicePace::Natural => "natural",
        VoicePace::Quick => "quick",
    })
    .serialize(to)
}

/// `ahead`: asked for before its turn. `boxed`: its voice made ahead failed or is late, so our own server may say it. `vi`: Vietnamese.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpeakOpts {
    pub ahead: bool,
    pub boxed: bool,
    pub vi: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeechFail {
    pub status: Option<u16>,
}

/// A sentence to its voice. The making starts with the call, not with the first poll of the answer.
pub trait Speaker: Send + Sync {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        opts: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>>;
    /// How many sentences may be voiced ahead of the one being heard; read per sentence.
    fn ahead(&self) -> usize {
        0
    }
    /// How long a line made ahead may keep its turn waiting for its first sound, in milliseconds.
    fn turn_ms(&self) -> Option<u64> {
        None
    }
    /// The same wait for a Vietnamese line.
    fn vi_turn_ms(&self) -> Option<u64> {
        None
    }
    /// The reply has moved to our own server for good: a voice made ahead elsewhere is not used.
    fn boxed(&self) -> bool {
        false
    }
}

/// The writing end of an answer's lines.
#[derive(Debug)]
pub struct LineQueue<L> {
    lines: Arc<Mutex<Option<mpsc::UnboundedSender<L>>>>,
}

impl<L> Clone for LineQueue<L> {
    fn clone(&self) -> Self {
        Self {
            lines: Arc::clone(&self.lines),
        }
    }
}

impl<L> LineQueue<L> {
    /// Ignored after `close`.
    pub fn push(&self, line: L) {
        if let Some(lines) = lock(&self.lines).as_ref() {
            // It fails when the reader is gone; the turn goes on without one.
            let _ = lines.send(line);
        }
    }

    /// What was pushed before is still read.
    pub fn close(&self) {
        lock(&self.lines).take();
    }
}

/// A queue and its one reader.
pub fn line_queue<L: Send + 'static>() -> (LineQueue<L>, BoxStream<'static, L>) {
    let (lines, mut read) = mpsc::unbounded_channel();
    let queue = LineQueue {
        lines: Arc::new(Mutex::new(Some(lines))),
    };
    (queue, stream::poll_fn(move |cx| read.poll_recv(cx)).boxed())
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A line to say. `help`: a sentence of the Vietnamese help, not of the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub vi: bool,
    pub help: bool,
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl From<String> for Said {
    fn from(text: String) -> Self {
        Self {
            text,
            vi: false,
            help: false,
        }
    }
}

struct Asked {
    voice: BoxFuture<'static, Result<VoiceStream, SpeechFail>>,
    ahead: bool,
    /// Stops this voice alone.
    own: CancellationToken,
}

struct Waiting {
    part: u32,
    said: Said,
    asked: Option<Asked>,
}

#[derive(Default)]
struct VoiceState {
    parts: u32,
    reply_failed: u32,
    closed: bool,
    drilled: bool,
    waiting: VecDeque<Waiting>,
    sending: Option<u32>,
    next: u32,
    voiced: Vec<Said>,
}

enum Job {
    Line,
    Close(Option<String>),
    Done(oneshot::Sender<()>),
}

struct Voice<L> {
    q: LineQueue<L>,
    speak: Option<Arc<dyn Speaker>>,
    gone: CancellationToken,
    state: Mutex<VoiceState>,
}

/// The voice of a reply: its sentences in the order they were said, made one at a time, or ahead as far as the speaker allows.
pub struct VoiceOf<L> {
    voice: Arc<Voice<L>>,
    jobs: mpsc::UnboundedSender<Job>,
}

impl<L: From<TurnLine> + Send + 'static> VoiceOf<L> {
    /// Without a speaker the words are shown alone. Cancelling `gone` stops the voice, never the caller's turn.
    pub fn new(q: LineQueue<L>, speak: Option<Arc<dyn Speaker>>, gone: CancellationToken) -> Self {
        let voice = Arc::new(Voice {
            q,
            speak,
            gone,
            state: Mutex::default(),
        });
        let (jobs, mut todo) = mpsc::unbounded_channel();
        let worker = Arc::clone(&voice);
        tokio::spawn(async move {
            while let Some(job) = todo.recv().await {
                match job {
                    Job::Line => worker.next_line().await,
                    Job::Close(expect) => worker.close(expect),
                    Job::Done(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        Self { voice, jobs }
    }

    /// Not voiced once the reply is closed: another line would open a new reply over it.
    pub fn say(&self, said: impl Into<Said>) {
        let mut state = lock(&self.voice.state);
        if state.closed {
            tracing::warn!("[classroom] a sentence after the reply closed — not voiced");
            return;
        }
        let part = state.parts;
        state.parts += 1;
        state.waiting.push_back(Waiting {
            part,
            said: said.into(),
            asked: None,
        });
        self.voice.ask_ahead(&mut state);
        let _ = self.jobs.send(Job::Line);
    }

    /// Nothing more will be said: after the queued sentences go the drill, when every voice of the reply was made, and the last
    /// `part-end`. Once only.
    pub fn close(&self, expect: Option<String>) {
        let mut state = lock(&self.voice.state);
        if !state.closed {
            state.closed = true;
            let _ = self.jobs.send(Job::Close(expect));
        }
    }

    /// Every sentence said so far has its voice, or none.
    pub async fn done(&self) {
        let (done, wait) = oneshot::channel();
        let _ = self.jobs.send(Job::Done(done));
        let _ = wait.await;
    }

    /// The last `part-end`, unless `close` sent it, and `end`.
    pub fn end(&self) {
        let last = {
            let state = lock(&self.voice.state);
            state.parts.checked_sub(1).filter(|_| !state.closed)
        };
        if let Some(part) = last {
            self.voice.push(TurnLine::PartEnd { part, last: true });
        }
        self.voice.push(TurnLine::End);
    }

    pub async fn finish(&self) {
        self.done().await;
        self.end();
    }

    /// Failed voices of the reply's own English lines: one of them may have carried the drill's request.
    pub fn reply_failed(&self) -> u32 {
        lock(&self.voice.state).reply_failed
    }

    /// The page was told the drill.
    pub fn drilled(&self) -> bool {
        lock(&self.voice.state).drilled
    }

    /// The sentences whose voice had started, or whose words were shown when they have none.
    fn voiced(&self) -> Vec<Said> {
        lock(&self.voice.state).voiced.clone()
    }
}

impl<L: From<TurnLine>> Voice<L> {
    fn push(&self, line: TurnLine) {
        self.q.push(line.into());
    }

    /// Asks for the next voices while the speaker allows them ahead. The line being sent, or with none the next one, is asked for as
    /// itself and not as ahead: a slow voice would otherwise cost it two waits.
    fn ask_ahead(&self, state: &mut VoiceState) {
        let Some(speak) = self.speak.as_ref().filter(|_| !self.gone.is_cancelled()) else {
            return;
        };
        let room = speak.ahead();
        let current = state.sending.unwrap_or(state.next);
        let started = state.waiting.iter().filter(|w| w.asked.is_some()).count();
        let silent = state.waiting.iter_mut().filter(|w| w.asked.is_none());
        for line in silent.take(room.saturating_sub(started)) {
            let ahead = line.part != current;
            let own = self.gone.child_token();
            let opts = SpeakOpts {
                ahead,
                boxed: false,
                vi: line.said.vi,
            };
            line.asked = Some(Asked {
                voice: speak.speak(line.said.text.clone(), own.clone(), opts),
                ahead,
                own,
            });
        }
    }

    async fn next_line(&self) {
        let line = {
            let mut state = lock(&self.state);
            let Some(line) = state.waiting.pop_front() else {
                return;
            };
            state.sending = Some(line.part);
            self.ask_ahead(&mut state);
            line
        };
        let part = line.part;
        self.send(line).await;
        let mut state = lock(&self.state);
        state.sending = None;
        state.next = part + 1;
    }

    async fn send(&self, line: Waiting) {
        let Waiting { part, said, asked } = line;
        if self.gone.is_cancelled() {
            return;
        }
        let lang = said.vi.then_some(Lang::Vi);
        self.push(TurnLine::Say {
            part,
            text: said.text.clone(),
            lang,
        });
        let Some(speak) = &self.speak else {
            lock(&self.state).voiced.push(said);
            return;
        };
        if let Err(fail) = self.sound(speak.as_ref(), part, &said, asked).await {
            if !said.help && !said.vi {
                lock(&self.state).reply_failed += 1;
            }
            tracing::warn!(
                part,
                status = fail.status,
                lang = said.vi.then_some("vi"),
                "[classroom] reply TTS failed"
            );
            self.push(TurnLine::AudioFailed { part });
            // Its words were on the screen: seen, if not heard.
            self.count_as_voiced(&said);
        }
    }

    fn count_as_voiced(&self, said: &Said) {
        if !self.gone.is_cancelled() {
            lock(&self.state).voiced.push(said.clone());
        }
    }

    async fn sound(
        &self,
        speak: &dyn Speaker,
        part: u32,
        said: &Said,
        asked: Option<Asked>,
    ) -> Result<(), SpeechFail> {
        let mut voice = match asked {
            Some(asked) => self.made_ahead(speak, said, asked).await?,
            None => self.ask(speak, said, false).await?,
        };
        let rate = voice.rate;
        let pcm = |bytes: &[u8]| TurnLine::Pcm {
            part,
            rate,
            data: base64::encode(bytes),
        };
        // The breath between two sentences is a line of its own, so that it never counts as the sentence being heard.
        if part > 0 && voice.pause_ms > 0 && !self.gone.is_cancelled() {
            self.push(pcm(&silence(bytes_of(rate, voice.pause_ms))?));
        }
        let preroll = voice.preroll_ms.map_or(0.0, |ms| bytes_of(rate, ms));
        let mut held = Vec::new();
        let mut first = true;
        while let Some(chunk) = voice.chunks.next().await {
            let chunk = chunk.map_err(|e| SpeechFail {
                status: Some(e.status),
            })?;
            if self.gone.is_cancelled() {
                return Ok(());
            }
            held.extend_from_slice(&chunk);
            let enough = if first {
                held.len() as f64 >= preroll
            } else {
                held.len() >= PCM_LINE_BYTES
            };
            if enough {
                if first {
                    self.count_as_voiced(said);
                }
                self.push(pcm(&held));
                held.clear();
                first = false;
            }
        }
        if self.gone.is_cancelled() {
            return Ok(());
        }
        if !held.is_empty() {
            if first {
                self.count_as_voiced(said);
            }
            self.push(pcm(&held));
        } else if first {
            // Not one sound: a failed voice, not a spoken one.
            return Err(SpeechFail { status: Some(502) });
        }
        self.push(TurnLine::PartEnd { part, last: false });
        Ok(())
    }

    fn ask(
        &self,
        speak: &dyn Speaker,
        said: &Said,
        boxed: bool,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        let opts = SpeakOpts {
            ahead: false,
            boxed,
            vi: said.vi,
        };
        speak.speak(said.text.clone(), self.gone.clone(), opts)
    }

    /// A voice made ahead that failed, or is still silent after its wait, is asked for once more in its turn. Not a late Vietnamese
    /// one: our own server speaks only English, and the English after it must not wait longer.
    async fn made_ahead(
        &self,
        speak: &dyn Speaker,
        said: &Said,
        asked: Asked,
    ) -> Result<VoiceStream, SpeechFail> {
        let Asked { voice, ahead, own } = asked;
        if !ahead {
            return voice.await;
        }
        if speak.boxed() {
            own.cancel();
            return self.ask(speak, said, true).await;
        }
        let wait = if said.vi {
            speak.vi_turn_ms()
        } else {
            speak.turn_ms()
        };
        let got = match wait.filter(|ms| *ms > 0) {
            Some(ms) => timeout(Duration::from_millis(ms), voice).await.ok(),
            None => Some(voice.await),
        };
        match got {
            Some(Ok(voice)) => return Ok(voice),
            Some(Err(fail)) if self.gone.is_cancelled() => return Err(fail),
            None if said.vi => {
                own.cancel();
                return Err(SpeechFail { status: Some(504) });
            }
            _ => own.cancel(),
        }
        self.ask(speak, said, true).await
    }

    fn close(&self, expect: Option<String>) {
        let mut state = lock(&self.state);
        let Some(part) = state.parts.checked_sub(1) else {
            return;
        };
        if self.gone.is_cancelled() {
            return;
        }
        if let Some(expect) = expect.filter(|e| !e.is_empty() && state.reply_failed == 0) {
            state.drilled = true;
            self.push(TurnLine::Drill { expect });
        }
        self.push(TurnLine::PartEnd { part, last: true });
    }
}

/// PCM16 mono.
fn bytes_of(rate: f64, ms: u32) -> f64 {
    number::round(rate * f64::from(ms) / 1000.0) * 2.0
}

/// The rate is what the voice's server says: a length that cannot be is a failed voice, as in Node.
fn silence(bytes: f64) -> Result<Vec<u8>, SpeechFail> {
    let mut silence = Vec::new();
    let len = bytes as usize;
    if bytes.is_nan() || bytes < 0.0 || silence.try_reserve_exact(len).is_err() {
        return Err(SpeechFail { status: None });
    }
    silence.resize(len, 0);
    Ok(silence)
}

/// The brain's whole answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub reply: TutorReply,
    pub model: String,
    pub calls: u32,
}

/// Saves the turn. None when it could not, after it gave the row back (or kept a harm flag) and logged that itself. The token is cancelled
/// once the page has left: read it when it matters, not before.
pub type Save =
    Box<dyn FnOnce(Answer, CancellationToken) -> BoxFuture<'static, Option<SavedReply>> + Send>;

/// Gives the reserved turn back.
pub type GiveUp = Box<dyn FnOnce(BrainError) -> BoxFuture<'static, ()> + Send>;

/// Withdraws the drill of the saved turn.
pub type DropDrill = Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>;

pub type OnPace = Box<dyn FnMut(PaceChange) + Send>;

pub struct StreamTurnArgs {
    pub learner_text: String,
    pub events: BoxStream<'static, Result<TutorEvent, BrainError>>,
    pub speak: Option<Arc<dyn Speaker>>,
    pub save: Save,
    pub give_up: GiveUp,
    /// Our own words for a turn flagged for harm whose reply cannot be used, and the same in Vietnamese.
    pub safety_line: String,
    pub safety_support: Option<String>,
    /// Ends the brain when the page has left.
    pub stop_brain: Option<CancellationToken>,
    /// The saved turn sets no drill after all.
    pub drop_drill: Option<DropDrill>,
    /// Called before the first sentence is voiced, and never for a flagged turn.
    pub on_pace: Option<OnPace>,
}

/// For the page that has left. Dropping it stops nothing.
#[derive(Clone, Debug)]
pub struct StopHandle {
    gone: CancellationToken,
    brain: Option<CancellationToken>,
    q: LineQueue<TurnLine>,
}

impl StopHandle {
    /// The voice and the brain stop and no line follows; the turn is still saved.
    pub fn stop(&self) {
        self.gone.cancel();
        if let Some(brain) = &self.brain {
            brain.cancel();
        }
        self.q.close();
    }
}

/// A turn being answered. It runs whether or not its lines are read; `done` when all is over.
pub struct TurnStream {
    pub lines: BoxStream<'static, TurnLine>,
    pub stop: StopHandle,
    pub done: JoinHandle<()>,
}

/// The rules of other files on the words of a reply.
#[derive(Clone, Copy)]
struct Rules {
    reply_parts: fn(&str) -> Vec<String>,
    may_be_spoken: fn(&[String], &str) -> bool,
    vietnamese_sentence: fn(&str) -> bool,
}

const RULES: Rules = Rules {
    reply_parts,
    may_be_spoken,
    vietnamese_sentence,
};

fn joined<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    texts.collect::<Vec<_>>().join(" ")
}

fn all_of(lines: &[Said]) -> String {
    joined(lines.iter().map(|l| l.text.as_str()))
}

/// The same words, whatever the white space between them.
fn is_same(said: &str, reply: &str) -> bool {
    fn words(s: &str) -> impl Iterator<Item = &str> {
        s.split(text::is_space).filter(|word| !word.is_empty())
    }
    words(said).eq(words(reply))
}

/// What the learner hears of a reply: its help, then the reply.
fn heard_of(r: &TutorReply) -> String {
    let both = [r.support.as_deref().unwrap_or_default(), &r.reply];
    joined(both.into_iter().filter(|x| !x.is_empty()))
}

fn plain_reply(reply: String, support: Option<String>) -> TutorReply {
    TutorReply {
        reply,
        support,
        hint: String::new(),
        hint_vi: String::new(),
        expect: None,
        heard_as: Vec::new(),
        safety: false,
        pace: None,
    }
}

/// Lines as said, back to the reply and its help. A Vietnamese sentence of the reply stays in the reply.
fn as_said(lines: &[Said]) -> TutorReply {
    let of = |help: bool| {
        joined(
            lines
                .iter()
                .filter(|l| l.help == help)
                .map(|l| l.text.as_str()),
        )
    };
    plain_reply(of(false), Some(of(true)).filter(|s| !s.is_empty()))
}

impl Rules {
    /// A reply that broke off, as heard. The contact gate reads all of it once more.
    fn cut_off(self, lines: &[Said]) -> TutorReply {
        if (self.may_be_spoken)(&[], &all_of(lines)) {
            as_said(lines)
        } else {
            plain_reply(String::new(), None)
        }
    }

    fn parts_of(self, reply: &str, support: Option<&str>) -> Vec<Said> {
        let help = (self.reply_parts)(support.unwrap_or_default())
            .into_iter()
            .map(|text| Said {
                text,
                vi: true,
                help: true,
            });
        let own = (self.reply_parts)(reply).into_iter().map(|text| Said {
            vi: (self.vietnamese_sentence)(&text),
            text,
            help: false,
        });
        help.chain(own).collect()
    }
}

pub fn stream_turn(args: StreamTurnArgs) -> TurnStream {
    stream_with(RULES, args)
}

/// A repeated upload of a turn already answered: the same answer again. Without a speaker the words alone.
pub fn replay_turn(saved: SavedReply, speak: Option<Arc<dyn Speaker>>) -> TurnStream {
    replay_with(RULES, saved, speak)
}

fn stream_with(rules: Rules, args: StreamTurnArgs) -> TurnStream {
    let brain = args.stop_brain.clone();
    run("classroom.turn.stream", brain, move |q, gone| {
        answer_turn(rules, args, q, gone)
    })
}

fn replay_with(rules: Rules, saved: SavedReply, speak: Option<Arc<dyn Speaker>>) -> TurnStream {
    run("classroom.turn.replay", None, move |q, gone| async move {
        let speaks = speak.is_some();
        let voice = VoiceOf::new(q.clone(), speak, gone);
        if !saved.learner_text.is_empty() {
            q.push(TurnLine::Heard {
                learner_text: saved.learner_text.clone(),
            });
        }
        let aloud = if speaks {
            rules.parts_of(&saved.reply, saved.support.as_deref())
        } else {
            Vec::new()
        };
        // Before the voice starts: this line comes first.
        q.push(TurnLine::Reply(saved));
        for part in aloud {
            voice.say(part);
        }
        voice.finish().await;
    })
}

fn run<F>(
    op: &'static str,
    brain: Option<CancellationToken>,
    work: impl FnOnce(LineQueue<TurnLine>, CancellationToken) -> F,
) -> TurnStream
where
    F: Future<Output = ()> + Send + 'static,
{
    let (q, lines) = line_queue();
    let gone = CancellationToken::new();
    let work = AssertUnwindSafe(work(q.clone(), gone.clone())).catch_unwind();
    let stop = StopHandle {
        gone,
        brain,
        q: q.clone(),
    };
    let done = tokio::spawn(async move {
        let failed = work.await.is_err();
        q.close();
        if failed {
            tracing::error!(op, "{}", quiet_error("Error", None));
        }
    });
    TurnStream { lines, stop, done }
}

/// What the brain has said by the end of its events.
#[derive(Default)]
struct Told {
    said: Vec<Said>,
    harm: bool,
    /// The reply's voice is closed: nothing after it is said or saved.
    closed: bool,
}

async fn listen(
    told: &mut Told,
    mut events: BoxStream<'static, Result<TutorEvent, BrainError>>,
    mut on_pace: Option<OnPace>,
    voice: &VoiceOf<TurnLine>,
    gone: &CancellationToken,
) -> Result<Answer, BrainError> {
    let mut answer = None;
    while let Some(event) = events.next().await {
        match event? {
            // Sentences written after the page left were never heard: neither said nor saved.
            TutorEvent::Say { text, vi, help } => {
                if !gone.is_cancelled() && !told.closed {
                    let said = Said { text, vi, help };
                    told.said.push(said.clone());
                    voice.say(said);
                }
            }
            TutorEvent::Safety { harm } => told.harm |= harm,
            TutorEvent::Pace { change } => {
                if let Some(on_pace) = on_pace.as_mut().filter(|_| !told.harm) {
                    on_pace(change);
                }
            }
            TutorEvent::Spoken { expect } => {
                if !gone.is_cancelled() && !told.harm {
                    told.closed = true;
                    voice.close(expect);
                }
            }
            TutorEvent::Final {
                reply,
                model,
                calls,
            } => {
                answer = Some(Answer {
                    reply,
                    model,
                    calls,
                });
            }
        }
    }
    let answer = answer.ok_or(own_error("classroom_no_answer"))?;
    if told.harm && !answer.reply.safety {
        return Err(BrainError {
            calls: Some(answer.calls),
            safety: true,
            ..own_error("classroom_flag_mismatch")
        });
    }
    Ok(answer)
}

const fn own_error(message: &'static str) -> BrainError {
    BrainError {
        message,
        calls: None,
        safety: false,
        status: None,
    }
}

async fn answer_turn(
    rules: Rules,
    args: StreamTurnArgs,
    q: LineQueue<TurnLine>,
    gone: CancellationToken,
) {
    let StreamTurnArgs {
        learner_text,
        events,
        speak,
        save,
        give_up,
        safety_line,
        safety_support,
        stop_brain: _,
        drop_drill,
        on_pace,
    } = args;
    let try_again = || {
        q.push(TurnLine::Error {
            error: "tutor_unavailable",
        });
        q.push(TurnLine::End);
    };
    let voice = VoiceOf::new(q.clone(), speak, gone.clone());
    q.push(TurnLine::Heard { learner_text });

    let mut told = Told::default();
    let answer = listen(&mut told, events, on_pace, &voice, &gone).await;
    let Told { said, harm, closed } = told;
    let cut_off = |lines: &[Said], calls| Answer {
        reply: rules.cut_off(lines),
        model: "cut-off".to_owned(),
        calls,
    };
    let mut answer = match answer {
        Ok(answer) => answer,
        // A harm flag is never lost with its reply: our own words, saved flagged, and a person is told.
        Err(e) if e.safety || harm => Answer {
            reply: TutorReply {
                safety: true,
                ..plain_reply(safety_line, safety_support.filter(|s| !s.is_empty()))
            },
            model: "eno-safety".to_owned(),
            calls: e.calls.unwrap_or(1),
        },
        Err(e) if !said.is_empty() => {
            if !gone.is_cancelled() {
                tracing::warn!(status = e.status, "[classroom] reply cut off mid-stream");
            }
            cut_off(&said, e.calls.unwrap_or(1))
        }
        Err(e) => {
            give_up(e).await;
            try_again();
            return;
        }
    };

    // What was heard is settled before the save, and the row says exactly that.
    voice.done().await;
    let has_left = gone.is_cancelled();
    let is_flagged = answer.reply.safety;
    let voiced = voice.voiced();
    if has_left && !is_flagged && !is_same(&all_of(&voiced), &heard_of(&answer.reply)) {
        if voiced.is_empty() {
            give_up(own_error("classroom_unheard")).await;
            return;
        }
        answer = cut_off(&voiced, answer.calls);
    } else if has_left {
        // A sentence counts from its first sound: the last one, which asks for the drill, may have been cut.
        answer.reply.expect = None;
    } else if closed && !is_flagged && !is_same(&all_of(&said), &heard_of(&answer.reply)) {
        tracing::warn!("[classroom] a closed reply differs from what was said — saved as said");
        answer.reply = as_said(&said);
        answer.model = "cut-off".to_owned();
    }
    let asks_drill = |expect: &Option<String>| expect.as_ref().is_some_and(|e| !e.is_empty());
    // Nothing after a disclosure is scored, nor a drill whose request may have had no voice.
    if is_flagged || (asks_drill(&answer.reply.expect) && voice.reply_failed() > 0) {
        answer.reply.expect = None;
    }
    // A flagged reply is spoken only after the save: whole and checked.
    let aloud = if is_flagged {
        rules.parts_of(&answer.reply.reply, answer.reply.support.as_deref())
    } else {
        Vec::new()
    };

    let saved = save(answer, gone.clone()).await;
    if saved.is_none() {
        if said.is_empty() && !is_flagged {
            try_again();
            return;
        }
        // The page was told a drill that is in no row.
        if voice.drilled() {
            q.push(TurnLine::NoDrill);
        }
    }
    let set_drill = saved.as_ref().is_some_and(|s| asks_drill(&s.expect));
    if let Some(saved) = saved {
        q.push(TurnLine::Reply(saved));
    }
    for part in aloud {
        voice.say(part);
    }
    voice.done().await;
    // A page that left after the save may not have heard the drill's request.
    if set_drill && (voice.reply_failed() > 0 || gone.is_cancelled()) {
        if let Some(drop_drill) = drop_drill {
            drop_drill().await;
        }
        q.push(TurnLine::NoDrill);
    }
    voice.end();
}

#[cfg(test)]
mod tests;
