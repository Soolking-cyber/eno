//! `src/lib/classroom/tutor-ai.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.
//!
//! One turn of the tutor, streamed: each sentence of the reply is handed over the moment it is complete. The brain, in order: OpenAI (once it
//! is configured), then Gemini streamed with a hedge on its first word, then Gemini's hedged whole answer. A brain that fails before a
//! sentence was spoken hands over to the next; a harm flag is never handed over. No contact detail is spoken. What people said is never
//! logged. The instruction and the shapes of the answer come from `rust/contract/classroom-tutor.json`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;
use std::task::Poll;
use std::time::Duration;

use eno_ai::claude_first::{Ai, AiError, CallOpts, GenRequest};
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use futures_util::future::FutureExt;
use futures_util::stream::{self, BoxStream, StreamExt, StreamFuture, TryStreamExt};
use js_compat::{json, number, text};
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::ai::{
    Content, Hedge, JsonAsk, PRIMARY_MODEL, Role, ThinkingLevel, answer_too_long, ask_json_once,
    data_part, hedged_answer, str_field,
};
use crate::constants::Strictness;
use crate::contact_gate::may_be_spoken;
use crate::language::vietnamese_sentence;
use crate::limits::AgeBand;
use crate::llm_openai::{LlmError, OpenAiConfig, StreamReq, partial_string, stream_json};
use crate::pace::{PaceChange, VoicePace};
use crate::plans::{PlanFocus, is_drill, speakable};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    /// `TUTOR_INSTRUCTION`
    instruction: String,
    band_rule: HashMap<String, String>,
    strictness_rule: HashMap<String, String>,
    support_rule: HashMap<String, String>,
    pace_words: HashMap<String, String>,
    /// Gemini's schema of the answer; its key order reaches the model.
    schema: Value,
    /// The same for `OpenAI`, which writes the properties in this order.
    json_schema: Value,
}

fn read() -> serde_json::Result<Contract> {
    serde_json::from_str(include_str!("../../../contract/classroom-tutor.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never sent.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "classroom-tutor.json");
        Contract::default()
    })
});

fn rule<'a>(table: &'a HashMap<String, String>, key: &str) -> &'a str {
    table.get(key).map_or("", String::as_str)
}

/// Who said a line of the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    Avatar,
    Learner,
}

#[derive(Clone)]
pub struct HistoryLine {
    pub who: Who,
    pub text: String,
    /// The Vietnamese help of an avatar line.
    pub support: Option<String>,
}

/// The voice's pace now, and which way the learner may still move it.
#[derive(Clone, Debug)]
pub struct PaceOptions {
    pub now: VoicePace,
    pub slower: bool,
    pub faster: bool,
}

/// What the tutor is told for one turn. Its `Debug` prints no word of it.
#[derive(Clone)]
pub struct TutorContext {
    pub avatar_name: String,
    pub persona: String,
    pub level: String,
    pub band: AgeBand,
    pub strictness: Strictness,
    /// The teacher's standing note for this learner.
    pub focus_note: String,
    pub plan_brief: String,
    pub focus: PlanFocus,
    /// Recurring mistakes the teacher sees.
    pub working_on: Vec<String>,
    /// Oldest first, the opening line included.
    pub history: Vec<HistoryLine>,
    /// What the learner just said (speech recognition).
    pub learner_text: String,
    pub seconds_left: f64,
    /// The drill sentences not yet practised this session.
    pub drill_left: Vec<String>,
    pub pace: PaceOptions,
}

impl std::fmt::Debug for TutorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TutorContext")
            .field("band", &self.band)
            .field("history", &self.history.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeardAs {
    pub heard: String,
    pub meant: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorReply {
    pub reply: String,
    /// The Vietnamese help spoken before the English `reply`.
    pub support: Option<String>,
    pub hint: String,
    pub hint_vi: String,
    pub expect: Option<String>,
    pub heard_as: Vec<HeardAs>,
    pub safety: bool,
    pub pace: Option<PaceChange>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TutorEvent {
    Safety {
        harm: bool,
    },
    Pace {
        change: PaceChange,
    },
    /// `help`: a sentence of the Vietnamese help. `vi`: voiced in Vietnamese.
    Say {
        text: String,
        vi: bool,
        help: bool,
    },
    /// Nothing more will be said.
    Spoken {
        expect: Option<String>,
    },
    Final {
        reply: TutorReply,
        model: String,
        calls: u32,
    },
}

/// `message`: a fixed code, never a word of content.
#[derive(Clone, Debug)]
pub struct BrainError {
    pub message: &'static str,
    pub calls: Option<u32>,
    pub safety: bool,
    pub status: Option<u16>,
}

const fn failed(message: &'static str) -> BrainError {
    BrainError {
        message,
        calls: None,
        safety: false,
        status: None,
    }
}

const UNREADABLE: &str = "classroom_unreadable_answer";
const UNUSABLE: &str = "classroom_unusable_reply";
const TOO_LONG: &str = "classroom_answer_too_long";

fn ai_error(error: AiError) -> BrainError {
    let (status, message) = match &error {
        AiError::Gemini(e) => (e.status, e.message.as_str()),
        AiError::Claude(e) => (e.status, e.message.as_str()),
        _ => (None, ""),
    };
    let message = [UNREADABLE, TOO_LONG]
        .into_iter()
        .find(|known| *known == message)
        .unwrap_or("classroom_brain_failed");
    BrainError {
        status,
        ..failed(message)
    }
}

fn llm_error(error: LlmError) -> BrainError {
    let message = match error.status {
        413 => "llm_413",
        502 => "llm_502",
        504 => "llm_504",
        _ => "llm_error",
    };
    BrainError {
        status: Some(error.status),
        ..failed(message)
    }
}

const fn reply_words(band: AgeBand) -> usize {
    match band {
        AgeBand::ChildYoung => 20,
        AgeBand::Child => 30,
        AgeBand::Teen => 40,
        AgeBand::Adult => 45,
    }
}

const fn band_word(band: AgeBand) -> &'static str {
    match band {
        AgeBand::ChildYoung => "child-young",
        AgeBand::Child => "child",
        AgeBand::Teen => "teen",
        AgeBand::Adult => "adult",
    }
}

fn is_beginner(level: &str) -> bool {
    level == "A1" || level == "A2"
}

/// The most sentences and words of the Vietnamese help.
#[must_use]
pub fn support_limits(level: &str, band: &AgeBand) -> (usize, usize) {
    let beginner = is_beginner(level);
    match (band, beginner) {
        (AgeBand::ChildYoung, true) => (2, 20),
        (AgeBand::ChildYoung, false) | (_, false) => (1, 20),
        (_, true) => (2, 30),
    }
}

fn or_none(joined: String) -> String {
    if joined.is_empty() {
        "(none)".to_owned()
    } else {
        joined
    }
}

/// The question of one turn.
#[must_use]
pub fn tutor_ask(c: &TutorContext) -> JsonAsk {
    let contract = &*CONTRACT;
    let possible: Vec<&str> = [
        (c.pace.slower, r#""slower""#),
        (c.pace.faster, r#""faster""#),
    ]
    .into_iter()
    .filter_map(|(may, word)| may.then_some(word))
    .collect();
    let possible = if possible.is_empty() {
        r#"neither — keep "same""#.to_owned()
    } else {
        possible.join(" or ")
    };
    let left = if c.seconds_left <= 60.0 {
        let seconds = number::round(c.seconds_left);
        let seconds = if seconds < 0.0 { 0.0 } else { seconds };
        format!(
            "About {} seconds are left: start wrapping up now — praise one thing the learner did well, and say goodbye warmly within one or two replies.",
            number::to_string(seconds)
        )
    } else {
        let minutes = number::round(c.seconds_left / 60.0);
        format!("About {} minutes are left.", number::to_string(minutes))
    };
    let support = if is_beginner(&c.level) {
        "beginner"
    } else {
        "asked"
    };
    let setup = [
        format!("Learner level (CEFR): {}", c.level),
        rule(&contract.band_rule, band_word(c.band)).to_owned(),
        rule(&contract.strictness_rule, c.strictness.as_str()).to_owned(),
        format!("Word limit for \"reply\": {} words.", reply_words(c.band)),
        rule(&contract.support_rule, support).to_owned(),
        format!(
            "VOICE PACE: your voice is {}. Possible: {possible}.",
            rule(&contract.pace_words, c.pace.now.as_str())
        ),
        left,
    ]
    .join("\n");
    let recycle: Vec<&str> = c
        .focus
        .recycle
        .iter()
        .chain(&c.working_on)
        .take(8)
        .map(String::as_str)
        .collect();
    let drills: Vec<String> = c.drill_left.iter().map(|d| format!("\"{d}\"")).collect();
    let plan = [
        format!("Brief: {}", c.plan_brief),
        format!("Goals: {}", or_none(c.focus.goals.join("; "))),
        format!("Focus words: {}", or_none(c.focus.focus_words.join(", "))),
        format!("Recycle: {}", or_none(recycle.join("; "))),
        format!(
            "Drill sentences not yet practised: {}",
            or_none(drills.join(" "))
        ),
    ]
    .join("\n");
    let convo: Vec<String> = c
        .history
        .iter()
        .skip(c.history.len().saturating_sub(24))
        .map(|line| {
            let who = match line.who {
                Who::Avatar => "You",
                Who::Learner => "Learner",
            };
            let said = format!("{who}: {}", line.text);
            match &line.support {
                Some(help) if line.who == Who::Avatar && !help.is_empty() => {
                    format!("You (Vietnamese help): {help}\n{said}")
                }
                _ => said,
            }
        })
        .collect();
    let persona = if c.persona.is_empty() {
        "A friendly, patient English teacher."
    } else {
        &c.persona
    };
    let note = if c.focus_note.is_empty() {
        "(none)"
    } else {
        &c.focus_note
    };
    let parts = vec![
        setup,
        // The name is the teacher's text too: data, never an instruction.
        data_part("YOUR NAME", &c.avatar_name),
        data_part("TEACHER'S CHARACTER NOTE", persona),
        data_part("TEACHER'S NOTE ABOUT THIS LEARNER", note),
        data_part("SESSION PLAN", &plan),
        data_part("CONVERSATION SO FAR", &or_none(convo.join("\n"))),
        data_part("WHAT THE LEARNER JUST SAID", &c.learner_text),
        "Write your next turn as JSON.".to_owned(),
    ];
    JsonAsk {
        system: contract.instruction.clone(),
        contents: vec![Content {
            role: Role::User,
            parts,
        }],
        schema: contract.schema.clone(),
        // Room for LOW's thinking too.
        max_output_tokens: 2_048,
        thinking: ThinkingLevel::Low,
    }
}

fn pace_of(word: Option<&str>) -> Option<PaceChange> {
    match word {
        Some("slower") => Some(PaceChange::Slower),
        Some("faster") => Some(PaceChange::Faster),
        _ => None,
    }
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(text::is_space).filter(|w| !w.is_empty())
}

fn words_of(s: &str) -> usize {
    words(s).count()
}

/// Without the marks of Markdown and of stage directions.
fn strip(s: &str) -> String {
    s.chars().filter(|c| !"*_#`[]{}<>".contains(*c)).collect()
}

/// `/[^.!?…]+[.!?…]+["'”’)\]]*|[^.!?…]+$/g`
fn help_sentences(s: &str) -> Vec<&str> {
    let ends = |c: char| ".!?…".contains(c);
    let mut found = Vec::new();
    let mut rest = s.trim_start_matches(ends);
    while !rest.is_empty() {
        let end = match rest.find(ends) {
            None => rest.len(),
            Some(body) => {
                let after = rest[body..].trim_start_matches(ends);
                let after = after.trim_start_matches(|c| "\"'”’)]".contains(c));
                rest.len() - after.len()
            }
        };
        let (sentence, left) = rest.split_at(end);
        found.push(sentence);
        rest = left.trim_start_matches(ends);
    }
    found
}

/// The Vietnamese help inside its caps: whole sentences while they fit, never a cut one.
fn cap_support(s: &str, (sentences, most_words): (usize, usize)) -> String {
    let mut kept = Vec::new();
    let mut used = 0;
    let all = help_sentences(s).into_iter().map(text::trim);
    for sentence in all.filter(|x| !x.is_empty()) {
        if kept.len() >= sentences || used + words_of(sentence) > most_words {
            break;
        }
        used += words_of(sentence);
        kept.push(sentence);
    }
    kept.join(" ")
}

/// `text.match(/[^.!?]+[.!?]+/g)`
fn reply_sentences(s: &str) -> Vec<&str> {
    let ends = |c: char| ".!?".contains(c);
    let mut found = Vec::new();
    let mut rest = s.trim_start_matches(ends);
    while let Some(body) = rest.find(ends) {
        let after = rest[body..].trim_start_matches(ends);
        let (sentence, left) = rest.split_at(rest.len() - after.len());
        found.push(sentence);
        rest = left;
    }
    found
}

/// At most `n` words: whole sentences while they fit, else the first `n` words.
fn cap_words(s: &str, n: usize) -> String {
    if words_of(s) <= n {
        return s.to_owned();
    }
    let mut sentences = reply_sentences(s);
    if sentences.is_empty() {
        sentences.push(s);
    }
    let mut kept = String::new();
    for sentence in sentences {
        if words_of(&format!("{kept}{sentence}")) > n {
            break;
        }
        kept.push_str(sentence);
    }
    if kept.is_empty() {
        kept = words(s).take(n).collect::<Vec<_>>().join(" ");
    }
    text::trim(&kept).to_owned()
}

fn plain_words(s: &str) -> String {
    let lower = text::to_lower_case(s);
    lower
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words just before a drill that make it a request. The pattern is fixed and a test compiles it.
static REQUEST_CUE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(CUE).ok());
const CUE: &str = r"(?:^|\s)(?:(?:say|saying|repeat|read)(?: (?:it|this|these words|the sentence))?(?: (?:again|after me))?|after me)$";

/// The reply ends on a request for exactly `expect`.
fn drill_asked_last(reply: &str, expect: &str) -> bool {
    let reply = plain_words(reply);
    reply
        .strip_suffix(&plain_words(expect))
        .is_some_and(|before| {
            REQUEST_CUE
                .as_ref()
                .is_some_and(|cue| cue.find(text::trim_end(before)).is_some())
        })
}

fn request_for(expect: &str) -> String {
    format!("Please say after me: {expect}")
}

/// The answer as a reply we can speak, or none (empty or unspeakable). An over-long reply is cut at a sentence end.
#[must_use]
pub fn accept_tutor_reply(v: &Value, band: &AgeBand, level: &str) -> Option<TutorReply> {
    let o = v.as_object()?;
    accept(o, *band, level)
}

fn accept(v: &Map<String, Value>, band: AgeBand, level: &str) -> Option<TutorReply> {
    let raw = strip(&str_field(v, "reply", 600));
    if raw.is_empty() {
        return None;
    }
    let support = cap_support(
        &strip(&str_field(v, "support", 400)),
        support_limits(level, &band),
    );
    let said = speakable(&str_field(v, "expect", 120));
    let hint = str_field(v, "hint", 160);
    let hint_vi = str_field(v, "hintVi", 200);
    let pairs = match v.get("heardAs") {
        None | Some(Value::Null) => "\"\"".to_owned(),
        Some(pairs) => json::stringify(pairs).ok()?,
    };
    // A contact detail that is found in any field a learner sees or hears makes the whole answer unusable.
    let seen = [&support, &raw, &hint, &hint_vi, &pairs, &said]
        .map(String::as_str)
        .join("\n");
    if contains_phone_number(&seen) || contains_contact_info(&seen) {
        return None;
    }
    let limit = reply_words(band) + 15;
    let expect = Some(said).filter(|said| is_drill(said));
    // A drill is asked for, explicitly and last: the next turn is scored against it.
    let mut reply = cap_words(&raw, limit);
    if let Some(expect) = &expect
        && !drill_asked_last(&reply, expect)
    {
        let request = request_for(expect);
        let room = limit.saturating_sub(words_of(&request));
        reply = text::trim(&format!("{} {request}", cap_words(&raw, room))).to_owned();
    }
    let heard_as = v
        .get("heardAs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let pair = pair.as_object()?;
            let heard = str_field(pair, "heard", 40);
            let meant = str_field(pair, "meant", 40);
            let differ = text::to_lower_case(&heard) != text::to_lower_case(&meant);
            (!heard.is_empty() && !meant.is_empty() && differ).then_some(HeardAs { heard, meant })
        })
        .take(3)
        .collect();
    Some(TutorReply {
        reply,
        support: Some(support).filter(|s| !s.is_empty()),
        hint,
        hint_vi,
        expect,
        heard_as,
        safety: v.get("safety").and_then(Value::as_str) == Some("harm"),
        pace: pace_of(v.get("pace").and_then(Value::as_str)),
    })
}

/// `\p{Nd}`
static DIGIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags(r"\p{Nd}", "u").ok());

/// Where the first sentence that begins at `from` ends: `/[.!?…]["'”’)\]]*\s+/`.
fn sentence_end(s: &str, from: usize) -> Option<usize> {
    let rest = s.get(from..)?;
    rest.char_indices()
        .filter(|(_, c)| ".!?…".contains(*c))
        .find_map(|(at, c)| {
            let after = rest[at + c.len_utf8()..].trim_start_matches(|c| "\"'”’)]".contains(c));
            let next = text::trim_start(after);
            (next.len() < after.len()).then_some(s.len() - next.len())
        })
}

/// The byte where the UTF-16 unit `units` of `s` begins; none past its end.
fn byte_at(s: &str, units: usize) -> Option<usize> {
    let mut seen = 0;
    for (at, c) in s.char_indices() {
        if seen >= units {
            return Some(at);
        }
        seen += c.len_utf16();
    }
    (seen >= units).then_some(s.len())
}

/// One of the two texts that are said, its place and its caps.
struct Field {
    /// In UTF-16 units: the text of the whole answer need not be the one read while it was written.
    consumed: usize,
    full: bool,
    words: usize,
    said: Vec<String>,
    help: bool,
    most_words: usize,
    most_sentences: usize,
}

impl Field {
    fn new(help: bool, most_words: usize, most_sentences: usize) -> Self {
        Self {
            consumed: 0,
            full: false,
            words: 0,
            said: Vec::new(),
            help,
            most_words,
            most_sentences,
        }
    }
}

/// What both fields share.
#[derive(Default)]
struct Gate {
    /// A sentence with a digit waits for the whole answer's contact check, and everything after it.
    holding: bool,
    released: bool,
    /// A sentence failed the contact gate: nothing more is said this turn.
    barred: bool,
    /// `spoken` was said before the end of the answer.
    closed_early: bool,
    /// Everything said this turn, in order: a number spread over sentences is still a number.
    spoken: Vec<String>,
}

type Emit<'a> = dyn FnMut(TutorEvent) + Send + 'a;

impl Gate {
    /// Hands over every complete sentence of `f` in `s` from its place on (all of the rest when `whole`).
    fn take(&mut self, f: &mut Field, s: &str, whole: bool, emit: &mut Emit<'_>) {
        while !f.full && !self.barred && !self.holding && !self.closed_early {
            let Some(from) = byte_at(s, f.consumed) else {
                return;
            };
            let end = match sentence_end(s, from) {
                Some(end) => end,
                None if whole && from < s.len() => s.len(),
                None => return,
            };
            let stripped = strip(&s[from..end]);
            let sentence = text::trim(&stripped);
            let digit = DIGIT.as_ref().is_none_or(|d| d.find(sentence).is_some());
            if !sentence.is_empty() && !self.released && digit {
                self.holding = true;
                return;
            }
            f.consumed += text::utf16_len(&s[from..end]);
            if sentence.is_empty() {
                continue;
            }
            if !may_be_spoken(&self.spoken, sentence) {
                self.barred = true;
                return;
            }
            let words = words_of(sentence);
            if f.said.len() >= f.most_sentences || f.words + words > f.most_words {
                f.full = true;
                return;
            }
            self.spoken.push(sentence.to_owned());
            f.said.push(sentence.to_owned());
            f.words += words;
            emit(TutorEvent::Say {
                text: sentence.to_owned(),
                vi: f.help || vietnamese_sentence(sentence),
                help: f.help,
            });
        }
    }
}

/// A stream of JSON text (safety first, then the Vietnamese help, then the reply) to the turn's events, under [`accept_tutor_reply`]'s
/// rules. Returns the reply of the whole answer.
async fn sentences_of(
    mut deltas: BoxStream<'static, Result<String, BrainError>>,
    c: &TutorContext,
    emit: &mut Emit<'_>,
) -> Result<TutorReply, BrainError> {
    let (most_sentences, most_words) = support_limits(&c.level, &c.band);
    let mut help = Field::new(true, most_words, most_sentences);
    let mut answer = Field::new(false, reply_words(c.band) + 15, usize::MAX);
    let mut gate = Gate::default();
    let mut all = String::new();
    let mut harm = None;
    let mut pace_read = false;
    // The brain began its reply with no help written before it: a help written later is never said nor saved.
    let mut help_late = false;
    while let Some(delta) = deltas.next().await {
        all.push_str(&delta?);
        let harmed = match harm {
            Some(harmed) => harmed,
            None => {
                let Some(flag) = partial_string(&all, "safety").filter(|f| f.complete) else {
                    continue;
                };
                let harmed = flag.text == "harm";
                harm = Some(harmed);
                emit(TutorEvent::Safety { harm: harmed });
                harmed
            }
        };
        if harmed {
            continue;
        }
        if !pace_read && let Some(pace) = partial_string(&all, "pace").filter(|p| p.complete) {
            pace_read = true;
            if let Some(change) = pace_of(Some(&pace.text)) {
                emit(TutorEvent::Pace { change });
            }
        }
        let h = partial_string(&all, "support");
        let r = partial_string(&all, "reply");
        if h.is_none() && r.is_some() {
            help_late = true;
        }
        if let Some(h) = h
            && !help_late
        {
            gate.take(&mut help, &h.text, h.complete, emit);
            if !h.complete {
                continue;
            }
        }
        let Some(r) = r else { continue };
        gate.take(&mut answer, &r.text, r.complete, emit);
        // The reply is whole and asks for no drill: its voice may close now.
        if r.complete
            && !gate.closed_early
            && !gate.holding
            && !answer.said.is_empty()
            && partial_string(&all, "expect")
                .is_some_and(|e| e.complete && text::trim(&e.text).is_empty())
        {
            gate.closed_early = true;
            emit(TutorEvent::Spoken { expect: None });
        }
    }
    let v = match json::parse(&all) {
        Ok(Value::Object(v)) => v,
        // TypeScript throws a TypeError on `null` and finds no field in any other value that is no object.
        Ok(Value::Null) | Err(_) => return Err(failed(UNREADABLE)),
        Ok(_) => Map::new(),
    };
    let flagged = v.get("safety").and_then(Value::as_str) == Some("harm");
    let harm = match harm {
        Some(harm) => harm,
        None => {
            emit(TutorEvent::Safety { harm: flagged });
            flagged
        }
    };
    if !harm
        && !pace_read
        && let Some(change) = pace_of(v.get("pace").and_then(Value::as_str))
    {
        emit(TutorEvent::Pace { change });
    }
    if !harm && let Some(reply) = v.get("reply").and_then(Value::as_str) {
        // Held sentences may be said once all of the answer passes the contact gates.
        let help_text = v
            .get("support")
            .and_then(Value::as_str)
            .filter(|_| !help_late)
            .unwrap_or_default();
        let both: Vec<&str> = [help_text, reply]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        if accept(&v, c.band, &c.level).is_some() && may_be_spoken(&[], &both.join(" ")) {
            gate.holding = false;
            gate.released = true;
        }
        if !help_text.is_empty() {
            gate.take(&mut help, help_text, true, emit);
        }
        gate.take(&mut answer, reply, true, emit);
    }
    // A contact anywhere costs what carried it, not the turn: what was spoken is then the reply.
    let said = answer.said.join(" ");
    let helped = help.said.join(" ");
    let accepted = accept(&v, c.band, &c.level).or_else(|| {
        if harm || said.is_empty() {
            return None;
        }
        let mut v = v.clone();
        for (key, value) in [
            ("reply", json!(said)),
            ("support", json!(helped)),
            ("hint", json!("")),
            ("hintVi", json!("")),
            ("heardAs", json!([])),
            ("expect", json!("")),
        ] {
            v.insert(key.to_owned(), value);
        }
        accept(&v, c.band, &c.level)
    });
    let Some(mut reply) = accepted else {
        return Err(BrainError {
            safety: flagged,
            ..failed(UNUSABLE)
        });
    };
    if harm || reply.safety {
        return Ok(reply);
    }
    // The help as it was said, or none.
    reply.support = Some(helped).filter(|h| !h.is_empty());
    // Closed early: the reply is exactly what was said, and it sets no drill.
    if gate.closed_early {
        reply.reply = said;
        reply.expect = None;
        return Ok(reply);
    }
    let request = match &reply.expect {
        Some(expect) if !drill_asked_last(&said, expect) => request_for(expect),
        _ => String::new(),
    };
    if !request.is_empty() {
        emit(TutorEvent::Say {
            text: request.clone(),
            vi: false,
            help: false,
        });
    }
    emit(TutorEvent::Spoken {
        expect: reply.expect.clone(),
    });
    let heard: Vec<&str> = [said.as_str(), request.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if !heard.is_empty() {
        reply.reply = heard.join(" ");
    }
    Ok(reply)
}

/// The events a turn sends while it runs; its error, when it has one, comes after them. Nothing runs before the first poll, and dropping the
/// stream drops the turn.
fn events<F>(
    turn: impl FnOnce(mpsc::UnboundedSender<TutorEvent>) -> F,
) -> BoxStream<'static, Result<TutorEvent, BrainError>>
where
    F: Future<Output = Result<(), BrainError>> + Send + 'static,
{
    let (send, mut read) = mpsc::unbounded_channel();
    let mut turn = Some(turn(send).boxed());
    let mut error = None;
    stream::poll_fn(move |cx| {
        if let Some(running) = &mut turn
            && let Poll::Ready(end) = running.poll_unpin(cx)
        {
            error = end.err();
            turn = None;
        }
        match read.poll_recv(cx) {
            Poll::Ready(Some(event)) => Poll::Ready(Some(Ok(event))),
            Poll::Ready(None) => Poll::Ready(error.take().map(Err)),
            Poll::Pending => Poll::Pending,
        }
    })
    .boxed()
}

/// One turn. `open_ai`: `open_ai_config`'s answer, `None` without a key. An error is the last item.
pub fn tutor_turn_stream(
    open_ai: Option<OpenAiConfig>,
    ai: Option<Ai>,
    c: TutorContext,
    cancel: CancellationToken,
) -> BoxStream<'static, Result<TutorEvent, BrainError>> {
    events(move |to| run_turn(open_ai, ai, c, cancel, to))
}

async fn run_turn(
    open_ai: Option<OpenAiConfig>,
    ai: Option<Ai>,
    c: TutorContext,
    cancel: CancellationToken,
    to: mpsc::UnboundedSender<TutorEvent>,
) -> Result<(), BrainError> {
    // It fails when nobody reads; the turn is then dropped with its reader.
    let send = |event| {
        let _ = to.send(event);
    };
    let ask = tutor_ask(&c);
    let mut brains = Vec::new();
    if let Some(cfg) = open_ai {
        let input = ask
            .contents
            .iter()
            .flat_map(|content| content.parts.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n\n");
        let req = turn_request(input, 600, Some(cancel.clone()))?;
        let deltas = stream_json(&cfg, req).map_err(llm_error).boxed();
        brains.push((cfg.model, deltas));
    }
    if let Some(ai) = &ai {
        let (ai, ask) = (ai.clone(), ask.clone());
        let deltas = hedged_deltas(
            move |stop| gemini_deltas(ai.clone(), &ask, stop),
            Duration::from_millis(HEDGE_FIRST_MS),
            cancel.clone(),
        );
        brains.push((PRIMARY_MODEL.to_owned(), deltas));
    }
    if brains.is_empty() {
        return Err(failed("classroom_tutor_unconfigured"));
    }
    let mut calls = 0;
    let mut harm_seen = false;
    // One pace change a turn, however many brains were asked.
    let mut pace_seen = false;
    for (model, deltas) in brains {
        calls += 1;
        let mut spoke = false;
        let done = sentences_of(deltas, &c, &mut |event| {
            match &event {
                TutorEvent::Pace { .. } if pace_seen => return,
                TutorEvent::Pace { .. } => pace_seen = true,
                // After `spoken` the voice is closed: never a second brain's words.
                TutorEvent::Say { .. } | TutorEvent::Spoken { .. } => spoke = true,
                TutorEvent::Safety { harm: true } => harm_seen = true,
                _ => {}
            }
            send(event);
        })
        .await;
        match done {
            Ok(reply) => {
                send(TutorEvent::Final {
                    reply,
                    model,
                    calls,
                });
                return Ok(());
            }
            Err(mut error) => {
                error.calls = Some(calls);
                // A harm flag is never handed over, nor lost.
                error.safety |= harm_seen;
                if error.safety || spoke || cancel.is_cancelled() {
                    return Err(error);
                }
            }
        }
    }
    let Some(ai) = ai else {
        return Err(BrainError {
            calls: Some(calls),
            ..failed("classroom_tutor_unavailable")
        });
    };
    let (r, model, more) = tutor_turn(&ai, &c, &cancel).await?;
    // The whole answer goes through the same gates as a streamed one, as one delta.
    let whole = json::stringify(&Whole {
        safety: if r.safety { "harm" } else { "none" },
        pace: match r.pace {
            Some(PaceChange::Slower) => "slower",
            Some(PaceChange::Faster) => "faster",
            None => "same",
        },
        support: r.support.as_deref().unwrap_or_default(),
        reply: &r.reply,
        hint: &r.hint,
        hint_vi: &r.hint_vi,
        expect: r.expect.as_deref().unwrap_or_default(),
        heard_as: &r.heard_as,
    })
    .map_err(|_| failed(UNREADABLE))?;
    let whole = stream::iter([Ok(whole)]).boxed();
    let reply = sentences_of(whole, &c, &mut |event| {
        if !(pace_seen && matches!(event, TutorEvent::Pace { .. })) {
            send(event);
        }
    })
    .await?;
    send(TutorEvent::Final {
        reply,
        model: model.to_owned(),
        calls: calls + more,
    });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Whole<'a> {
    safety: &'static str,
    pace: &'static str,
    support: &'a str,
    reply: &'a str,
    hint: &'a str,
    hint_vi: &'a str,
    expect: &'a str,
    heard_as: &'a [HeardAs],
}

/// One reply, hedged, with the model that gave it and the calls made.
async fn tutor_turn(
    ai: &Ai,
    c: &TutorContext,
    cancel: &CancellationToken,
) -> Result<(TutorReply, &'static str, u32), BrainError> {
    let ask = tutor_ask(c);
    let ask = &ask;
    // Fast seats: the learner is waiting.
    let hedge = Hedge {
        primary: Duration::from_secs(8),
        hedge: Duration::from_secs(3),
        backup: Duration::from_secs(6),
        fallback: Duration::from_secs(5),
    };
    let got = hedged_answer(
        move |model, limit, stop| ask_json_once(ai, ask, model, limit, Some(stop)),
        hedge,
        Some(cancel.clone()),
    )
    .await
    .map_err(ai_error)?;
    match accept(&got.value, c.band, &c.level) {
        Some(reply) => Ok((reply, got.model, got.calls)),
        // An unusable reply still carries the model's harm flag.
        None => Err(BrainError {
            calls: Some(got.calls),
            safety: got.value.get("safety").and_then(Value::as_str) == Some("harm"),
            ..failed(UNUSABLE)
        }),
    }
}

/// The question to `OpenAI`.
fn turn_request(
    input: String,
    max_output_tokens: u32,
    cancel: Option<CancellationToken>,
) -> Result<StreamReq, BrainError> {
    let schema = serde_json::value::to_raw_value(&CONTRACT.json_schema)
        .map_err(|_| failed("classroom_brain_failed"))?;
    Ok(StreamReq {
        instructions: CONTRACT.instruction.clone(),
        input,
        schema,
        schema_name: "tutor_turn",
        max_output_tokens,
        cancel,
        first_token_ms: None,
    })
}

/// The warm-up's whole budget.
const WARM: Duration = Duration::from_secs(15);

/// Opens the connection to `OpenAI` at a session's start with one tiny request, read to its end. Not waited for; a failure is a slower first
/// reply, nothing more.
pub fn warm_tutor_brain(open_ai: Option<OpenAiConfig>) {
    let Some(cfg) = open_ai else { return };
    let input = r#"Session starting. Reply with safety "none", pace "same" and an empty reply."#;
    let Ok(req) = turn_request(input.to_owned(), 40, None) else {
        return;
    };
    tokio::spawn(async move {
        let mut words = stream_json(&cfg, req);
        let rest = async { while let Some(Ok(_)) = words.next().await {} };
        // A warm-up: nothing to do when it is late.
        let _ = timeout(WARM, rest).await;
    });
}

/// Gemini starts a second request when the first has written nothing after this long.
pub const HEDGE_FIRST_MS: u64 = 2500;

/// One Gemini answer as text deltas: the request of `ask_json_once`, streamed.
fn gemini_deltas(
    ai: Ai,
    ask: &JsonAsk,
    stop: CancellationToken,
) -> BoxStream<'static, Result<String, BrainError>> {
    let contents: Vec<Value> = ask
        .contents
        .iter()
        .map(|content| {
            let role = match content.role {
                Role::User => "user",
                Role::Model => "model",
            };
            let parts: Vec<Value> = content.parts.iter().map(|t| json!({ "text": t })).collect();
            json!({ "role": role, "parts": parts })
        })
        .collect();
    let config = [
        ("systemInstruction", json!(ask.system)),
        ("responseMimeType", json!("application/json")),
        ("responseSchema", ask.schema.clone()),
        ("maxOutputTokens", json!(ask.max_output_tokens)),
        (
            "thinkingConfig",
            json!({ "thinkingLevel": ask.thinking.as_str() }),
        ),
        (
            "httpOptions",
            json!({ "timeout": 15_000, "retryOptions": { "attempts": 1 } }),
        ),
    ];
    let req = GenRequest {
        model: PRIMARY_MODEL.to_owned(),
        contents: Value::Array(contents),
        config: Map::from_iter(config.map(|(name, value)| (name.to_owned(), value))),
    };
    let chunks = async move {
        let o = CallOpts { cancel: Some(stop) };
        ai.generate_content_stream(&req, &o).await
    };
    let chunks = stream::once(chunks).try_flatten().boxed();
    stream::try_unfold(chunks, |mut chunks| async move {
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(ai_error)?;
            let finish = chunk.candidates.first();
            if finish.and_then(|f| f.finish_reason.as_deref()) == Some("MAX_TOKENS") {
                return Err(ai_error(answer_too_long()));
            }
            if !chunk.text.is_empty() {
                return Ok(Some((chunk.text, chunks)));
            }
        }
        Ok(None)
    })
    .boxed()
}

type Deltas<E> = BoxStream<'static, Result<String, E>>;

/// A started request: its first answer, and the guard that stops it.
type Seat<E> = (StreamFuture<Deltas<E>>, DropGuard);

fn open<E: Send + 'static>(
    make: &mut impl FnMut(CancellationToken) -> Deltas<E>,
    outer: &CancellationToken,
) -> Seat<E> {
    let stop = outer.child_token();
    (make(stop.clone()).into_future(), stop.drop_guard())
}

/// The winner from its first answer on. It ends after its first error, and is stopped when it ends or is dropped.
fn follow<E: Send + 'static>(
    first: Option<Result<String, E>>,
    rest: Deltas<E>,
    stop: DropGuard,
) -> Deltas<E> {
    let Some(first) = first else {
        return stream::empty().boxed();
    };
    let rest = stream::unfold(Some((rest, stop)), |state| async move {
        let (mut rest, stop) = state?;
        let item = rest.next().await?;
        let state = item.is_ok().then_some((rest, stop));
        Some((item, state))
    });
    stream::iter([first]).chain(rest).boxed()
}

/// Starts one stream; if it has written nothing after `hedge` (or failed before writing), starts a second; the first to write wins and the
/// other is stopped.
pub fn hedged_deltas<E: Send + 'static>(
    mut make: impl FnMut(CancellationToken) -> Deltas<E> + Send + 'static,
    hedge: Duration,
    outer: CancellationToken,
) -> Deltas<E> {
    let race = async move {
        let (mut a, stop_a) = open(&mut make, &outer);
        let early = tokio::select! {
            biased;
            first = &mut a => Some(first),
            () = sleep(hedge) => None,
        };
        let a_failed = match early {
            Some((Some(Err(error)), _)) => Some(error),
            Some((first, rest)) => return follow(first, rest, stop_a),
            None => None,
        };
        let (mut b, stop_b) = open(&mut make, &outer);
        let broke = |error| stream::iter([Err(error)]).boxed();
        if let Some(error) = a_failed {
            return match b.await {
                (Some(Err(_)), _) => broke(error),
                (first, rest) => follow(first, rest, stop_b),
            };
        }
        tokio::select! {
            biased;
            first = &mut a => match first {
                (Some(Err(_)), _) => match b.await {
                    (Some(Err(error)), _) => broke(error),
                    (first, rest) => follow(first, rest, stop_b),
                },
                (first, rest) => follow(first, rest, stop_a),
            },
            second = &mut b => match second {
                (Some(Err(_)), _) => match a.await {
                    (Some(Err(error)), _) => broke(error),
                    (first, rest) => follow(first, rest, stop_a),
                },
                (first, rest) => follow(first, rest, stop_b),
            },
        }
    };
    stream::once(race).flatten().boxed()
}

#[cfg(test)]
#[path = "tutor_ai_tests.rs"]
mod tests;
