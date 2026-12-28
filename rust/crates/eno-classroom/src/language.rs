//! `src/lib/classroom/language.ts`; unit `shared:lib/classroom#2`, note `shared-lib_classroom-2.md`.
//!
//! Is a sentence Vietnamese? The tutor writes its Vietnamese help in a field of its own; this is only the defence for a Vietnamese sentence
//! inside its English reply.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text;
use regress::Regex;
use std::sync::LazyLock;

/// Common English words that are never Vietnamese syllables, "my" left out: it is a name too.
const ENGLISH_WORDS: [&str; 47] = [
    "the", "and", "or", "but", "is", "are", "was", "were", "you", "he", "she", "it", "we", "they",
    "your", "does", "did", "have", "has", "will", "what", "how", "where", "when", "who", "why",
    "of", "for", "with", "like", "this", "that", "yes", "not", "please", "i", "i'm", "it's",
    "let's", "would", "could", "should", "some", "any", "very", "good", "great",
];

struct Patterns {
    quoted: Regex,
    letter: Regex,
    /// What stands around a word: neither a letter nor an apostrophe.
    around: Regex,
    capital: Regex,
    /// A letter only Vietnamese writes among the two languages.
    vietnamese: Regex,
}

fn compile() -> Result<Patterns, regress::Error> {
    Ok(Patterns {
        quoted: Regex::new(r#""[^"]*"|“[^”]*”|‘[^’]*’|'[^']*'"#)?,
        letter: Regex::with_flags(r"\p{L}", "u")?,
        around: Regex::with_flags(r"^[^\p{L}']+|[^\p{L}']+$", "u")?,
        capital: Regex::with_flags(r"^\p{Lu}", "u")?,
        vietnamese: Regex::with_flags(
            "[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]",
            "iu",
        )?,
    })
}

/// The patterns are fixed and a test compiles them.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    compile()
        .inspect_err(|error| tracing::error!(%error, "language.rs"))
        .ok()
});

/// At least 60 % of its words carry a Vietnamese letter and none is a common English word. Quoted words are what is being explained and do
/// not count, nor does a capitalised English word inside the sentence: a name.
#[must_use]
pub fn vietnamese_sentence(text: &str) -> bool {
    let Some(p) = PATTERNS.as_ref() else {
        return false;
    };
    let unquoted = p.quoted.replace_all(&text::nfc(text), " ");
    let words: Vec<&str> = unquoted
        .split(text::is_space)
        .filter(|word| p.letter.find(word).is_some())
        .collect();
    if words.is_empty() {
        return false;
    }
    let english = words.iter().enumerate().any(|(i, word)| {
        let bare = p.around.replace_all(word, "");
        let common = |known: &&str| bare.eq_ignore_ascii_case(known);
        ENGLISH_WORDS.iter().any(common) && (i == 0 || p.capital.find(&bare).is_none())
    });
    if english {
        return false;
    }
    let marked = words
        .iter()
        .filter(|word| p.vietnamese.find(word).is_some())
        .count();
    marked as f64 / words.len() as f64 >= 0.6
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_the_typescript_answers() {
        assert!(compile().is_ok());
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-2-words.jsonl").lines() {
            let case = js_compat::json::parse(line).unwrap();
            if case[0] == "vi" {
                let got = vietnamese_sentence(case[1].as_str().unwrap());
                assert_eq!(got, case[2], "{line}");
                seen += 1;
            }
        }
        assert!(seen > 100, "{seen}");
    }
}
