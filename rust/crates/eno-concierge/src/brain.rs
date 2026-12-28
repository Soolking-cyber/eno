//! `src/lib/concierge/brain.ts`; unit `area:concierge#2`, note `area-concierge-2.md`.
//!
//! One strict JSON answer a turn, `{action, say, chips, end}` in that order, read while it is written: the action moves the app while the
//! first sentence is voiced. OpenAI is asked first, then the second brain, and only while nothing went out: a second brain could move the
//! app somewhere else or contradict what was said. No sentence leaves before the action, so a refused action is never announced.
//!
//! The error texts are for a developer: `turn.rs` logs only whether something went out and how many brains were asked.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::VecDeque;
use std::sync::LazyLock;
use std::time::Duration;

use eno_ai::claude_first::{Ai, CallOpts, GenRequest};
use eno_base::gemini_model::GEMINI_MODEL;
use eno_classroom::llm_openai::{OpenAiConfig, StreamReq, stream_json};
use eno_classroom::tutor_ai::HEDGE_FIRST_MS;
use futures_util::stream::{self, BoxStream, StreamExt, TryStreamExt};
use js_compat::{json, segment, text};
use regress::Regex;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

use crate::brief::{concierge_instructions, concierge_schema, gemini_concierge_schema};
use crate::guards::PHONE_DIGITS;
use crate::types::ConciergeAction;

// The units that own these are not written yet: the tests answer for them with what the TypeScript answered. Once all are, the two `cfg`
// lines go and the tests run on the real ones.
#[cfg(not(test))]
use crate::{
    guards::{speakable, spoken_digits},
    i18n_index::digitize_runs,
    json_stream::{partial_text, top_level_members},
};
#[cfg(not(test))]
use eno_classroom::tutor_ai::hedged_deltas;
#[cfg(test)]
use tests::stand_ins::{
    digitize_runs, hedged_deltas, partial_text, speakable, spoken_digits, top_level_members,
};

#[cfg(test)]
mod tests;

/// What the voice says at most in a turn; the prompt asks for two short sentences.
const MAX_WORDS: usize = 70;
/// Bare digits a turn may voice before its sentences with digits wait for the whole answer.
const EARLY_DIGITS: u32 = 3;
const MAX_CHIPS: usize = 4;
const CHIP_CHARS: usize = 28;
/// The first word of `OpenAI` normally comes in about a second; past this the turn goes to the second brain.
const FIRST_TOKEN_MS: u64 = 2_500;
const MAX_OUTPUT_TOKENS: u32 = 400;
/// The second brain's limit has room for its thinking too.
const SECOND_MAX_OUTPUT_TOKENS: u32 = 2_048;
const SECOND_TIMEOUT_MS: u64 = 15_000;
const WARM_OUTPUT_TOKENS: u32 = 60;
const WARM_LIMIT: Duration = Duration::from_secs(15);
const SCHEMA_NAME: &str = "concierge_turn";

/// The pieces of one answer, or why it broke.
type Deltas = BoxStream<'static, Result<String, String>>;

#[derive(Clone, Debug, PartialEq)]
pub enum ConciergeEvent {
    Action {
        action: ConciergeAction,
    },
    Say {
        text: String,
    },
    /// Nothing more will be said.
    Spoken,
    Final {
        said: String,
        chips: Vec<String>,
        model: String,
        calls: u32,
        end: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrainError {
    pub message: String,
    /// An action or a sentence went out before the turn failed.
    pub emitted: bool,
    pub calls: u32,
}

/// Its `Debug` does not print what the person said.
#[derive(Clone)]
pub struct TurnInput {
    pub input: String,
    /// A turn about teachers: the words that wait for counsel are not spoken.
    pub teacher_turn: bool,
}

impl std::fmt::Debug for TurnInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnInput")
            .field("teacher_turn", &self.teacher_turn)
            .finish_non_exhaustive()
    }
}

struct Brain {
    model: String,
    /// Asks nothing before it is called.
    deltas: Box<dyn FnOnce() -> Deltas + Send>,
}

struct Turn {
    brains: std::vec::IntoIter<Brain>,
    now: Option<(String, BoxStream<'static, Result<Step, String>>)>,
    teacher_turn: bool,
    calls: u32,
    emitted: bool,
    cancel: CancellationToken,
}

/// One turn. `open_ai`: `open_ai_config`'s answer, `None` without a key. An error is the last item.
pub fn concierge_turn_stream(
    open_ai: Option<OpenAiConfig>,
    ai: Option<Ai>,
    c: TurnInput,
    cancel: CancellationToken,
) -> BoxStream<'static, Result<ConciergeEvent, BrainError>> {
    let mut brains = Vec::new();
    if let Some(cfg) = open_ai {
        let req = StreamReq {
            cancel: Some(cancel.clone()),
            first_token_ms: Some(FIRST_TOKEN_MS),
            ..question(c.input.clone(), MAX_OUTPUT_TOKENS)
        };
        brains.push(Brain {
            model: cfg.model.clone(),
            deltas: Box::new(move || stream_json(&cfg, req).map_err(|e| e.to_string()).boxed()),
        });
    }
    if let Some(ai) = ai {
        let (input, outer) = (c.input, cancel.clone());
        let ask = move |stop| second_deltas(ai.clone(), &input, stop);
        brains.push(Brain {
            model: GEMINI_MODEL.to_owned(),
            deltas: Box::new(move || {
                hedged_deltas(ask, Duration::from_millis(HEDGE_FIRST_MS), outer)
            }),
        });
    }
    let turn = Turn {
        brains: brains.into_iter(),
        now: None,
        teacher_turn: c.teacher_turn,
        calls: 0,
        emitted: false,
        cancel,
    };
    stream::try_unfold(turn, |mut turn| async move {
        Ok(turn.next().await?.map(|event| (event, turn)))
    })
    .boxed()
}

impl Turn {
    async fn next(&mut self) -> Result<Option<ConciergeEvent>, BrainError> {
        loop {
            let Some((model, steps)) = &mut self.now else {
                let Some(brain) = self.brains.next() else {
                    return Err(self.failed("concierge_brain_unavailable".to_owned(), false));
                };
                self.calls += 1;
                self.emitted = false;
                let steps = events_of((brain.deltas)(), self.teacher_turn);
                self.now = Some((brain.model, steps));
                continue;
            };
            let event = match steps.next().await {
                None => return Ok(None),
                Some(Err(message)) if self.emitted || self.cancel.is_cancelled() => {
                    return Err(self.failed(message, self.emitted));
                }
                Some(Err(_)) => {
                    self.now = None;
                    continue;
                }
                Some(Ok(Step::Done { said, chips, end })) => ConciergeEvent::Final {
                    said,
                    chips,
                    model: std::mem::take(model),
                    calls: self.calls,
                    end,
                },
                Some(Ok(Step::Action(action))) => {
                    // An action of kind none moves nothing and says nothing: the next brain may still take the turn.
                    self.emitted |= action.kind != "none";
                    ConciergeEvent::Action { action }
                }
                Some(Ok(Step::Say(text))) => {
                    self.emitted = true;
                    ConciergeEvent::Say { text }
                }
                Some(Ok(Step::Spoken)) => {
                    self.emitted = true;
                    ConciergeEvent::Spoken
                }
            };
            return Ok(Some(event));
        }
    }

    fn failed(&self, message: String, emitted: bool) -> BrainError {
        BrainError {
            message,
            emitted,
            calls: self.calls,
        }
    }
}

/// What every question to `OpenAI` has in common: its cache keeps the instructions and the schema between them.
fn question(input: String, max_output_tokens: u32) -> StreamReq {
    StreamReq {
        instructions: concierge_instructions().to_owned(),
        input,
        schema: concierge_schema().to_owned(),
        schema_name: SCHEMA_NAME,
        max_output_tokens,
        cancel: None,
        first_token_ms: None,
    }
}

/// One answer of the second brain: the client that asks Claude and falls back to Gemini, whose name the turn gives.
fn second_deltas(ai: Ai, input: &str, cancel: CancellationToken) -> Deltas {
    let config = json!({
        "systemInstruction": concierge_instructions(),
        "responseMimeType": "application/json",
        "responseJsonSchema": gemini_concierge_schema(),
        "maxOutputTokens": SECOND_MAX_OUTPUT_TOKENS,
        // Never MINIMAL: Vertex refuses it for this model.
        "thinkingConfig": { "thinkingLevel": "LOW" },
        "httpOptions": { "timeout": SECOND_TIMEOUT_MS, "retryOptions": { "attempts": 1 } },
    });
    let req = GenRequest {
        model: GEMINI_MODEL.to_owned(),
        contents: json!([{ "role": "user", "parts": [{ "text": input }] }]),
        config: match config {
            Value::Object(config) => config,
            _ => Map::new(),
        },
    };
    let opts = CallOpts {
        cancel: Some(cancel),
    };
    stream::once(async move { ai.generate_content_stream(&req, &opts).await })
        .try_flatten()
        .map_err(|e| e.to_string())
        .try_filter_map(|chunk| async move {
            let first = chunk.candidates.first();
            if first.and_then(|c| c.finish_reason.as_deref()) == Some("MAX_TOKENS") {
                return Err("classroom_answer_too_long".to_owned());
            }
            Ok(Some(chunk.text).filter(|t| !t.is_empty()))
        })
        .boxed()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Action(ConciergeAction),
    Say(String),
    Spoken,
    Done {
        said: String,
        chips: Vec<String>,
        end: bool,
    },
}

/// The pieces of one answer as its events: the action when its object closes, each sentence through the guards and the word cap when it
/// ends, `Spoken` when `say` is complete, and `Done` once the answer is whole. An answer that is cut ends in an error.
pub fn events_of(deltas: Deltas, teacher_turn: bool) -> BoxStream<'static, Result<Step, String>> {
    let answer = Answer {
        teacher_turn,
        ..Answer::default()
    };
    stream::try_unfold(
        (Some(deltas), answer),
        |(mut deltas, mut answer)| async move {
            loop {
                if let Some(step) = answer.out.pop_front() {
                    return Ok(Some((step, (deltas, answer))));
                }
                let Some(open) = &mut deltas else {
                    return Ok(None);
                };
                match open.next().await {
                    Some(delta) => answer.feed(&delta?)?,
                    None => {
                        deltas = None;
                        answer.finish()?;
                    }
                }
            }
        },
    )
    .boxed()
}

/// One answer while it is written.
#[derive(Default)]
struct Answer {
    teacher_turn: bool,
    json: String,
    action_out: bool,
    say_done: bool,
    spoken_out: bool,
    /// Up to where `say` was cut into sentences. The unfinished text only ever grows behind this place.
    consumed: usize,
    words: usize,
    /// Finished sentences that wait: for the action, or behind a sentence with digits.
    pending: VecDeque<String>,
    said: Vec<String>,
    /// Decided once, when `say` is complete: may its sentences with digits be spoken at all?
    digits_ok: Option<bool>,
    out: VecDeque<Step>,
}

impl Answer {
    fn feed(&mut self, delta: &str) -> Result<(), String> {
        self.json.push_str(delta);
        let members = top_level_members(&self.json)
            .map_err(|_| "a key of the answer is not JSON".to_owned())?;
        let member = |key: &str| members.iter().find(|m| m.key == key);
        if !self.action_out
            && let Some(action) = member("action").filter(|a| a.complete)
        {
            self.act(parse_action(&action.raw));
        }
        if !self.say_done
            && let Some(say) = member("say")
        {
            self.cut(&partial_text(&say.raw), say.complete);
            self.say_done = say.complete;
        }
        self.release();
        if self.say_done && self.action_out && self.pending.is_empty() {
            self.spoken();
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        let whole = first_object(&self.json).map_err(|e| e.to_string())?;
        if whole.is_null() {
            return Err("the answer is null".to_owned());
        }
        if !self.action_out {
            self.act(action_of(whole.get("action")));
        }
        if !self.say_done {
            if let Some(Value::String(say)) = whole.get("say") {
                self.cut(say, true);
            }
            self.say_done = true;
        }
        self.release();
        self.spoken();
        let chips = self.chips(whole.get("chips"));
        self.out.push_back(Step::Done {
            said: self.said.join(" "),
            chips,
            end: whole.get("end") == Some(&Value::Bool(true)),
        });
        Ok(())
    }

    fn act(&mut self, action: ConciergeAction) {
        self.action_out = true;
        // "Someone to teach my son" names no teacher: the shelf the action opens decides too.
        self.teacher_turn |= action.category == "teachers";
        self.out.push_back(Step::Action(action));
    }

    fn spoken(&mut self) {
        if !std::mem::replace(&mut self.spoken_out, true) {
            self.out.push_back(Step::Spoken);
        }
    }

    /// Takes the sentences that ended since the last call; `complete`: the rest is a sentence too.
    fn cut(&mut self, say: &str, complete: bool) {
        while let Some(rest) = say.get(self.consumed..).filter(|rest| !rest.is_empty()) {
            let Some(end) = sentence_end(rest).or(complete.then_some(rest.len())) else {
                return;
            };
            self.consumed += end;
            let bare =
                rest[..end].replace(['*', '_', '#', '`', '~', '<', '>', '[', ']', '{', '}'], "");
            let sentence = pieces(&bare).collect::<Vec<_>>().join(" ");
            if !sentence.is_empty() {
                self.pending.push_back(sentence);
            }
        }
    }

    /// Speaks what may be spoken now, in order. Once the turn's bare digits pass [`EARLY_DIGITS`], the sentence that carries them and
    /// everything behind it wait until `say` is complete; then the turn's digits are judged together, so a phone number spread over
    /// sentences is never voiced in parts.
    fn release(&mut self) {
        while self.action_out
            && let Some(next) = self.pending.front().cloned()
        {
            // Counted with what was said: a number read two digits a sentence is a run across them.
            let digits = spoken_digits(&self.with([next.as_str()]));
            let digit = digits > spoken_digits(&self.said.join(" "));
            if digit && !self.say_done && digits > EARLY_DIGITS {
                return;
            }
            if digit && self.say_done {
                let judged = self.digits_ok.unwrap_or_else(|| {
                    let all = self.with(self.pending.iter().map(String::as_str));
                    spoken_digits(&all) < PHONE_DIGITS
                });
                self.digits_ok = Some(judged);
                if !judged {
                    self.pending.pop_front();
                    continue;
                }
            }
            self.pending.pop_front();
            let Some(sentence) = self.capped(&next).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !speakable(&sentence, self.teacher_turn)
                || !speakable(&self.with([sentence.as_str()]), self.teacher_turn)
            {
                continue;
            }
            self.words += words_in(&sentence);
            self.said.push(sentence.clone());
            self.out.push_back(Step::Say(sentence));
        }
    }

    /// What was said and then `more`, as one text.
    fn with<'a>(&'a self, more: impl IntoIterator<Item = &'a str>) -> String {
        let said = self.said.iter().map(String::as_str);
        said.chain(more).collect::<Vec<_>>().join(" ")
    }

    /// A later sentence past the word cap is dropped, a first one is cut to it: something is said.
    fn capped(&self, sentence: &str) -> Option<String> {
        if self.words + words_in(sentence) <= MAX_WORDS {
            return Some(sentence.to_owned());
        }
        if !self.said.is_empty() {
            return None;
        }
        let mut kept = String::new();
        let fits = |kept: &str, more: &str| words_in(&format!("{kept}{more}")) <= MAX_WORDS;
        for (word, _) in segment::words(sentence) {
            if fits(&kept, word) {
                kept.push_str(word);
                continue;
            }
            // One "word" longer than what is left: as many whole characters of it as fit.
            for character in segment::characters(word) {
                if !fits(&kept, character) {
                    break;
                }
                kept.push_str(character);
            }
            break;
        }
        let kept = text::trim(&kept);
        let last = kept
            .chars()
            .next_back()
            .map(String::from)
            .unwrap_or_default();
        let stop = if count(&CHINESE_OR_KANA, &last) > 0 {
            "。"
        } else if count(&LETTER_OR_NUMBER, &last) > 0 {
            "."
        } else {
            ""
        };
        let kept = kept.trim_end_matches([',', ';', ':', '、', '，']);
        Some(format!("{kept}{stop}"))
    }

    /// Quick replies, under the same guards as speech: a chip is on screen.
    fn chips(&self, v: Option<&Value>) -> Vec<String> {
        let Some(Value::Array(v)) = v else {
            return Vec::new();
        };
        let mut chips: Vec<String> = v
            .iter()
            .filter_map(Value::as_str)
            .map(text::trim)
            .filter(|c| !c.is_empty() && text::utf16_len(c) <= CHIP_CHARS)
            .filter(|c| speakable(c, self.teacher_turn))
            .take(MAX_CHIPS)
            .map(str::to_owned)
            .collect();
        // Together too, with what was said: "Call 0901", "234", "567" is a number on screen.
        let ok = |chips: &[String]| {
            let all = self.with(chips.iter().map(String::as_str));
            spoken_digits(&all) < PHONE_DIGITS && speakable(&all, self.teacher_turn)
        };
        if ok(&chips) {
            return chips;
        }
        // Without the chips that carry digits, and none at all when the rest still fails: two chips can make a phrase neither is alone.
        chips.retain(|c| !digitize_runs(c).contains(|d: char| d.is_ascii_digit()));
        if ok(&chips) { chips } else { Vec::new() }
    }
}

/// Where the first sentence of `s` ends, the white space behind it included. `.`, `!`, `?` and `…` (with closing quotes or brackets) need
/// white space behind them, as do the Thai closing particles, since Thai writes no end mark; `。`, `！`, `？` and `।` do not.
fn sentence_end(s: &str) -> Option<usize> {
    let ascii_close = ['"', '\'', '”', '’', ')', ']'];
    let wide_close = ['"', '\'', '”', '’', '」', '』', ')', ']'];
    s.char_indices().find_map(|(at, c)| {
        let rest = &s[at..];
        let (behind, needs_space) = match c {
            '.' | '!' | '?' | '…' => (rest[c.len_utf8()..].trim_start_matches(ascii_close), true),
            '。' | '！' | '？' | '।' => {
                (rest[c.len_utf8()..].trim_start_matches(wide_close), false)
            }
            _ => {
                let particle = ["ค่ะ", "คะ", "ครับ"]
                    .iter()
                    .find_map(|p| rest.strip_prefix(p));
                (particle?, true)
            }
        };
        let next = text::trim_start(behind);
        (!needs_space || next.len() < behind.len()).then(|| s.len() - next.len())
    })
}

/// The pieces between white space.
fn pieces(s: &str) -> impl Iterator<Item = &str> {
    s.split(text::is_space).filter(|piece| !piece.is_empty())
}

type Class = LazyLock<Option<Regex>>;

fn class(names: &str) -> Option<Regex> {
    Regex::with_flags(&format!("[{names}]"), "u").ok()
}

/// Scripts without spaces between words.
static UNSPACED: Class =
    LazyLock::new(|| class(r"\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}"));
static CHINESE_OR_KANA: Class =
    LazyLock::new(|| class(r"\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}"));
static LETTER_OR_NUMBER: Class = LazyLock::new(|| class(r"\p{L}\p{N}"));

/// How many characters of `s` are in the class.
fn count(class: &Class, s: &str) -> usize {
    class.as_ref().map_or(0, |class| class.find_iter(s).count())
}

/// Words for the cap: what stands between spaces, and in Chinese, Japanese and Thai about two characters a word.
fn words_in(s: &str) -> usize {
    pieces(s).count() + count(&UNSPACED, s).div_ceil(2)
}

/// The model's action, its shape checked; `actions.rs` checks its meaning. Anything malformed is no action.
#[must_use]
pub fn parse_action(raw: &str) -> ConciergeAction {
    action_of(json::parse(raw).ok().as_ref())
}

fn action_of(v: Option<&Value>) -> ConciergeAction {
    let field = |of: &Value, key: &str, max: usize| {
        let field = of.get(key).and_then(Value::as_str).unwrap_or_default();
        text::utf16_truncate(text::trim(field), max)
    };
    let known = |v: &&Value| {
        let kind = v.get("kind").and_then(Value::as_str);
        matches!(kind, Some("browse" | "find" | "listing" | "page"))
    };
    let Some(v) = v.filter(known) else {
        // `NO_ACTION`
        return ConciergeAction {
            kind: "none".to_owned(),
            mode: "refine".to_owned(),
            category: String::new(),
            subcategory: String::new(),
            filters: Vec::new(),
            search: String::new(),
            target: String::new(),
        };
    };
    let filters = v.get("filters").and_then(Value::as_array);
    let filter = |f: &Value| {
        let (key, value) = (field(f, "key", 40), field(f, "value", 120));
        (!key.is_empty() && !value.is_empty()).then(|| json!({ "key": key, "value": value }))
    };
    let replace = v.get("mode").and_then(Value::as_str) == Some("replace");
    ConciergeAction {
        kind: field(v, "kind", usize::MAX),
        mode: if replace { "replace" } else { "refine" }.to_owned(),
        category: field(v, "category", 40),
        subcategory: field(v, "subcategory", 40),
        filters: filters
            .into_iter()
            .flatten()
            .take(8)
            .filter_map(filter)
            .collect(),
        search: field(v, "search", 60),
        target: field(v, "target", 60),
    }
}

/// The answer's first JSON object. A model that runs on past it still gave the answer the stream already acted on.
///
/// # Errors
/// When even the first object is cut.
pub fn first_object(text: &str) -> serde_json::Result<Value> {
    json::parse(text).or_else(|error| match object_end(text) {
        Some(end) => json::parse(&text[..end]),
        None => Err(error),
    })
}

/// Where the first top-level `{…}` ends.
fn object_end(s: &str) -> Option<usize> {
    let (mut depth, mut in_string, mut escaped) = (0_i64, false, false);
    for (at, b) in s.bytes().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Opens the way to `OpenAI` and fills its cache of the instructions when a session starts, so that the first turn does not wait for
/// either. Not awaited; a failure is a slower first answer. The second brain is not warmed.
pub fn warm_concierge_brain(open_ai: Option<OpenAiConfig>) {
    let Some(cfg) = open_ai else { return };
    let input = "Session starting: nothing was said yet. Reply with action kind \"none\", an empty say, no chips and end false.";
    // Read to its end: an answer left early takes its connection with it.
    let answer = stream_json(&cfg, question(input.to_owned(), WARM_OUTPUT_TOKENS));
    tokio::spawn(tokio::time::timeout(
        WARM_LIMIT,
        answer.for_each(|_| std::future::ready(())),
    ));
}
