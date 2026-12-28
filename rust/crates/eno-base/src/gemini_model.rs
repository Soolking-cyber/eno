//! `src/lib/gemini-model.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.
//!
//! Others also import `BACKGROUND_MODEL`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

/// `thinkingConfig` as `quickThinking` writes it: a level or a budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_budget: Option<u32>,
}

pub const THINKING_ROOM: u32 = 1024;

/// A 1.x or 2.x model takes a budget and refuses a level; every other name takes a level.
#[must_use]
pub fn takes_thinking_level(m: &str) -> bool {
    !(m.starts_with("gemini-1.") || m.starts_with("gemini-2."))
}

/// The least thinking `m` allows, and `maxOutputTokens` with room for it beside an answer of `answer` tokens.
#[must_use]
pub fn quick_thinking(m: &str, answer: u32) -> (ThinkingConfig, u32) {
    if takes_thinking_level(m) {
        let config = ThinkingConfig {
            thinking_level: Some("LOW"),
            thinking_budget: None,
        };
        (config, answer.saturating_add(THINKING_ROOM))
    } else {
        let config = ThinkingConfig {
            thinking_level: None,
            thinking_budget: Some(0),
        };
        (config, answer)
    }
}

pub const CLAUDE_MODEL: &str = "claude-sonnet-5-6";

pub const CLAUDE_SECOND_READER_MODEL: &str = "claude-opus-5-6";

pub const FLASH_LITE_MODEL: &str = "gemini-3.5-flash-lite";

pub const BACKGROUND_MODEL: &str = FLASH_LITE_MODEL;

pub const GEMINI_MODEL: &str = "gemini-4-hydrogen";

pub const GEMINI_MODEL_FALLBACK: &str = "gemini-3.8-flash";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn as_the_typescript_asks() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/gemini-model.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["names"].is_object() {
                let ours = json!({
                    "GEMINI_MODEL": GEMINI_MODEL, "GEMINI_MODEL_FALLBACK": GEMINI_MODEL_FALLBACK,
                    "FLASH_LITE_MODEL": FLASH_LITE_MODEL, "BACKGROUND_MODEL": BACKGROUND_MODEL,
                    "CLAUDE_MODEL": CLAUDE_MODEL, "CLAUDE_SECOND_READER_MODEL": CLAUDE_SECOND_READER_MODEL,
                    "THINKING_ROOM": THINKING_ROOM,
                });
                assert_eq!(ours, case["names"]);
                continue;
            }
            let model = case["model"].as_str().unwrap();
            let answer = u32::try_from(case["answer"].as_u64().unwrap()).unwrap();
            assert_eq!(takes_thinking_level(model), case["takes"], "{line}");
            let (config, max) = quick_thinking(model, answer);
            let ours = json!({ "thinkingConfig": config, "maxOutputTokens": max });
            assert_eq!(ours, case["quick"], "{line}");
            n += 1;
        }
        assert!(n > 20, "{n}");
    }
}
