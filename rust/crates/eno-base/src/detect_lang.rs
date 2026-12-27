//! `src/lib/detect-lang.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! Which language a text is in, judged by its letters alone, and how long it runs without a Vietnamese mark. The other tests of
//! the TypeScript file have no caller here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::is_space;
use regress::Regex;

/// Letters that only Vietnamese has: horn, breve, đ and the vowels with a dot below. â, ê, ô, à, é and the like are French, Spanish and
/// Portuguese too.
const VI_EXCLUSIVE: &str = "ăĂđĐơƠưƯạẠặẶậẬẹẸệỆịỊọỌộỘợỢụỤựỰ";

/// Any Vietnamese letter with a mark: the `.source` of the TypeScript's `VI_DIACRITIC`.
pub const VI_DIACRITIC: &str = "[àáảãạâầấẩẫậăằắẳẵặèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđÀÁẢÃẠÂẦẤẨẪẬĂẰẮẲẴẶÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴĐ]";

/// `None` only if it does not compile, and a test says it does.
static LETTER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags(r"\p{L}", "u").ok());

/// `detectContentLang`: the first script of this list that occurs anywhere. `None` for plain Latin text, and for Vietnamese whose marks
/// are stored apart from their letters.
#[must_use]
pub fn detect_content_lang(s: &str) -> Option<&'static str> {
    const SCRIPTS: [(&str, char, char); 6] = [
        ("ko", '\u{ac00}', '\u{d7a3}'),
        ("ja", '\u{3040}', '\u{30ff}'),
        ("zh", '\u{4e00}', '\u{9fff}'),
        ("ru", '\u{0400}', '\u{04ff}'),
        ("th", '\u{0e00}', '\u{0e7f}'),
        ("ar", '\u{0600}', '\u{06ff}'),
    ];
    SCRIPTS
        .iter()
        .find(|(_, first, last)| s.chars().any(|c| (*first..=*last).contains(&c)))
        .map(|(lang, ..)| *lang)
        .or_else(|| s.contains(|c| VI_EXCLUSIVE.contains(c)).then_some("vi"))
}

fn has_vi_diacritic(s: &str) -> bool {
    // The constant's brackets are ASCII.
    s.contains(|c: char| !c.is_ascii() && VI_DIACRITIC.contains(c))
}

fn has_letter(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_alphabetic())
        || (!word.is_ascii()
            && LETTER
                .as_ref()
                .is_some_and(|letter| letter.find(word).is_some()))
}

/// For each word with a letter in it, whether it bears a Vietnamese mark.
fn marked_words(s: &str) -> impl Iterator<Item = bool> {
    s.split(is_space)
        .filter(|word| has_letter(word))
        .map(has_vi_diacritic)
}

/// `longestUndiacritickedRun`: the most words in a row without a Vietnamese mark. Numbers and signs do not end a run.
#[must_use]
pub fn longest_undiacriticked_run(s: &str) -> usize {
    let (mut run, mut longest) = (0, 0);
    for marked in marked_words(s) {
        run = if marked { 0 } else { run + 1 };
        longest = longest.max(run);
    }
    longest
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// A line: the text, `detectContentLang` of it, `longestUndiacritickedRun` of it.
    #[test]
    fn answers_as_the_typescript_does() {
        assert!(LETTER.is_some());
        let mut count = 0;
        for line in include_str!("../tests/fixtures/shared-lib-9-detect-lang.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = case[0].as_str().unwrap();
            assert_eq!(detect_content_lang(text), case[1].as_str(), "{line}");
            let run = u64::try_from(longest_undiacriticked_run(text)).unwrap();
            assert_eq!(Some(run), case[2].as_u64(), "{line}");
            count += 1;
        }
        assert!(count > 400, "{count}");
    }
}
