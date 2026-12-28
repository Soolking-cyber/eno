//! `src/lib/severe-abuse-words.ts`; unit `shared:lib#52`, note `shared-lib-52.md`.
//!
//! The severe words that are refused in chat, reviews and the help centre. The list is `contract/severe-abuse-words.json`, exported
//! from the TypeScript, where the reasons for every word stand. The matcher is the accent-aware reading of `buildTermMatcher` in
//! `publish-guard.ts` with its two options for this list, `accentedOnly` and `overlapping`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use js_compat::text::{nfc, nfd, to_lower_case};
use regress::Regex;
use serde::Deserialize;
use serde::Serialize;

use crate::fold::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SevereCategory {
    Slur,
    Minors,
    Solicitation,
    Threat,
}

impl SevereCategory {
    /// The word in the counter's key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slur => "slur",
            Self::Minors => "minors",
            Self::Solicitation => "solicitation",
            Self::Threat => "threat",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WordList {
    terms: Terms,
    /// Without accents these are everyday phrases, so they count only when typed with their own.
    #[serde(rename = "accentedOnly")]
    accented_only: HashSet<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Terms {
    slur: Vec<String>,
    minors: Vec<String>,
    solicitation: Vec<String>,
    threat: Vec<String>,
}

fn read_list() -> serde_json::Result<WordList> {
    serde_json::from_str(include_str!("../../../contract/severe-abuse-words.json"))
}

struct Term {
    /// Folded: what is searched, and what the caller is told.
    key: String,
    category: SevereCategory,
    /// The syllables of the Vietnamese spelling; `None` where the term has no accents.
    syllables: Option<Vec<Option<Syllable>>>,
    accented_only: bool,
}

/// By the ASCII word a term begins with. No term begins with all the words of another, so at most one stands at a place.
type Matcher = HashMap<String, Vec<Term>>;

fn build(list: WordList) -> Matcher {
    let mut matcher = Matcher::new();
    let WordList {
        terms,
        accented_only,
    } = list;
    for (category, spellings) in [
        (SevereCategory::Slur, terms.slur),
        (SevereCategory::Minors, terms.minors),
        (SevereCategory::Solicitation, terms.solicitation),
        (SevereCategory::Threat, terms.threat),
    ] {
        for spelling in spellings {
            let key = fold(&normalize_apostrophes(&spelling));
            let term = Term {
                category,
                syllables: is_accented(&spelling)
                    .then(|| spelling.split(' ').map(syllable).collect()),
                accented_only: accented_only.contains(&spelling),
                key,
            };
            let first = ascii_word(&term.key).to_owned();
            matcher.entry(first).or_default().push(term);
        }
    }
    matcher
}

/// The file is compiled in and a test reads it, so the empty list is never used.
static MATCHER: LazyLock<Matcher> = LazyLock::new(|| {
    build(read_list().unwrap_or_else(|error| {
        tracing::error!(%error, "severe-abuse-words.json");
        WordList::default()
    }))
});

/// `\p{M}` belongs to the letter before it.
static WORD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[\p{L}\p{M}\p{N}]+", "u").ok());
static STARTS_WITH_MARK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^\p{M}", "u").ok());

/// The first severe term of the text and its category. The term is the list's, folded, never the writer's words.
#[must_use]
pub fn find_severe_abuse(text: Option<&str>) -> Option<(&'static str, SevereCategory)> {
    let text = normalize_apostrophes(text?);
    let hits = hits(&fold(&text));
    if hits.is_empty() {
        return None;
    }
    let words = is_accented(&text).then(|| words_of(&text));
    hits.into_iter()
        .find(|term| match &words {
            None => !term.accented_only,
            Some(words) => holds(term, words),
        })
        .map(|term| (term.key.as_str(), term.category))
}

/// Every term between word boundaries, by where it starts; terms may overlap.
fn hits(folded: &str) -> Vec<&'static Term> {
    let mut hits = Vec::new();
    let mut at = 0;
    while let Some(rest) = folded.get(at..) {
        let word = ascii_word(rest);
        if !word.is_empty() {
            let here = MATCHER.get(word).into_iter().flatten().find(|term| {
                rest.strip_prefix(term.key.as_str())
                    .is_some_and(|after| ascii_word(after).is_empty())
            });
            hits.extend(here);
        }
        // Past the word and the one character after it, which is no part of a word.
        let Some(next) = rest.get(word.len()..).and_then(|r| r.chars().next()) else {
            break;
        };
        at += word.len() + next.len_utf8();
    }
    hits
}

/// JavaScript's `\w` without the `u` flag is ASCII: "дkike" holds the word, "kike_x" does not.
fn ascii_word(s: &str) -> &str {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    s.get(..end).unwrap_or_default()
}

struct Word {
    folded: String,
    accented: bool,
    syllable: Option<Syllable>,
}

fn words_of(text: &str) -> Vec<Word> {
    let text = nfc(text);
    let Some(word) = WORD.as_ref() else {
        return Vec::new();
    };
    word.find_iter(&text)
        .filter_map(|found| text.get(found.range()))
        .map(|word| Word {
            folded: fold(word),
            accented: is_accented(word),
            syllable: syllable(word),
        })
        .collect()
}

/// Whether the accents of an accented text allow the term. Where no run of words makes the term, nothing clears it: it counts, except
/// for a term that needs its accents.
fn holds(term: &Term, words: &[Word]) -> bool {
    let Some(syllables) = &term.syllables else {
        return true;
    };
    let mut located = false;
    for span in words.windows(syllables.len()) {
        if !term.key.split(' ').eq(span.iter().map(|w| &*w.folded)) {
            continue;
        }
        located = true;
        let spelled = span.iter().zip(syllables).all(|(word, wanted)| {
            if term.accented_only {
                word.syllable.is_some() && word.syllable == *wanted
            } else {
                // Typed without accents, or with ones no Vietnamese word has: its letters are enough.
                !word.accented || word.syllable.is_none() || word.syllable == *wanted
            }
        });
        if spelled {
            return true;
        }
    }
    !located && !term.accented_only
}

/// One syllable with its accents, wherever the tone mark sits ("hoá" is "hóa").
#[derive(Debug, PartialEq)]
struct Syllable {
    letters: String,
    marks: BTreeSet<char>,
    has_d_bar: bool,
}

/// `None` where the marks are no Vietnamese spelling.
fn syllable(word: &str) -> Option<Syllable> {
    let word = to_lower_case(&nfd(word));
    if STARTS_WITH_MARK.as_ref()?.find(&word).is_some() {
        return None;
    }
    let marks: BTreeSet<char> = word.chars().filter(is_combining).collect();
    // Grave, acute, tilde, hook, dot below: at most one. Then circumflex, breve and horn.
    let is_tone =
        |m: &&char| matches!(m, '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}');
    let is_vowel_mark = |m: &&char| matches!(m, '\u{302}' | '\u{306}' | '\u{31b}');
    let tones = marks.iter().filter(is_tone).count();
    let vowel_marks = marks.iter().filter(is_vowel_mark).count();
    if tones > 1 || tones + vowel_marks < marks.len() {
        return None;
    }
    let letters = word.chars().filter(|c| !is_combining(c));
    Some(Syllable {
        letters: letters.map(|c| if c == 'đ' { 'd' } else { c }).collect(),
        has_d_bar: word.contains('đ'),
        marks,
    })
}

fn is_combining(c: &char) -> bool {
    ('\u{300}'..='\u{36f}').contains(c)
}

fn is_accented(s: &str) -> bool {
    s.contains(['đ', 'Đ']) || nfd(s).chars().any(|c| is_combining(&c))
}

/// A curly or a phone's apostrophe reads like the list's.
fn normalize_apostrophes(s: &str) -> String {
    s.replace(['‘', '’', 'ʼ', '`', '´'], "'")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_and_no_term_hides_another() {
        let list = read_list().unwrap();
        let (terms, only) = (list.terms, list.accented_only);
        assert_eq!(
            [
                terms.slur.len(),
                terms.minors.len(),
                terms.solicitation.len(),
                terms.threat.len(),
                only.len()
            ],
            [43, 24, 24, 943, 9]
        );
        let all: Vec<&Term> = MATCHER.values().flatten().collect();
        assert_eq!(all.len(), 1034);
        assert_eq!(all.iter().filter(|t| t.accented_only).count(), 9);
        assert_eq!(all.iter().filter(|t| t.syllables.is_some()).count(), 30);
        let keys: HashSet<&str> = all.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys.len(), 1034);
        for term in all {
            for (end, _) in term.key.match_indices(' ') {
                assert!(!keys.contains(&term.key[..end]), "{}", term.key);
            }
            let syllables = term.syllables.iter().flatten();
            assert!(syllables.clone().all(Option::is_some), "{}", term.key);
        }
    }

    #[test]
    fn every_term_in_capitals_is_found_in_its_category() {
        let terms = read_list().unwrap().terms;
        for (category, list) in [
            (SevereCategory::Slur, terms.slur),
            (SevereCategory::Minors, terms.minors),
            (SevereCategory::Solicitation, terms.solicitation),
            (SevereCategory::Threat, terms.threat),
        ] {
            for term in list {
                let found = find_severe_abuse(Some(&js_compat::text::to_upper_case(&term)));
                assert_eq!(found, Some((&*fold(&term), category)), "{term}");
            }
        }
    }

    /// `oracle/words.ts` recorded them from the TypeScript: `[text]` or `[text, term, category]`.
    #[test]
    fn finds_what_the_typescript_finds() {
        assert_eq!(find_severe_abuse(None), None);
        let mut compared = 0;
        for line in include_str!("../tests/fixtures/shared-lib-52-words.jsonl").lines() {
            let case: Vec<String> = serde_json::from_str(line).unwrap();
            let found = find_severe_abuse(Some(&case[0])).map(|(term, c)| (term, c.as_str()));
            let expected = case.get(1).map(|term| (term.as_str(), case[2].as_str()));
            assert_eq!(found, expected, "{line}");
            compared += 1;
        }
        assert!(compared > 900, "{compared}");
    }
}
