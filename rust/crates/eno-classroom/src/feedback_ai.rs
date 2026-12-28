//! `src/lib/classroom/feedback-ai.ts`; unit `shared:lib/classroom#2`, note `shared-lib_classroom-2.md`.
//!
//! The report after a session: the model reads the transcript and writes what the learner and the teacher read, and the next session's plan.
//! It never scores pronunciation, it only explains the words the speech scorer flagged. A mistake it reports must quote what the learner
//! said. The instruction and the shape of the answer come from `rust/contract/classroom-report.json`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use eno_ai::claude_first::{Ai, AiError};
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use indexmap::IndexMap;
use js_compat::{number, text, value::to_text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ai::{
    Content, Hedge, JsonAsk, Role, ThinkingLevel, ask_json_once, data_part, hedged_answer,
    str_field,
};
use crate::focus::{FocusKind, collapse, integer};
use crate::limits::AgeBand;
use crate::plans::{PlanFocus, clean_brief, parse_focus};

#[derive(Default, Deserialize)]
struct Contract {
    /// `FEEDBACK_INSTRUCTION`
    instruction: String,
    /// The answer's schema; its key order reaches the model.
    schema: Value,
}

fn read() -> serde_json::Result<Contract> {
    serde_json::from_str(include_str!("../../../contract/classroom-report.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never sent.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "classroom-report.json");
        Contract::default()
    })
});

/// One exchange. Its `Debug` prints no word of it.
#[derive(Clone, PartialEq)]
pub struct Exchange {
    pub seq: i64,
    pub learner: Option<String>,
    pub avatar: String,
}

impl std::fmt::Debug for Exchange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exchange")
            .field("seq", &self.seq)
            .finish_non_exhaustive()
    }
}

/// A word the speech scorer scored low.
#[derive(Clone, Debug, PartialEq)]
pub struct FlaggedWord {
    pub word: String,
    pub score: f64,
    /// Scored against a known sentence the learner repeated.
    pub reliable: bool,
    pub phonemes: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FeedbackInput {
    pub level: String,
    pub band: AgeBand,
    pub plan_brief: String,
    pub plan_focus: PlanFocus,
    pub working_on: Vec<String>,
    pub turns: Vec<Exchange>,
    /// Worst first.
    pub flagged_words: Vec<FlaggedWord>,
    /// As stored, `{ heard, meant }`.
    pub heard_as: Vec<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MistakeType {
    Grammar,
    Vocabulary,
    WordChoice,
}

impl MistakeType {
    fn of(value: Option<&Value>) -> Option<Self> {
        match value?.as_str()? {
            "grammar" => Some(Self::Grammar),
            "vocabulary" => Some(Self::Vocabulary),
            "word_choice" => Some(Self::WordChoice),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mistake {
    pub said: String,
    pub better: String,
    pub r#type: MistakeType,
    pub why: String,
    pub turn: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewWord {
    pub word: String,
    pub meaning: String,
}

#[derive(Clone, Debug)]
pub struct NextPlan {
    pub brief: String,
    pub focus: PlanFocus,
    pub opening_line: String,
}

#[derive(Clone, Debug)]
pub struct FeedbackDraft {
    pub summary: String,
    pub summary_vi: String,
    pub wins: Vec<String>,
    pub mistakes: Vec<Mistake>,
    /// By the flagged word.
    pub tips: IndexMap<String, String>,
    pub new_words: Vec<NewWord>,
    pub focus_words_used: Vec<String>,
    pub focus_found: Vec<(FocusKind, String)>,
    pub right_again: Vec<String>,
    pub next_plan: NextPlan,
}

#[derive(Debug, thiserror::Error)]
pub enum DraftError {
    #[error(transparent)]
    Ai(#[from] AiError),
    /// Every seat may have answered, but what came is no report we can show.
    #[error("classroom_unusable_report")]
    Unusable,
    #[error("ai_not_configured")]
    NotConfigured,
}

impl DraftError {
    /// `error.status`, for the log.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Ai(AiError::Claude(error)) => error.status,
            Self::Ai(AiError::Gemini(error)) => error.status,
            Self::NotConfigured => Some(503),
            Self::Ai(_) | Self::Unusable => None,
        }
    }
}

fn or_none(text: String) -> String {
    if text.is_empty() {
        "(none)".to_owned()
    } else {
        text
    }
}

fn lines(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join("\n")
}

#[must_use]
pub fn feedback_ask(f: &FeedbackInput) -> JsonAsk {
    let learner = match f.band {
        AgeBand::Adult => "an adult",
        AgeBand::Teen => "a teenager",
        AgeBand::Child | AgeBand::ChildYoung => "a child",
    };
    let plan = format!(
        "Brief: {}\nGoals: {}\nFocus words: {}",
        f.plan_brief,
        or_none(f.plan_focus.goals.join("; ")),
        or_none(f.plan_focus.focus_words.join(", ")),
    );
    let flagged = f.flagged_words.iter().map(|w| {
        let known = if w.reliable {
            ", in a repeat-after-me sentence"
        } else {
            ""
        };
        let sounds = match w.phonemes.as_deref() {
            None | Some("") => String::new(),
            Some(sounds) => format!("; weak sounds: {sounds}"),
        };
        let score = number::to_string(w.score);
        format!("- {} (score {score}/100{known}{sounds})", w.word)
    });
    let heard = f.heard_as.iter().map(|h| {
        let word = |name| to_text(h.get(name));
        format!(
            "- heard \"{}\", probably meant \"{}\"",
            word("heard"),
            word("meant")
        )
    });
    let transcript = f.turns.iter().map(|t| {
        let learner = t.learner.as_deref().filter(|words| !words.is_empty());
        let learner = learner.map(|words| format!("[turn {}] Learner: {words}\n", t.seq));
        let learner = learner.unwrap_or_default();
        format!("{learner}[turn {}] Avatar: {}", t.seq, t.avatar)
    });
    let parts = vec![
        format!("Learner level (CEFR): {}\nLearner: {learner}", f.level),
        data_part("SESSION PLAN", &plan),
        data_part(
            "WORKING ON (earlier recurring mistakes)",
            &or_none(f.working_on.join("\n")),
        ),
        data_part(
            "FLAGGED WORDS (pronunciation, from the speech scorer)",
            &or_none(lines(flagged)),
        ),
        data_part("POSSIBLE MISHEARINGS", &or_none(lines(heard))),
        data_part("TRANSCRIPT", &lines(transcript)),
        "Write the report as JSON.".to_owned(),
    ];
    JsonAsk {
        system: CONTRACT.instruction.clone(),
        contents: vec![Content {
            role: Role::User,
            parts,
        }],
        schema: CONTRACT.schema.clone(),
        max_output_tokens: 6_144,
        thinking: ThinkingLevel::Low,
    }
}

/// Lower case, and everything but `a-z0-9'` one space: "dét" becomes "d t".
fn squash(s: &str) -> String {
    let kept = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '\'';
    let lower = text::to_lower_case(s);
    let words: Vec<&str> = lower
        .split(|c| !kept(c))
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

fn objects(v: Option<&Value>) -> impl Iterator<Item = &Map<String, Value>> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// The first `n` texts that are not blank, each on one line and cut to `max`.
fn strings(v: Option<&Value>, n: usize, max: usize) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(collapse)
        .filter(|s| !s.is_empty())
        .map(|s| text::utf16_truncate(&s, max))
        .take(n)
        .collect()
}

/// No contact details in anything written for a learner.
fn plain(s: &str) -> bool {
    !(contains_phone_number(s) || contains_contact_info(s))
}

/// A mistake the learner really made: its words are in what they said, compared as whole words, in the turn the model names or else in
/// the first turn that has them, whose number it then gets.
fn mistake(m: &Map<String, Value>, by_turn: &IndexMap<i64, String>) -> Option<Mistake> {
    let said = str_field(m, "said", 120);
    let better = str_field(m, "better", 160);
    let r#type = MistakeType::of(m.get("type"))?;
    let words = squash(&said);
    if better.is_empty() || words.is_empty() || squash(&better) == words {
        return None;
    }
    let words = format!(" {words} ");
    let has = |text: &String| !text.is_empty() && format!(" {text} ").contains(&words);
    let named = integer(m.get("turn")).unwrap_or(-1);
    let turn = if by_turn.get(&named).is_some_and(has) {
        named
    } else {
        *by_turn.iter().find(|(_, text)| has(text))?.0
    };
    Some(Mistake {
        said,
        better,
        r#type,
        why: str_field(m, "why", 120),
        turn,
    })
}

/// The answer as a report we can show. An optional item with a contact in it is dropped; one in the summary, the next plan's brief or its
/// first line refuses the whole. Tips only for words that were flagged.
#[must_use]
pub fn accept_feedback(v: &Map<String, Value>, input: &FeedbackInput) -> Option<FeedbackDraft> {
    let summary = str_field(v, "summary", 400);
    if summary.is_empty() {
        return None;
    }
    let by_turn: IndexMap<i64, String> = input
        .turns
        .iter()
        .filter_map(|t| {
            let learner = t.learner.as_deref().filter(|words| !words.is_empty())?;
            Some((t.seq, squash(learner)))
        })
        .collect();
    // The limits count before the contacts are taken out: nothing moves up.
    let mistakes = objects(v.get("mistakes"))
        .filter_map(|m| mistake(m, &by_turn))
        .take(8)
        .filter(|m| plain(&m.said) && plain(&m.better) && plain(&m.why))
        .collect();
    let flagged: HashSet<String> = input
        .flagged_words
        .iter()
        .map(|w| text::to_lower_case(&w.word))
        .collect();
    let mut tips = IndexMap::new();
    for t in objects(v.get("pronunciationTips")) {
        let word = text::to_lower_case(&str_field(t, "word", 40));
        let tip = str_field(t, "tip", 140);
        if !word.is_empty() && !tip.is_empty() && flagged.contains(&word) {
            tips.insert(word, tip);
        }
    }
    tips.retain(|_, tip: &mut String| plain(tip));
    let new_words = objects(v.get("newWords"))
        .map(|w| NewWord {
            word: str_field(w, "word", 40),
            meaning: str_field(w, "meaning", 100),
        })
        .filter(|w| !w.word.is_empty() && !w.meaning.is_empty())
        .take(5)
        .filter(|w| plain(&w.word) && plain(&w.meaning))
        .collect();
    let focus_found = objects(v.get("focusFound"))
        .filter_map(|f| Some((FocusKind::of(f.get("kind"))?, str_field(f, "label", 80))))
        .filter(|(_, label)| !label.is_empty())
        .take(5)
        .filter(|(_, label)| plain(label))
        .collect();
    let plain_strings = |name, n, max| {
        let mut list = strings(v.get(name), n, max);
        list.retain(|s| plain(s));
        list
    };
    let next = v.get("nextPlan").unwrap_or(&Value::Null);
    let mut focus = parse_focus(next);
    for list in [
        &mut focus.goals,
        &mut focus.focus_words,
        &mut focus.recycle,
        &mut focus.drill,
    ] {
        list.retain(|s| plain(s));
    }
    let brief = clean_brief(next.get("brief").unwrap_or(&Value::Null));
    let draft = FeedbackDraft {
        summary,
        summary_vi: str_field(v, "summaryVi", 500),
        wins: plain_strings("wins", 3, 160),
        mistakes,
        tips,
        new_words,
        focus_words_used: plain_strings("focusWordsUsed", 10, 40),
        focus_found,
        right_again: plain_strings("rightAgain", 10, 80),
        next_plan: NextPlan {
            brief: if brief.is_empty() {
                input.plan_brief.clone()
            } else {
                brief
            },
            focus,
            opening_line: next
                .as_object()
                .map(|next| str_field(next, "openingLine", 200))
                .unwrap_or_default(),
        },
    };
    let essential = [
        &draft.summary,
        &draft.summary_vi,
        &draft.next_plan.brief,
        &draft.next_plan.opening_line,
    ];
    if essential.into_iter().any(|s| !plain(s)) {
        return None;
    }
    Some(draft)
}

/// The report and how many calls it took. Nobody waits for it second by second, so the seats have time.
///
/// # Errors
/// When no seat answered, or the answer is no report we can show; that one is not asked again.
pub async fn draft_feedback(
    ai: &Ai,
    input: &FeedbackInput,
) -> Result<(FeedbackDraft, u32), DraftError> {
    let ask = feedback_ask(input);
    let hedge = Hedge {
        primary: Duration::from_secs(45),
        hedge: Duration::from_secs(20),
        backup: Duration::from_secs(40),
        fallback: Duration::from_secs(30),
    };
    let seat = |model, limit, cancel| ask_json_once(ai, &ask, model, limit, Some(cancel));
    let got = hedged_answer(seat, hedge, None).await?;
    let draft = accept_feedback(&got.value, input).ok_or(DraftError::Unusable)?;
    Ok((draft, got.calls))
}

#[cfg(test)]
#[path = "feedback_ai_tests.rs"]
mod tests;
