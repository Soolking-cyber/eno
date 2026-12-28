//! `src/lib/chat-phrases.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! The chat lines eno wrote itself, for a reader of Vietnamese or English: they are shown in that language and never translated by machine.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use js_compat::text::trim;

use crate::chat_lines::{TWO_LANGS, half, localize_system_line};
use crate::openers::{Bilingual, one_tap_phrases};

/// By each half as it is sent.
static ONE_TAP: LazyLock<HashMap<&'static str, &'static Bilingual>> = LazyLock::new(|| {
    let phrases = one_tap_phrases().iter();
    phrases.flat_map(|p| [(&*p.en, p), (&*p.vi, p)]).collect()
});

/// The reader's own words for a line eno wrote: a system line, or a sentence offered for one tap. `None` when anybody else's words are in
/// it, and for a reader of any other language.
#[must_use]
pub fn localize_chat_text(text: &str, lang: &str) -> Option<String> {
    if !TWO_LANGS.contains(&lang) {
        return None;
    }
    localize_system_line(text, lang).or_else(|| {
        let phrase = ONE_TAP.get(trim(text))?;
        Some(half(&phrase.vi, &phrase.en, lang).to_owned())
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_recorded_text() {
        let lines = include_str!("../tests/fixtures/area-messages-1-phrases.jsonl").lines();
        let (mut fixed, mut left) = (0, 0);
        for line in lines {
            let (text, lang, expected): (String, String, Option<String>) =
                serde_json::from_str(line).unwrap();
            let got = localize_chat_text(&text, &lang);
            assert_eq!(got, expected, "{text:?} {lang}");
            *(if got.is_some() { &mut fixed } else { &mut left }) += 1;
        }
        assert!(fixed > 250 && left > 250);
    }
}
