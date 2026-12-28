//! `src/lib/chat-phrasebook.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! Fixed translations of the commonest short chat lines between Vietnamese and English, which the box model gets wrong. The tables are
//! `contract/chat-phrasebook.json`, exported from the TypeScript, where the reasons for single entries stand.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use eno_base::chat_lang::deaccent;
use indexmap::IndexMap;
use js_compat::text::{is_space, nfc, to_lower_case, trim};
use regress::Regex;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Tables {
    /// In their order: of two spellings with one key the later one counts.
    vi_en: IndexMap<String, String>,
    en_vi: IndexMap<String, String>,
    /// Found only as written with their marks, because the bare form is a message of its own.
    marked_only: HashSet<String>,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str(include_str!("../../../contract/chat-phrasebook.json"))
}

type Lookup = HashMap<String, String>;

struct Book {
    vi_marked: Lookup,
    vi_bare: Lookup,
    en: Lookup,
}

/// The file is compiled in and a test reads it, so the empty book is never used.
static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let tables = read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "chat-phrasebook.json");
        Tables::default()
    });
    let vi = &tables.vi_en;
    let bare = vi.iter().filter(|(k, _)| !tables.marked_only.contains(*k));
    Book {
        vi_marked: vi.iter().map(|(k, v)| (marked_key(k), v.clone())).collect(),
        vi_bare: bare.map(|(k, v)| (phrase_key(k), v.clone())).collect(),
        en: tables
            .en_vi
            .iter()
            .map(|(k, v)| (phrase_key(k), v.clone()))
            .collect(),
    }
});

struct Patterns {
    /// All but letters and digits.
    between_words: Regex,
    picture: Regex,
    punctuation: Regex,
}

/// `None` only if a pattern does not compile (a test says they do).
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some(Patterns {
        between_words: u(r"[^\p{L}\p{N}]+")?,
        picture: u(r"^[\p{Extended_Pictographic}\p{Emoji_Modifier}\u200D\uFE0F]")?,
        punctuation: u(r"^\p{P}")?,
    })
});

const VI_MARK: &str = "àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ";
/// The old and the new place of a tone are both in use (khoẻ, khỏe).
const TONE_FOLD: [(&str, &str); 15] = [
    ("oẻ", "ỏe"),
    ("oè", "òe"),
    ("oé", "óe"),
    ("oẽ", "õe"),
    ("oẹ", "ọe"),
    ("oả", "ỏa"),
    ("oà", "òa"),
    ("oá", "óa"),
    ("oã", "õa"),
    ("oạ", "ọa"),
    ("uỷ", "ủy"),
    ("uỳ", "ùy"),
    ("uý", "úy"),
    ("uỹ", "ũy"),
    ("uỵ", "ụy"),
];

fn words(text: &str) -> String {
    let text = text.replace(['’', '\''], "");
    let spaced = match PATTERNS.as_ref() {
        Some(patterns) => patterns.between_words.replace_all(&text, " "),
        None => text,
    };
    trim(&spaced).to_owned()
}

/// The line in lower case with its marks, every tone in one place, and only its words.
#[must_use]
pub fn marked_key(s: &str) -> String {
    let lower = to_lower_case(&nfc(s));
    let folded = TONE_FOLD
        .iter()
        .fold(lower, |text, (old, new)| text.replace(old, new));
    words(&folded)
}

/// The same without marks.
#[must_use]
pub fn phrase_key(s: &str) -> String {
    words(&to_lower_case(&deaccent(s)))
}

/// Where the last characters begin that `of` accepts.
fn tail_start(text: &str, of: impl Fn(char) -> bool) -> usize {
    text.trim_end_matches(of).len()
}

fn is(pattern: &Regex, c: char) -> bool {
    pattern.find(c.encode_utf8(&mut [0; 4])).is_some()
}

/// The fixed translation of a whole line, from Vietnamese to English or back. A line that asks gets an answer that asks.
#[must_use]
pub fn phrasebook(text: &str, source: &str, target: &str) -> Option<String> {
    let patterns = PATTERNS.as_ref()?;
    let line = nfc(text);
    let mut lower = line.chars().flat_map(char::to_lowercase);
    let marked = source == "vi" && lower.any(|c| VI_MARK.contains(c));
    let key = if marked {
        marked_key(&line)
    } else {
        phrase_key(&line)
    };
    let table = match (source, target) {
        ("vi", "en") if marked => &BOOK.vi_marked,
        ("vi", "en") => &BOOK.vi_bare,
        ("en", "vi") => &BOOK.en,
        _ => return None,
    };
    let mut hit = table.get(&key)?.clone();

    // Pictures at the end ride along.
    let pictures = |c| is_space(c) || is(&patterns.picture, c);
    let (said, tail) = line.split_at(tail_start(&line, pictures));
    let signs = |c| is_space(c) || is(&patterns.punctuation, c);
    let asks = said[tail_start(said, signs)..].contains(['?', '？']);
    if asks && !hit.ends_with('?') {
        // `Em khỏe?` asks how YOU are, never `I'm fine?`; `Rồi?` is no `Yes?`.
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let names_speaker = hit.starts_with("Tôi ")
            || hit
                .strip_prefix('I')
                .is_some_and(|rest| !rest.starts_with(word));
        if names_speaker || ["rồi", "roi", "rồi ạ", "roi a"].contains(&&*key) {
            return None;
        }
        hit.push('?');
    }
    let tail = trim(tail);
    if !tail.is_empty() {
        hit = format!("{hit} {tail}");
    }
    Some(hit)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn the_book_is_read() {
        assert!(PATTERNS.is_some());
        let tables = read_tables().unwrap();
        assert!(tables.vi_en.len() > 180 && tables.en_vi.len() > 80);
        assert_eq!(tables.marked_only.len(), 3);
    }

    #[test]
    fn every_recorded_line() {
        /// A line, both keys, and its translation from Vietnamese, from English, and between other languages.
        type Line = (String, String, String, [Option<String>; 3]);
        let lines = include_str!("../tests/fixtures/area-messages-1-phrasebook.jsonl").lines();
        let mut hits = 0;
        for line in lines {
            let (text, marked, bare, expected): Line = serde_json::from_str(line).unwrap();
            assert_eq!(marked_key(&text), marked, "{text:?}");
            assert_eq!(phrase_key(&text), bare, "{text:?}");
            let got = [("vi", "en"), ("en", "vi"), ("vi", "ko")]
                .map(|(source, target)| phrasebook(&text, source, target));
            assert_eq!(got, expected, "{text:?}");
            hits += got.iter().flatten().count();
        }
        assert!(hits > 600);
    }

    #[test]
    fn a_hostile_line_is_quick() {
        for end in ["👍", "?", " ", "👍?", "\u{301}"] {
            let text = format!("ok{0}thanks{0}", end.repeat(2400));
            let started = Instant::now();
            let _ = phrasebook(&text, "en", "vi");
            assert!(started.elapsed().as_secs() < 2, "{end:?}");
        }
    }
}
