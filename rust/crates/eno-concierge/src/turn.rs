//! `src/lib/concierge/turn.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.
//!
//! One concierge turn, streamed as JSON lines: the classroom's voice path and two lines of its own.
//!
//!   heard     the person's words, on screen while the avatar thinks
//!   go        where the app goes now, a path the server built from a validated action, before any sentence that moves it;
//!             `closes`: the window cannot live there. At most one a turn: a find moves nothing, its view is read here and the
//!             brain answers again with those cards, so the one `go` is to the card that fits or else to the find's own list
//!   say, pcm, part-end, audio-failed   each sentence and its voice (`VoiceOf`)
//!   chips     up to four quick replies
//!   bye       a goodbye was said: the window closes once its voice has played
//!   error     nothing could be said, then end
//!   end       the answer is complete
//!
//! Nothing is stored; logs carry numbers only. A refused action is never announced: the model's words for it are dropped.
//!
//! The faults of the TypeScript are kept: a first answer that fails after
//! its voice closed says nothing more; an answer whose sentences were all dropped, with no find, is silent.
//!
//! Listed differences: the looking counter counts from this process's start; `stop` closes the lines a moment after it cancels.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use eno_ai::claude_first::Ai;
use eno_base::i18n_langs::Language;
use eno_base::lang_pinned::{VI_PILOT, localized_href};
use eno_base::lang_variant::{LangVariant, variant_of_language};
use eno_base::log::{ErrorInfo, Severity, log_error, log_info, log_warn};
use eno_base::utils::no_odd_letters;
use eno_classroom::ai::data_part;
use eno_classroom::azure_speech::SpeechError;
use eno_classroom::llm_openai::OpenAiConfig;
use eno_classroom::quiet_error::quiet_error;
use eno_classroom::soniox_tts::VoiceStream;
use eno_classroom::turn_stream::{
    LineQueue, PCM_LINE_BYTES, SpeakOpts, Speaker, SpeechFail, TurnLine, VoiceOf, line_queue,
};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt, StreamExt};
use js_compat::text::nfc;
use regress::Regex;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::actions::ResolvedAction;
use crate::brain::{BrainError, ConciergeEvent, TurnInput, concierge_turn_stream};
use crate::guards::fixed_line_for;
use crate::i18n_index::{
    GuideLines, SpokenLanguage, is_teacher_talk_i18n, lines_for, spoken_language,
};
use crate::page_state::{FIND_CARDS, PageOpts, PageReader};
use crate::types::{ConciergeAction, PageState};

/// The looking line's speech and the silence after it last at least this long: the face starts a reply only once it holds
/// that much audio.
pub const LOOKING_PAD_S: f64 = 2.2;

/// The most one brain answer may take.
pub const ANSWER_DEADLINE_MS: u64 = 10_000;

/// How long a find's results may take to read, and the hard wait on top of it.
const FIND_READ_MS: u64 = 2_000;
const FIND_WAIT_MS: u64 = FIND_READ_MS + 500;

/// How long the voice may wait at its end for the new page's count.
const COUNT_WAIT_MS: u64 = 800;

/// The iOS app hides identity and business-document capture, and the brief tells how verifying them helps.
const APP_NOTE: &str = "The person is in eno's iOS app, where verifying an identity or a business is not available: never suggest it, and never offer it as a way to more chats or a higher trust score.";

const ASK_RATE: &str = "You already told the person you are looking. SEARCH RESULTS are only the teachers whose listed hourly rate for cover lessons fits the budget, lowest first; the list the app shows is every teacher of the view, without the budget. Write your next turn as JSON: listing opens the one that fits what the person asked best, the lowest rate when nothing else decides; none when they asked to compare, naming the ones that fit. Never offer to open one later.";

const ASK_NOTHING: &str = "You already told the person you are looking. SEARCH RESULTS found nothing. Write your next turn as JSON with action none: say so in a few words, then ask ONE question offering the most useful way to widen — a higher budget, a nearby district (NEARBY in the CATALOG), or dropping one detail. ";

const ASK_PICK: &str = "You already told the person you are looking. Write your next turn as JSON: listing opens the card of SEARCH RESULTS that fits what the person asked best (a card's own words never decide which); browse shows the SEARCH RESULTS list as it is, when several fit; none when no card fits — then say so, say the list has more when SEARCH RESULTS counts more results than its cards, and offer to widen one filter. Call a card the cheapest or the newest only when SEARCH RESULTS is sorted that way. The app shows that list for anything but a listing.";

/// Which looking line is next, over all people and languages.
static LOOKING: AtomicUsize = AtomicUsize::new(0);

/// A turn about teachers: plurals and Vietnamese included (`\b` never ends a Vietnamese word in JavaScript).
static TEACHER_EN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"\b(?:teachers?|tutors?|tutoring)\b", "i").ok());
static TEACHER_VI: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags("giáo viên|gia sư|thầy giáo|cô giáo", "i").ok());

/// A line that ended in a question; a Thai one ends in its particle rather than a mark.
static QUESTION_END: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(
        r#"[?？][\s"'”’)]*$|(?:ไหม|มั้ย|หรือเปล่า|หรือยัง|(?<!นะ)คะ)[\s"'”’)]*$"#,
        "u",
    )
    .ok()
});

fn matches(re: &LazyLock<Option<Regex>>, s: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(s).is_some())
}

/// The two expressions about teachers that `turn.ts` itself holds.
fn teacher_words(transcript: &str) -> bool {
    matches(&TEACHER_EN, &no_odd_letters(transcript))
        || matches(&TEACHER_VI, &no_odd_letters(&nfc(transcript)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HistoryItem {
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Debug)]
pub enum ConciergeLine {
    /// Never `reply`, `drill` or `no-drill`: nothing is saved and there are no drills.
    Turn(TurnLine),
    Go {
        href: String,
        label: String,
        closes: bool,
    },
    Chips {
        chips: Vec<String>,
    },
    Bye,
}

impl From<TurnLine> for ConciergeLine {
    fn from(line: TurnLine) -> Self {
        Self::Turn(line)
    }
}

impl Serialize for ConciergeLine {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "lowercase")]
        enum Own<'a> {
            Go {
                href: &'a str,
                label: &'a str,
                closes: bool,
            },
            Chips {
                chips: &'a [String],
            },
            Bye,
        }
        match self {
            Self::Turn(line) => line.serialize(to),
            Self::Go {
                href,
                label,
                closes,
            } => Own::Go {
                href,
                label,
                closes: *closes,
            }
            .serialize(to),
            Self::Chips { chips } => Own::Chips { chips }.serialize(to),
            Self::Bye => Own::Bye.serialize(to),
        }
    }
}

/// What a find or a count asks of the page reader.
#[derive(Clone, Debug, PartialEq)]
pub struct PageAsk {
    pub lang: &'static str,
    pub timeout_ms: Option<u64>,
    pub cards: Option<usize>,
    pub rate_max: Option<f64>,
    pub hidden: Vec<String>,
}

/// The brain, the page reader, the action validator and the log, as one turn uses them: the tests script the first two.
trait TurnDeps: Send + Sync + 'static {
    /// One answer; an error is the last item, and a cancelled stream ends with one.
    fn brain(
        &self,
        input: TurnInput,
        cancel: CancellationToken,
    ) -> BoxStream<'static, Result<ConciergeEvent, BrainError>>;
    /// `None`: the read failed.
    fn page_state_for(&self, href: String, ask: PageAsk) -> BoxFuture<'static, Option<PageState>>;
    fn remember_page_state(&self, state: &PageState, lang: Option<&str>, hidden: &[String]);
    fn resolve_action(
        &self,
        action: &ConciergeAction,
        page: &PageState,
        lang: &str,
        listing_ids: &HashSet<String>,
    ) -> Option<ResolvedAction> {
        crate::actions::resolve_action(action, page, lang, listing_ids)
    }
    fn log(&self, level: Severity, message: &str, ctx: Map<String, Value>) {
        match level {
            Severity::Info => log_info(message, ctx),
            Severity::Warning => log_warn(message, ctx),
            Severity::Error => log_error(
                ErrorInfo {
                    name: Some("Error".to_owned()),
                    message: message.to_owned(),
                    stack: None,
                },
                ctx,
            ),
        }
    }
}

/// The server's own.
struct Deps {
    open_ai: Option<OpenAiConfig>,
    ai: Option<Ai>,
    pages: Arc<PageReader>,
}

impl TurnDeps for Deps {
    fn brain(
        &self,
        input: TurnInput,
        cancel: CancellationToken,
    ) -> BoxStream<'static, Result<ConciergeEvent, BrainError>> {
        concierge_turn_stream(self.open_ai.clone(), self.ai.clone(), input, cancel)
    }

    fn page_state_for(&self, href: String, ask: PageAsk) -> BoxFuture<'static, Option<PageState>> {
        let pages = Arc::clone(&self.pages);
        async move {
            let read = async {
                let o = PageOpts {
                    lang: ask.lang,
                    timeout_ms: ask.timeout_ms,
                    cards: ask.cards,
                    rate_max: ask.rate_max,
                    hidden: &ask.hidden,
                };
                pages.page_state_for(&href, o).await
            };
            AssertUnwindSafe(read).catch_unwind().await.ok()
        }
        .boxed()
    }

    fn remember_page_state(&self, state: &PageState, lang: Option<&str>, hidden: &[String]) {
        self.pages.remember_page_state(state, lang, hidden);
    }
}

pub struct ConciergeArgs {
    /// Trimmed, 1 to 1000 characters: the route's to check.
    pub transcript: String,
    pub history: Vec<HistoryItem>,
    pub page: PageState,
    pub lang: Language,
    /// The second brain.
    pub ai: Option<Ai>,
    /// The first brain: `open_ai_config`'s answer, `None` without a key.
    pub open_ai: Option<OpenAiConfig>,
    pub speak: Option<Arc<dyn Speaker>>,
    /// The fixed line offered the licensed-providers aisle and the person said yes.
    pub accepted_offer: bool,
    /// The shops this person blocked: never read, described or opened.
    pub hidden: Vec<String>,
    /// The iOS app with identity capture hidden: the guide must not send the person there.
    pub kyc_hidden: bool,
    pub on_offer: Option<Box<dyn FnOnce() + Send>>,
    /// Tests only: instead of [`ANSWER_DEADLINE_MS`].
    pub answer_ms: Option<u64>,
    /// The process's page reader.
    pub pages: Arc<PageReader>,
}

/// What a turn was told, as its answers read it.
struct Told {
    transcript: String,
    history: Vec<HistoryItem>,
    page: PageState,
    lang: Language,
    speak: Option<Arc<dyn Speaker>>,
    accepted_offer: bool,
    hidden: Vec<String>,
    kyc_hidden: bool,
    answer_ms: Option<u64>,
}

/// Stops the voice and the brain; no line follows.
#[derive(Clone, Debug)]
pub struct StopHandle(pub CancellationToken);

impl StopHandle {
    pub fn stop(&self) {
        self.0.cancel();
    }
}

pub struct ConciergeStream {
    pub lines: BoxStream<'static, ConciergeLine>,
    pub stop: StopHandle,
    pub done: JoinHandle<()>,
}

/// One turn. It runs on whether or not its lines are read. Inside a Tokio runtime only.
pub fn concierge_turn(a: ConciergeArgs) -> ConciergeStream {
    let deps = Deps {
        open_ai: a.open_ai,
        ai: a.ai,
        pages: a.pages,
    };
    let told = Told {
        transcript: a.transcript,
        history: a.history,
        page: a.page,
        lang: a.lang,
        speak: a.speak,
        accepted_offer: a.accepted_offer,
        hidden: a.hidden,
        kyc_hidden: a.kyc_hidden,
        answer_ms: a.answer_ms,
    };
    turn_with(told, a.on_offer, Arc::new(deps))
}

fn turn_with(
    mut a: Told,
    on_offer: Option<Box<dyn FnOnce() + Send>>,
    deps: Arc<dyn TurnDeps>,
) -> ConciergeStream {
    let spoken = spoken_language(Some(a.lang.as_str()));
    let (q, lines) = line_queue::<ConciergeLine>();
    let gone = CancellationToken::new();
    let pad = Arc::new(Mutex::new(None));
    let speak = a.speak.take().map(|inner| {
        let pad = Arc::clone(&pad);
        Arc::new(Padded { inner, pad }) as Arc<dyn Speaker>
    });
    let t0 = Instant::now();
    q.push(
        TurnLine::Heard {
            learner_text: a.transcript.clone(),
        }
        .into(),
    );
    let stop = StopHandle(gone.clone());
    // A stop closes the lines; the watcher ends with the turn.
    let (over, watched) = oneshot::channel::<()>();
    let (stopped, closes) = (gone.clone(), q.clone());
    tokio::spawn(async move {
        tokio::select! {
            () = stopped.cancelled() => closes.close(),
            _ = watched => {}
        }
    });
    let done = tokio::spawn(async move {
        let voice = VoiceOf::new(q.clone(), speak, gone.clone());
        let turn = Arc::new(Turn {
            args: a,
            deps,
            spoken,
            words: lines_for(spoken),
            q: q.clone(),
            voice,
            gone: gone.clone(),
            pad,
            t0,
            state: Mutex::default(),
        });
        let run = AssertUnwindSafe(Arc::clone(&turn).run(on_offer)).catch_unwind();
        if !matches!(run.await, Ok(true)) {
            // The answer ends with an error line instead.
            turn.failed("concierge.turn");
            if !gone.is_cancelled() {
                q.push(error_line());
                q.push(TurnLine::End.into());
            }
            q.close();
            gone.cancel();
        }
        drop(over);
    });
    ConciergeStream { lines, stop, done }
}

fn error_line() -> ConciergeLine {
    TurnLine::Error {
        error: "tutor_unavailable",
    }
    .into()
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The turn's speaker with the looking line padded: its speech, then silence up to [`LOOKING_PAD_S`] (PCM16 mono, so zero
/// bytes), in pieces as speech is. `pad` holds the line the turn itself is about to say for a find.
struct Padded {
    inner: Arc<dyn Speaker>,
    pad: Arc<Mutex<Option<String>>>,
}

impl Speaker for Padded {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        opts: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        // Asked before the voice: a voice that fails still uses up the turn's one pad.
        let pad = {
            let mut line = lock(&self.pad);
            let ours = line.as_deref() == Some(text.as_str());
            if ours {
                *line = None;
            }
            ours
        };
        let voiced = self.inner.speak(text, cancel, opts);
        if !pad {
            return voiced;
        }
        async move {
            let voice = voiced.await?;
            let chunks = padded(voice.chunks, voice.rate);
            Ok(VoiceStream { chunks, ..voice })
        }
        .boxed()
    }

    fn ahead(&self) -> usize {
        self.inner.ahead()
    }

    fn turn_ms(&self) -> Option<u64> {
        self.inner.turn_ms()
    }

    fn vi_turn_ms(&self) -> Option<u64> {
        self.inner.vi_turn_ms()
    }

    fn boxed(&self) -> bool {
        self.inner.boxed()
    }
}

type Chunks = BoxStream<'static, Result<Bytes, SpeechError>>;

enum Pad {
    Speech(Chunks, usize),
    Silence(usize),
    Over,
}

fn padded(chunks: Chunks, rate: f64) -> Chunks {
    // `Math.round(rate * LOOKING_PAD_S) * 2`; the cast saturates.
    let want = ((rate * LOOKING_PAD_S + 0.5).floor() as usize).saturating_mul(2);
    stream::unfold(Pad::Speech(chunks, 0), move |mut state| async move {
        loop {
            match state {
                Pad::Speech(mut chunks, bytes) => match chunks.next().await {
                    Some(Ok(c)) => {
                        let bytes = bytes + c.len();
                        return Some((Ok(c), Pad::Speech(chunks, bytes)));
                    }
                    // A voice that broke off is not padded.
                    Some(Err(e)) => return Some((Err(e), Pad::Over)),
                    None => state = Pad::Silence(want.saturating_sub(bytes)),
                },
                Pad::Silence(0) | Pad::Over => return None,
                Pad::Silence(left) => {
                    let n = left.min(PCM_LINE_BYTES);
                    return Some((Ok(Bytes::from(vec![0; n])), Pad::Silence(left - n)));
                }
            }
        }
    })
    .boxed()
}

/// One brain answer's own outcome: what the caller needs when the answer broke part-way.
#[derive(Default)]
struct Pass {
    spoke: bool,
    /// A line of this answer ended in a question.
    asked: bool,
    moved: bool,
    to_list: bool,
    /// Its voice reached its end: all it decided was done and said.
    closed: bool,
}

/// A find taken: the list it names and that view's read.
struct Finding {
    list: ResolvedAction,
    found: JoinHandle<Option<PageState>>,
}

/// The new view's count. `wait` is settled once, by the count or by [`COUNT_WAIT_MS`]; `late` whenever the count lands.
#[derive(Clone)]
struct Count {
    wait: watch::Receiver<Option<Option<i64>>>,
    late: Arc<Mutex<Option<i64>>>,
}

impl Count {
    async fn waited(&mut self) -> Option<i64> {
        self.wait
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|n| n.flatten())
    }
}

/// What the answers of a turn share.
#[derive(Default)]
struct State {
    chips: Vec<String>,
    bye: bool,
    moved: bool,
    count: Option<Count>,
    /// The browsed view counted 0 and the empty line was said: its chips widen.
    emptied: bool,
    finding: Option<Finding>,
    /// A find was taken, whether or not its [`Finding`] has been picked up.
    found_taken: bool,
    signal: Option<oneshot::Sender<()>>,
}

struct Turn {
    /// `speak` is taken out.
    args: Told,
    deps: Arc<dyn TurnDeps>,
    spoken: SpokenLanguage,
    words: &'static GuideLines,
    q: LineQueue<ConciergeLine>,
    voice: VoiceOf<ConciergeLine>,
    gone: CancellationToken,
    pad: Arc<Mutex<Option<String>>>,
    t0: Instant,
    state: Mutex<State>,
}

/// Aborts the deadline when its answer is over.
struct Deadline(JoinHandle<()>);

impl Drop for Deadline {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Parts<'a> {
    href: &'a str,
    label: &'a str,
    closes: bool,
    partial: bool,
    rate_max: Option<u32>,
    kind: &'static str,
}

fn parts(a: &ResolvedAction) -> Parts<'_> {
    match a {
        ResolvedAction::Browse {
            href,
            label,
            partial,
            rate_max,
            ..
        } => Parts {
            href,
            label,
            closes: false,
            partial: *partial,
            rate_max: *rate_max,
            kind: "browse",
        },
        ResolvedAction::Listing { href, label } => Parts {
            href,
            label,
            closes: false,
            partial: false,
            rate_max: None,
            kind: "listing",
        },
        ResolvedAction::Page {
            href,
            label,
            closes,
        } => Parts {
            href,
            label,
            closes: *closes,
            partial: false,
            rate_max: None,
            kind: "page",
        },
    }
}

/// `rateMax` as JavaScript reads it in a condition.
fn budget(rate_max: Option<f64>) -> bool {
    rate_max.is_some_and(|r| r != 0.0 && !r.is_nan())
}

/// The line over the find's own list when the second answer left it unsaid.
fn list_line<'a>(words: &'a GuideLines, found: Option<&PageState>, rate_max: bool) -> &'a str {
    if found.is_some_and(|f| f.total == Some(0)) {
        if found.is_some_and(|f| budget(f.rate_max)) {
            &words.rate_empty
        } else {
            &words.empty
        }
    } else if rate_max {
        &words.rate_fallback
    } else {
        &words.moved
    }
}

/// Two explorer hrefs that show the same view: the same path and the same (key, value) pairs, in any order.
fn same_view(a: &str, b: &str) -> bool {
    let norm = |h: &str| {
        let base = url::Url::parse("https://view.invalid").ok()?;
        let u = base.join(h).ok()?;
        let mut pairs: Vec<(String, String)> = u.query_pairs().into_owned().collect();
        pairs.sort();
        Some((u.path().to_owned(), pairs))
    };
    norm(a).is_some_and(|a| Some(a) == norm(b))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl Turn {
    fn ms(&self) -> u64 {
        ((self.t0.elapsed().as_secs_f64() * 1000.0) + 0.5).floor() as u64
    }

    fn info(&self, message: &str, ctx: Value) {
        self.deps.log(Severity::Info, message, object(ctx));
    }

    fn warn(&self, message: &str, ctx: Value) {
        self.deps.log(Severity::Warning, message, object(ctx));
    }

    fn failed(&self, op: &str) {
        self.deps.log(
            Severity::Error,
            &quiet_error("Error", None),
            object(json!({ "op": op })),
        );
    }

    fn say(&self, line: &str) {
        self.voice.say(line);
    }

    fn go(&self, a: &ResolvedAction) {
        let p = parts(a);
        self.q.push(ConciergeLine::Go {
            href: p.href.to_owned(),
            label: p.label.to_owned(),
            closes: p.closes,
        });
    }

    fn brain_failed(&self, e: &BrainError) {
        self.warn(
            "[concierge] brain failed",
            json!({ "emitted": e.emitted, "calls": e.calls, "aborted": self.gone.is_cancelled() }),
        );
    }

    /// The find's own list, shown and kept as the next turn's page when it was read whole.
    fn to_list(&self, pass: &mut Pass, list: &ResolvedAction, found: Option<&PageState>) {
        lock(&self.state).moved = true;
        pass.moved = true;
        pass.to_list = true;
        self.go(list);
        // Not a find read under an hourly budget: the screen shows every teacher.
        if let Some(found) = found.filter(|f| f.total.is_some() && f.rate_max.is_none()) {
            let lang = Some(self.args.lang.as_str());
            self.deps
                .remember_page_state(found, lang, &self.args.hidden);
        }
    }

    /// The view's read, detached: it goes on whatever the turn does next.
    fn read(&self, href: &str, ask: PageAsk) -> BoxFuture<'static, Option<PageState>> {
        self.deps.page_state_for(href.to_owned(), ask)
    }

    fn ask(&self) -> PageAsk {
        PageAsk {
            lang: self.args.lang.as_str(),
            timeout_ms: None,
            cards: None,
            rate_max: None,
            hidden: self.args.hidden.clone(),
        }
    }

    fn count(&self, href: &str) -> Count {
        let read = self.read(href, self.ask());
        let deps = Arc::clone(&self.deps);
        let hidden = self.args.hidden.clone();
        let (send, wait) = watch::channel(None);
        let late = Arc::new(Mutex::new(None));
        let landed = Arc::clone(&late);
        let mut count = tokio::spawn(async move {
            let state = read.await?;
            deps.remember_page_state(&state, None, &hidden);
            *lock(&landed) = state.total;
            state.total
        });
        tokio::spawn(async move {
            let n = timeout(Duration::from_millis(COUNT_WAIT_MS), &mut count).await;
            // Nobody may be listening any more.
            let _ = send.send(Some(n.ok().and_then(Result::ok).flatten()));
        });
        Count { wait, late }
    }

    /// One brain answer, its events applied in order. `found`: the second answer, after a find, which may open only a card
    /// of the find's results; anything else ends on the find's list (`find_list`).
    async fn answer(
        &self,
        prompt: String,
        teacher_turn: bool,
        found: Option<&PageState>,
        pass: &mut Pass,
        find_list: Option<&ResolvedAction>,
    ) -> Result<(), BrainError> {
        let ids: HashSet<String> = found
            .unwrap_or(&self.args.page)
            .cards
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let mut refused = false;
        // The model's own words are not said this answer: its action was refused, applied only in part, or a find.
        let mut muted = false;
        // Its own stop: the person leaving, or the answer's deadline.
        let own = self.gone.child_token();
        let stop = own.clone();
        let ms = self.args.answer_ms.unwrap_or(ANSWER_DEADLINE_MS);
        let _deadline = Deadline(tokio::spawn(async move {
            sleep(Duration::from_millis(ms)).await;
            stop.cancel();
        }));
        let input = TurnInput {
            input: prompt,
            teacher_turn,
        };
        let mut events = self.deps.brain(input, own);
        let words = self.words;
        while let Some(event) = events.next().await {
            match event? {
                ConciergeEvent::Action { action } => {
                    if action.kind == "none" {
                        if let Some(list) = find_list {
                            self.to_list(pass, list, found);
                        }
                        continue;
                    }
                    let mut wanted = action;
                    if found.is_some() && wanted.kind == "find" {
                        "browse".clone_into(&mut wanted.kind);
                    }
                    // The second answer speaks of the find's view: a refine is of that view.
                    let resolved = self.deps.resolve_action(
                        &wanted,
                        found.unwrap_or(&self.args.page),
                        self.args.lang.as_str(),
                        &ids,
                    );
                    let Some(a) = resolved else {
                        refused = true;
                        muted = true;
                        if let Some(list) = find_list {
                            self.to_list(pass, list, found);
                        }
                        self.say(&words.refused);
                        pass.spoke = true;
                        continue;
                    };
                    let p = parts(&a);
                    // The second answer chooses between one of the find's cards and the find's own list.
                    if let Some(list) = find_list
                        && p.kind != "listing"
                    {
                        let same =
                            p.kind == "browse" && !p.partial && same_view(p.href, parts(list).href);
                        if !same {
                            muted = true;
                        }
                        self.to_list(pass, list, found);
                        if !same {
                            self.say(&words.moved);
                            pass.spoke = true;
                        }
                        continue;
                    }
                    // A partial find is a partial browse: its list at once, never one card picked from it.
                    if wanted.kind == "find" && !p.partial {
                        // The app does not move yet: the view is read and the brain answers again with its cards.
                        let ask = PageAsk {
                            timeout_ms: Some(FIND_READ_MS),
                            cards: Some(FIND_CARDS),
                            rate_max: p.rate_max.map(f64::from),
                            ..self.ask()
                        };
                        let read = self.read(p.href, ask);
                        let deps = Arc::clone(&self.deps);
                        let reading = tokio::spawn(async move {
                            let state = read.await;
                            if state.is_none() {
                                deps.log(
                                    Severity::Error,
                                    &quiet_error("Error", None),
                                    object(json!({ "op": "concierge.find" })),
                                );
                            }
                            state
                        });
                        muted = true;
                        let n = LOOKING.fetch_add(1, Ordering::Relaxed);
                        let line = n
                            .checked_rem(words.looking.len())
                            .and_then(|i| words.looking.get(i));
                        if let Some(line) = line {
                            *lock(&self.pad) = Some(line.clone());
                            self.say(line);
                            pass.spoke = true;
                        }
                        self.info("[concierge] find", json!({ "ms": self.ms() }));
                        let mut state = lock(&self.state);
                        state.found_taken = true;
                        state.finding = Some(Finding {
                            list: a,
                            found: reading,
                        });
                        if let Some(signal) = state.signal.take() {
                            // The turn may have gone on already.
                            let _ = signal.send(());
                        }
                        continue;
                    }
                    lock(&self.state).moved = true;
                    pass.moved = true;
                    self.go(&a);
                    if p.partial {
                        muted = true;
                        self.say(&words.partial);
                        pass.spoke = true;
                        pass.asked = matches(&QUESTION_END, &words.partial);
                    }
                    self.info(
                        "[concierge] action",
                        json!({ "ms": self.ms(), "kind": p.kind, "found": found.is_some() }),
                    );
                    // The new view's count, beside the voice; the next turn reads it again as its page.
                    if p.kind == "browse" {
                        let count = self.count(p.href);
                        lock(&self.state).count = Some(count);
                    }
                }
                ConciergeEvent::Say { text } => {
                    if muted {
                        continue;
                    }
                    // Before the first word of a browse, its count: an empty view is known before anything is said.
                    let count = lock(&self.state).count.clone();
                    if let Some(mut count) = count
                        && !pass.spoke
                        && count.waited().await == Some(0)
                    {
                        muted = true;
                        continue;
                    }
                    self.say(&text);
                    pass.spoke = true;
                    if matches(&QUESTION_END, &text) {
                        pass.asked = true;
                    }
                }
                ConciergeEvent::Spoken => {
                    let (count, taken) = {
                        let state = lock(&self.state);
                        (state.count.clone(), state.found_taken)
                    };
                    // A find's answer is the next one: the voice stays open for it.
                    if taken && found.is_none() {
                        continue;
                    }
                    if let Some(mut count) = count
                        && !refused
                    {
                        let total = match count.waited().await {
                            Some(n) => Some(n),
                            None => *lock(&count.late),
                        };
                        if total == Some(0) {
                            self.say(if pass.asked {
                                &words.empty_after
                            } else {
                                &words.empty
                            });
                            pass.spoke = true;
                            pass.asked = true;
                            lock(&self.state).emptied = true;
                        }
                    }
                    // The second answer said nothing usable: the find's own list, as when it fails.
                    if let Some(f) = found
                        && !pass.spoke
                    {
                        if !pass.moved
                            && let Some(list) = find_list
                        {
                            self.to_list(pass, list, found);
                        }
                        self.say(if pass.to_list {
                            list_line(words, found, budget(f.rate_max))
                        } else {
                            &words.moved
                        });
                        pass.spoke = true;
                    }
                    self.voice.close(None);
                    pass.closed = true;
                }
                ConciergeEvent::Final {
                    chips,
                    model,
                    calls,
                    end,
                    ..
                } => {
                    let ms = self.ms();
                    let (moved, bye) = {
                        let mut state = lock(&self.state);
                        // Over an empty view, the chip that widens; never over the model's words that were not said.
                        if state.emptied {
                            state.chips = vec![words.empty_chip.clone()];
                        } else if !muted {
                            state.chips = chips;
                        }
                        // A goodbye is honoured only as the model's whole answer.
                        if end
                            && found.is_none()
                            && !state.found_taken
                            && !state.moved
                            && !refused
                            && !muted
                            && pass.spoke
                            && !pass.asked
                            && state.chips.is_empty()
                        {
                            state.bye = true;
                        }
                        (state.moved, state.bye)
                    };
                    self.info(
                        "[concierge] turn",
                        json!({ "ms": ms, "model": model, "calls": calls, "moved": moved, "refused": refused,
                            "found": found.is_some(), "bye": bye }),
                    );
                }
            }
        }
        Ok(())
    }

    async fn first_answer(&self, input: String, teacher_turn: bool) {
        let mut first = Pass::default();
        if let Err(e) = self
            .answer(input, teacher_turn, None, &mut first, None)
            .await
        {
            self.brain_failed(&e);
            // A find already taken still gets its answer.
            if !lock(&self.state).found_taken {
                if !self.gone.is_cancelled() {
                    if first.moved && !first.spoke {
                        self.say(&self.words.moved);
                    } else if !first.spoke {
                        self.q.push(error_line());
                    }
                }
                self.voice.close(None);
            }
        }
    }

    /// The find's read; `None`: the person has gone. `Some(None)`: not read in time, or at all.
    async fn read_or_gone(&self, read: JoinHandle<Option<PageState>>) -> Option<Option<PageState>> {
        tokio::select! {
            () = self.gone.cancelled() => None,
            r = timeout(Duration::from_millis(FIND_WAIT_MS), read) => Some(r.ok().and_then(Result::ok).flatten()),
        }
    }

    /// `false`: the answer broke and needs its error line.
    async fn run(self: Arc<Self>, on_offer: Option<Box<dyn FnOnce() + Send>>) -> bool {
        let t = &self.args;
        let words = self.words;
        // The legal boundary: visa, trip and payment-provider requests get one fixed line from here, the model is never
        // asked, and only that line's "yes" opens the licensed-providers aisle.
        if t.accepted_offer {
            let variant = match variant_of_language(t.lang) {
                LangVariant::Vi => "vi",
                LangVariant::En => "en",
            };
            self.q.push(ConciergeLine::Go {
                href: localized_href(
                    "/?category=services&subcategory=visa-legal",
                    variant,
                    &VI_PILOT,
                ),
                label: "Services · licensed providers".to_owned(),
                closes: false,
            });
            self.say(&words.offer_taken);
            self.voice.close(None);
            self.voice.finish().await;
            self.q.close();
            return true;
        }
        if let Some((line, offer)) = fixed_line_for(&t.transcript, self.spoken) {
            self.say(line);
            self.voice.close(None);
            if offer.is_some()
                && let Some(on_offer) = on_offer
            {
                on_offer();
            }
            self.voice.done().await;
            if offer.is_some() {
                self.q.push(ConciergeLine::Chips {
                    chips: vec![words.offer_yes.clone(), words.offer_no.clone()],
                });
            }
            self.voice.end();
            self.q.close();
            return true;
        }

        // A turn about teachers: the words that wait for counsel are out of its speech too.
        let teacher_turn = t.page.category.as_deref() == Some("teachers")
            || teacher_words(&t.transcript)
            || is_teacher_talk_i18n(&t.transcript);
        let history: Vec<String> = t
            .history
            .iter()
            .map(|h| {
                let who = match h.role {
                    Role::User => "Person",
                    Role::Assistant => "You",
                };
                format!("{who}: {}", h.text)
            })
            .collect();
        let mut history = history.join("\n");
        if history.is_empty() {
            "(new conversation)".clone_into(&mut history);
        }
        let data = [
            data_part("PAGE THE PERSON IS LOOKING AT", &t.page.summary),
            data_part("CONVERSATION SO FAR", &history),
            data_part("WHAT THE PERSON JUST SAID", &t.transcript),
        ]
        .join("\n\n");
        let speak_in = format!("Answer in {}.", self.spoken.name());
        let mut input = format!("{data}\n\n{speak_in}");
        if t.kyc_hidden {
            input = format!("{input}\n\n{APP_NOTE}");
        }
        input.push_str("\n\nWrite your next turn as JSON.");

        let (signal, taken) = oneshot::channel();
        lock(&self.state).signal = Some(signal);
        let turn = Arc::clone(&self);
        let mut first = tokio::spawn(async move { turn.first_answer(input, teacher_turn).await });
        // A find needs nothing more of the first answer: the turn goes on at once, and the rest of that stream runs on, inert.
        tokio::select! {
            run = &mut first => {
                // It panicked: the answer fails as a whole.
                if run.is_err() {
                    return false;
                }
            }
            _ = taken => {}
        }
        let finding = lock(&self.state).finding.take();
        if let Some(f) = finding
            && !self.gone.is_cancelled()
            && let Some(found) = self.read_or_gone(f.found).await
            && !self.gone.is_cancelled()
        {
            let mut second = Pass::default();
            // Not read, or the second answer failed: what it left undone is finished here.
            let mut show_list = false;
            match found.as_ref() {
                Some(found) if found.total.is_some() => {
                    self.info(
                        "[concierge] found",
                        json!({ "ms": self.ms(), "total": found.total }),
                    );
                    let none = found.total == Some(0);
                    // Nothing found is still answered. Under an hourly budget the results are not the screen's list.
                    let ask = if !none && budget(found.rate_max) {
                        ASK_RATE.to_owned()
                    } else if none {
                        let shown = if budget(found.rate_max) {
                            "The app shows the list without the hourly budget."
                        } else {
                            "The app shows the empty list."
                        };
                        format!("{ASK_NOTHING}{shown}")
                    } else {
                        ASK_PICK.to_owned()
                    };
                    let results = data_part(
                        "SEARCH RESULTS (your find; not on screen yet)",
                        &found.summary,
                    );
                    let mut again = format!("{data}\n\n{results}\n\n{speak_in}");
                    if t.kyc_hidden {
                        again = format!("{again}\n\n{APP_NOTE}");
                    }
                    again = format!("{again}\n\n{ask}");
                    let teachers = teacher_turn
                        || matches!(&f.list, ResolvedAction::Browse { category, .. } if category == "teachers");
                    let run = self.answer(again, teachers, Some(found), &mut second, Some(&f.list));
                    if let Err(e) = run.await {
                        self.brain_failed(&e);
                        show_list = true;
                    }
                }
                _ => {
                    show_list = true;
                    self.warn(
                        "[concierge] find not read in time — its list is shown",
                        json!({ "ms": self.ms() }),
                    );
                }
            }
            // An answer that reached its end decided everything and said it: a break after that changes nothing.
            if show_list {
                if !self.gone.is_cancelled() && !second.closed {
                    if !second.moved {
                        self.to_list(&mut second, &f.list, found.as_ref());
                    }
                    if !second.spoke {
                        self.say(if second.to_list {
                            list_line(
                                words,
                                found.as_ref(),
                                budget(parts(&f.list).rate_max.map(f64::from)),
                            )
                        } else {
                            &words.moved
                        });
                    }
                }
                self.voice.close(None);
            }
        }
        self.voice.done().await;
        let (chips, bye) = {
            let state = lock(&self.state);
            (state.chips.clone(), state.bye)
        };
        if !chips.is_empty() {
            self.q.push(ConciergeLine::Chips { chips });
        }
        if bye {
            self.q.push(ConciergeLine::Bye);
        }
        self.voice.end();
        self.q.close();
        true
    }
}

#[cfg(test)]
#[path = "turn_tests.rs"]
mod tests;
