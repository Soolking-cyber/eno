//! `src/lib/vi-restore.ts`; unit `area:messages#2`, note `area-messages-2.md`.
//!
//! Puts the marks back on Vietnamese typed without them, before machine translation: the box model turns raw "dat coc may thang"
//! into "The Cock may be a staircase." and passes every quality check with it.

use std::borrow::Cow;
use std::sync::LazyLock;

use js_compat::text::{is_space, to_lower_case};
use regress::Regex;

use crate::vi_restore_data::{TABLES, Table};

/// Runs of letters and runs of anything else. `None` only if the pattern does not compile (a test says it does).
static RUNS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"\p{L}+|[^\p{L}]+", "u").ok());

/// A part that is a plain a-z word.
struct Word {
    part: usize,
    lower: String,
}

/// Restore the marks on one line. Punctuation, spaces and every word that already carries a mark are kept. Of a word that gets its
/// marks only the first capital survives: `DAT COC` becomes `Đặt Cọc`.
#[must_use]
pub fn restore_vi_marks(line: &str) -> String {
    let Some(runs) = RUNS.as_ref() else {
        return line.to_owned();
    };
    let parts: Vec<&str> = runs.find_iter(line).map(|m| &line[m.range()]).collect();
    let words: Vec<Word> = parts
        .iter()
        .enumerate()
        .map(|(part, text)| Word {
            part,
            // JavaScript's lower case: the Kelvin sign is a `k`.
            lower: to_lower_case(text),
        })
        .filter(|w| w.lower.bytes().all(|b| b.is_ascii_lowercase()))
        .collect();
    // Words with only spaces between them form a pair; punctuation breaks it.
    let pair_at = |k: usize| -> Option<String> {
        let (a, b) = (words.get(k)?, words.get(k + 1)?);
        let spaced = b.part == a.part + 2 && parts[a.part + 1].chars().all(is_space);
        spaced.then(|| format!("{} {}", a.lower, b.lower))
    };

    let mut out: Vec<Cow<str>> = parts.iter().map(|p| Cow::Borrowed(*p)).collect();
    let mut k = 0;
    while let Some(word) = words.get(k) {
        if let Some((a, b)) = pair_at(k).and_then(|pair| {
            // A phrase one word ahead wins over a corpus pair: 'co ban cong' is có ban công, not cơ bản công.
            let corpus_may = || {
                !pair_at(k + 1).is_some_and(|ahead| TABLES.phrases.contains_key(&*ahead))
                    && !TABLES.words.contains_key(&*word.lower)
            };
            form(&TABLES.phrases, &pair)
                .or_else(|| form(&TABLES.big, &pair).filter(|_| corpus_may()))?
                .split_once(' ')
        }) {
            out[word.part] = as_typed(parts[word.part], a);
            let second = words[k + 1].part;
            out[second] = as_typed(parts[second], b);
            k += 2;
            continue;
        }
        let last = k > 0 && k + 1 == words.len();
        let tail = if last {
            form(&TABLES.tail, &word.lower)
        } else {
            None
        };
        if let Some(found) = tail
            .or_else(|| form(&TABLES.words, &word.lower))
            .or_else(|| form(&TABLES.uni, &word.lower))
        {
            out[word.part] = as_typed(parts[word.part], found);
        }
        k += 1;
    }
    out.concat()
}

fn form(table: &'static Table, key: &str) -> Option<&'static str> {
    table.get(key).map(|form| &**form)
}

/// The form, with a capital when the typed word began with one. The word is plain, so anything but a-z there is a capital.
fn as_typed(typed: &str, form: &'static str) -> Cow<'static, str> {
    let mut rest = form.chars();
    match rest.next() {
        Some(first) if !typed.starts_with(|c: char| c.is_ascii_lowercase()) => {
            Cow::Owned(first.to_uppercase().chain(rest).collect())
        }
        _ => Cow::Borrowed(form),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Recorded {
        /// First and last code point of every range of `\p{L}`.
        letters: Vec<(u32, u32)>,
        lines: Vec<(String, String)>,
    }

    fn recorded() -> Recorded {
        serde_json::from_str(include_str!(
            "../tests/fixtures/area-messages-2-restore.json"
        ))
        .unwrap()
    }

    #[test]
    fn every_recorded_line() {
        let lines = recorded().lines;
        assert!(lines.len() > 600);
        for (line, expected) in lines {
            assert_eq!(restore_vi_marks(&line), expected, "{line:?}");
        }
    }

    #[test]
    fn the_same_characters_are_letters() {
        let all: String = (0..=0x0010_ffff).filter_map(char::from_u32).collect();
        let mut got: Vec<(u32, u32)> = Vec::new();
        for run in RUNS.as_ref().unwrap().find_iter(&all) {
            let mut chars = all[run.range()].chars().map(u32::from);
            let first = chars.next().unwrap();
            // Every second run is letters, and U+0000 is none.
            got.push((first, chars.next_back().unwrap_or(first)));
        }
        let letters: Vec<_> = got.into_iter().skip(1).step_by(2).collect();
        assert_eq!(letters, recorded().letters);
    }
}
