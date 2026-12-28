//! `src/lib/classroom/reply-parts.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! A whole reply cut for its voice: at every sentence end, a short part joined to the next one. The words are never logged.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{is_space, utf16_len};

/// In UTF-16 units.
pub const MIN_PART_CHARS: usize = 40;

fn add(to: &mut String, text: &str) {
    if !to.is_empty() {
        to.push(' ');
    }
    to.push_str(text);
}

#[must_use]
pub fn reply_parts(value: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    let mut sentence = String::new();
    for word in value.split(is_space).filter(|w| !w.is_empty()) {
        add(&mut sentence, word);
        if word.ends_with(['.', '!', '?', '…']) {
            sentences.push(std::mem::take(&mut sentence));
        }
    }
    if !sentence.is_empty() {
        sentences.push(sentence);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut carry = String::new();
    for sentence in &sentences {
        add(&mut carry, sentence);
        if utf16_len(&carry) >= MIN_PART_CHARS {
            parts.push(std::mem::take(&mut carry));
        }
    }
    if !carry.is_empty() {
        match parts.last_mut() {
            Some(last) => add(last, &carry),
            None => parts.push(carry),
        }
    }
    parts
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_reply_is_cut_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-parts.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "replyParts" {
                assert_eq!(
                    json!(reply_parts(case[1][0].as_str().unwrap())),
                    case[2],
                    "{line}"
                );
                seen += 1;
            }
        }
        assert!(seen > 100, "{seen}");
    }
}
