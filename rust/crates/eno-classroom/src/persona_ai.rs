//! `src/lib/classroom/persona-ai.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! "Write with AI": the avatar's character note and greeting, drafted from the teacher's own profile and the chips they picked. The
//! teacher reads and edits the draft; nothing is stored from here.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;
use std::time::Duration;

use eno_ai::claude_first::{Ai, AiError};
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use js_compat::text::is_space;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::ai::{
    Answer, Content, Hedge, JsonAsk, Role, ThinkingLevel, ask_json_once, data_part, hedged_answer,
    str_field,
};
use crate::constants::words;
use crate::persona::{PERSONA_MAX, Traits};

const GREETING_MAX: usize = 200;
const HEDGE: Hedge = Hedge {
    primary: Duration::from_secs(20),
    hedge: Duration::from_secs(9),
    backup: Duration::from_secs(15),
    fallback: Duration::from_secs(12),
};
const RETRY_HEDGE: Hedge = Hedge {
    hedge: Duration::from_secs(8),
    ..HEDGE
};

#[derive(Default, Deserialize)]
struct Contract {
    /// `PERSONA_INSTRUCTION`
    instruction: String,
    /// The answer's schema; its key order reaches the model.
    schema: Value,
}

fn read() -> serde_json::Result<Contract> {
    serde_json::from_str(include_str!("../../../contract/classroom-persona.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never sent.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "classroom-persona.json");
        Contract::default()
    })
});

words! {
    /// Why a draft is not one the teacher may keep.
    PersonaRejection { Empty = "empty", Length = "length", Contact = "contact", Placeholder = "placeholder" }
}

impl PersonaRejection {
    /// What the model is told when it is asked again.
    const fn retry_note(self) -> &'static str {
        match self {
            Self::Empty => {
                "Your previous answer could not be used. Fill both fields with plain sentences."
            }
            Self::Length => {
                "Your previous answer had the wrong length: persona 70–150 words, greeting at most 25 words."
            }
            Self::Contact => {
                "Your previous answer contained contact details. Remove every phone number, email, link and social handle."
            }
            Self::Placeholder => {
                "Your previous answer contained brackets, placeholders, headings or a list. Write plain sentences only."
            }
        }
    }
}

/// No `Debug`: it holds what the teacher wrote about themselves.
#[derive(Clone)]
pub struct PersonaRequest {
    pub avatar_name: String,
    pub traits: Traits,
    /// Lines from the profile, without a name, a phone, an email or a photo.
    pub facts: Vec<String>,
    /// What the teacher wrote so far.
    pub own_text: String,
}

/// The model that answered and its error reach nobody, so they are not here.
#[derive(Clone, PartialEq)]
pub enum PersonaDraft {
    Ok {
        persona: String,
        greeting: String,
    },
    /// No answer. `calls` is an estimate, as in TypeScript: a round that failed counts as one.
    Model {
        calls: u32,
    },
    Rejected {
        reason: PersonaRejection,
        calls: u32,
    },
}

fn or<'a>(text: &'a str, empty: &'a str) -> &'a str {
    if text.is_empty() { empty } else { text }
}

fn persona_ask(req: &PersonaRequest, retry: Option<PersonaRejection>) -> JsonAsk {
    let facts = if req.facts.is_empty() {
        "- (none)".to_owned()
    } else {
        let facts: Vec<String> = req.facts.iter().map(|fact| format!("- {fact}")).collect();
        facts.join("\n")
    };
    let topics: Vec<&str> = req.traits.topics.iter().map(|t| t.label().en).collect();
    let data = format!(
        "TEACHER PROFILE:\n{facts}\n\nCHOSEN CHIPS:\nAvatar name: {}\nTone: {}\nPace: {}\nTopics: {}\n\nTHE TEACHER'S OWN NOTE:\n{}",
        or(&req.avatar_name, "(not set)"),
        req.traits.tone.label().en,
        req.traits.pace.label().en,
        or(&topics.join(", "), "(none)"),
        or(&req.own_text, "(empty)"),
    );
    let mut task =
        "Write the character note and greeting described in your instructions.".to_owned();
    if let Some(reason) = retry {
        task.push(' ');
        task.push_str(reason.retry_note());
    }
    JsonAsk {
        system: CONTRACT.instruction.clone(),
        contents: vec![Content {
            role: Role::User,
            parts: vec![data_part("TEACHER DATA", &data), task],
        }],
        schema: CONTRACT.schema.clone(),
        max_output_tokens: 4096,
        thinking: ThinkingLevel::Low,
    }
}

/// `split(/\s+/).length` of a text whose white space is single spaces.
fn words_in(text: &str) -> usize {
    text.split(' ').count()
}

/// `/^\s*(?:#|[-*•]\s)/m`: a line that starts as a heading or a list does. JavaScript knows four ends of a line, all of them space.
fn has_list_or_heading(raw: &str) -> bool {
    let ends = ['\n', '\r', '\u{2028}', '\u{2029}'];
    let starts = raw.match_indices(ends).map(|(at, end)| at + end.len());
    std::iter::once(0).chain(starts).any(|at| {
        let line = raw[at..].trim_start_matches(|c| is_space(c) && !ends.contains(&c));
        let item = line.strip_prefix(['-', '*', '•']);
        line.starts_with('#') || item.is_some_and(|rest| rest.starts_with(is_space))
    })
}

/// The persona and the greeting, if the teacher may keep them.
fn accept_persona(answer: &Map<String, Value>) -> Result<(String, String), PersonaRejection> {
    let persona = str_field(answer, "persona", usize::try_from(PERSONA_MAX).unwrap_or(0));
    let greeting = str_field(answer, "greeting", GREETING_MAX);
    if persona.is_empty() || greeting.is_empty() {
        return Err(PersonaRejection::Empty);
    }
    if !(40..=190).contains(&words_in(&persona)) || words_in(&greeting) > 30 {
        return Err(PersonaRejection::Length);
    }
    let both = format!("{persona}\n{greeting}");
    if contains_phone_number(&both) || contains_contact_info(&both) {
        return Err(PersonaRejection::Contact);
    }
    // The texts are on one line by now, so lists are looked for in what the model wrote.
    let raw = ["persona", "greeting"].map(|name| answer.get(name).and_then(Value::as_str));
    let raw: Vec<&str> = raw.into_iter().flatten().collect();
    if both.contains(['[', ']', '{', '}', '<', '>']) || has_list_or_heading(&raw.join("\n")) {
        return Err(PersonaRejection::Placeholder);
    }
    Ok((persona, greeting))
}

/// One round. Every call gets marks of its own around the data.
async fn round(
    ai: &Ai,
    req: &PersonaRequest,
    hedge: Hedge,
    retry: Option<PersonaRejection>,
) -> Result<Answer, AiError> {
    let seat = |model, timeout, cancel| async move {
        ask_json_once(ai, &persona_ask(req, retry), model, timeout, Some(cancel)).await
    };
    hedged_answer(seat, hedge, None).await
}

/// The first answer, and one more that is told why when the gate refuses it.
pub async fn draft_persona(ai: &Ai, req: &PersonaRequest) -> PersonaDraft {
    let mut calls = 0;
    let mut refused = None;
    for hedge in [HEDGE, RETRY_HEDGE] {
        let Ok(answer) = round(ai, req, hedge, refused).await else {
            return PersonaDraft::Model { calls: calls + 1 };
        };
        calls += answer.calls;
        match accept_persona(&answer.value) {
            Ok((persona, greeting)) => return PersonaDraft::Ok { persona, greeting },
            Err(reason) => refused = Some(reason),
        }
    }
    PersonaDraft::Rejected {
        reason: refused.unwrap_or(PersonaRejection::Empty),
        calls,
    }
}

#[cfg(test)]
#[path = "persona_ai_tests.rs"]
mod tests;
