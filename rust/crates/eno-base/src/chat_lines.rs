//! `src/lib/chat-lines.ts`: the lines eno's own server writes into a chat, the bell and a push. They are stored as "VI · EN", and a reader
//! gets the half in their language.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use regress::Regex;
use serde::Deserialize;

/// One stored line and its parts. `mark` is the picture in front of it, or empty.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SystemLine {
    pub mark: String,
    pub vi: String,
    pub en: String,
    pub stored: String,
}

impl SystemLine {
    fn head(&self, lang: &str) -> String {
        marked(&self.mark, half(&self.vi, &self.en, lang))
    }
}

/// Longest first, so that no line takes the match of one it begins. Written by `scripts/contract/export.ts` from the constants of the
/// TypeScript, letter by letter: a changed letter shows a reader both languages.
pub static SYSTEM_LINES: LazyLock<Vec<SystemLine>> = LazyLock::new(|| {
    let lines = serde_json::from_str(include_str!("../../../contract/chat-lines.json"));
    lines.unwrap_or_else(|error| {
        tracing::error!(%error, "[chat-lines] the contract cannot be read");
        Vec::new()
    })
});

/// The languages with a half of their own.
pub const TWO_LANGS: [&str; 2] = ["vi", "en"];

/// A picture, then the first " · " that leaves something on both sides.
static LINE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(
        r"^(?:(\p{Extended_Pictographic}\u{FE0F}?) )?([\s\S]+?) · ([\s\S]+)$",
        "u",
    )
    .ok()
});

/// What eno itself writes behind a line: an amount (" — 3,000,000 đ", " 2.000.000 ₫") or the length of a call (" · 3:12").
static ENO_TAIL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(
        r"^(?: — | )[0-9]{1,3}(?:[.,][0-9]{3})*[ \u00a0\u202f][đ₫]$|^ · [0-9]+(?::[0-9]{2}){1,2}$",
        "u",
    )
    .ok()
});

fn marked(mark: &str, text: &str) -> String {
    if mark.is_empty() {
        text.to_owned()
    } else {
        format!("{mark} {text}")
    }
}

#[must_use]
pub fn half<'a>(vi: &'a str, en: &'a str, lang: &str) -> &'a str {
    if lang == "vi" { vi } else { en }
}

/// The reader's half with what stands behind the line, if `follows` takes that.
fn localize(text: &str, lang: &str, follows: impl Fn(&str) -> bool) -> Option<String> {
    if !TWO_LANGS.contains(&lang) {
        return None;
    }
    SYSTEM_LINES.iter().find_map(|line| {
        let rest = text.strip_prefix(line.stored.as_str())?;
        (rest.is_empty() || follows(rest)).then(|| line.head(lang) + rest)
    })
}

/// A system line in the reader's half, with nothing behind it but eno's own amount or length. `None` for every other text: what a person
/// wrote goes to translation.
#[must_use]
pub fn localize_system_line(text: &str, lang: &str) -> Option<String> {
    localize(text, lang, |rest| {
        ENO_TAIL
            .as_ref()
            .is_some_and(|tail| tail.find(rest).is_some())
    })
}

/// The same with anything after a space, a person's note too, which stays as written. ⛔ Only for text that is never translated by machine
/// (the bell, a push).
#[must_use]
pub fn localize_line_head(text: &str, lang: &str) -> Option<String> {
    localize(text, lang, |rest| rest.starts_with(' '))
}

/// The Vietnamese and the English half of a stored line, each with its mark, for a push. A text of another shape is both halves.
#[must_use]
pub fn halves_of(stored: &str) -> (String, String) {
    let parts = LINE.as_ref().and_then(|line| line.find(stored));
    let part = |n| {
        let found = parts.as_ref()?.group(n)?;
        stored.get(found)
    };
    let (Some(vi), Some(en)) = (part(2), part(3)) else {
        tracing::error!("[chat-phrases] not a \"VI · EN\" line, left out");
        return (stored.to_owned(), stored.to_owned());
    };
    let mark = part(1).unwrap_or_default();
    (marked(mark, vi), marked(mark, en))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calls_card_text, category_pages::tests::recorded, teachers_thread_lines};

    #[test]
    fn the_lines_are_there() {
        assert!(LINE.is_some() && ENO_TAIL.is_some());
        assert_eq!(SYSTEM_LINES.len(), 19);
        for stored in [
            calls_card_text::CALL_DONE_LINE,
            calls_card_text::CALL_MISSED_LINE,
            calls_card_text::CALL_FAILED_LINE,
            calls_card_text::CALL_REQUEST_TEXT,
            calls_card_text::MISSED_TEXT,
            teachers_thread_lines::TEACHER_SHARED_LINE,
            teachers_thread_lines::TEACHER_VIDEO_ASK_LINE,
        ] {
            assert!(
                SYSTEM_LINES.iter().any(|line| line.stored == stored),
                "{stored}"
            );
        }
        assert_eq!(
            halves_of(calls_card_text::CALL_REQUEST_TEXT),
            (
                "📞 Muốn gọi cho bạn".to_owned(),
                "📞 Would like to call you".to_owned()
            )
        );
    }

    #[test]
    fn as_in_typescript() {
        type Case = (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
        );
        let cases: Vec<Case> = recorded(
            "lines",
            include_str!("../tests/fixtures/shared-lib-7-lines.jsonl"),
        );
        let (mut lines, mut heads) = (0, 0);
        for (text, lang, line, head, vi, en) in &cases {
            assert_eq!(localize_system_line(text, lang), *line, "{text:?} {lang}");
            assert_eq!(localize_line_head(text, lang), *head, "{text:?} {lang}");
            assert_eq!(halves_of(text), (vi.clone(), en.clone()), "{text:?}");
            lines += u32::from(line.is_some());
            heads += u32::from(head.is_some());
        }
        assert!(lines > 20 && heads > lines);
    }
}
