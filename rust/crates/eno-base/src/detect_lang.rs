//! `src/lib/detect-lang.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! Which language a text is in, judged by its letters alone, and whether a text counts as Vietnamese. Four tests of different width:
//! the TypeScript says why each caller has its own.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, trim};
use regress::Regex;

/// Letters that only Vietnamese has: horn, breve, đ and the vowels with a dot below. â, ê, ô, à, é and the like are French, Spanish and
/// Portuguese too.
const VI_EXCLUSIVE: &str = "ăĂđĐơƠưƯạẠặẶậẬẹẸệỆịỊọỌộỘợỢụỤựỰ";

/// Any Vietnamese letter with a mark: the `.source` of the TypeScript's `VI_DIACRITIC`.
pub const VI_DIACRITIC: &str = "[àáảãạâầấẩẫậăằắẳẵặèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđÀÁẢÃẠÂẦẤẨẪẬĂẰẮẲẴẶÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴĐ]";

/// The share of marked words from which a text with Vietnamese letters counts as Vietnamese.
const VI_WORD_SHARE: f64 = 0.2;

/// What an importer writes before a Vietnamese passage inside an English description.
pub const VI_PASSAGE_LABEL: &str = "(Vietnamese):";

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

/// `VI_SPECIFIC`: the marked letters that are not in Latin-1.
fn has_vi_specific(s: &str) -> bool {
    s.contains(|c| "ĂăĐđĨĩŨũƠơƯư".contains(c) || ('\u{1ea0}'..='\u{1ef9}').contains(&c))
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

/// `looksVietnamese`: a letter no Latin-1 language has, and never more than three unmarked words in a row.
#[must_use]
pub fn looks_vietnamese(s: &str) -> bool {
    let s = nfc(s);
    has_vi_specific(&s) && longest_undiacriticked_run(&s) <= 3
}

/// `vietnameseWordShare`: the marked words among the words with letters, 0 without any.
#[must_use]
pub fn vietnamese_word_share(s: &str) -> f64 {
    let (mut words, mut marked) = (0_u32, 0_u32);
    for is_marked in marked_words(s) {
        words += 1;
        marked += u32::from(is_marked);
    }
    if words == 0 {
        0.0
    } else {
        f64::from(marked) / f64::from(words)
    }
}

/// `readsAsVietnamese`: a Vietnamese reader is shown the text as it is.
#[must_use]
pub fn reads_as_vietnamese(s: &str) -> bool {
    let s = nfc(s);
    looks_vietnamese(&s) || (has_vi_specific(&s) && vietnamese_word_share(&s) >= VI_WORD_SHARE)
}

/// `mayBeVietnamese`: an English reader gets the text in translation. A wrong yes costs one request.
#[must_use]
pub fn may_be_vietnamese(s: &str) -> bool {
    let s = nfc(s);
    // Without a marked letter the share is 0.
    has_vi_specific(&s) || vietnamese_word_share(&s) >= VI_WORD_SHARE
}

/// `titleShownTranslatedInEnglish`: the title is in another script, and is not the English half of a row whose Vietnamese title differs.
#[must_use]
pub fn title_shown_translated_in_english(title: &str, title_vi: Option<&str>) -> bool {
    let same = |s: &str| trim(&nfc(s).replace("\r\n", "\n").replace('\r', "\n")).to_owned();
    match detect_content_lang(title) {
        None => false,
        Some("vi") => title_vi
            .filter(|vi| !vi.is_empty())
            .is_none_or(|vi| same(vi) == same(title)),
        Some(_) => true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A text and what the seven functions say of it; the last two with `titleVi` as given and with none.
    type Case = (
        String,
        Option<String>,
        usize,
        bool,
        f64,
        bool,
        bool,
        Option<String>,
        bool,
        bool,
    );

    #[test]
    fn answers_as_the_typescript_does() {
        let full = std::env::var("ENO_LIB9_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/detect-lang.jsonl")).unwrap());
        let lines = full.as_deref().unwrap_or(include_str!(
            "../tests/fixtures/shared-lib-9-detect-lang.jsonl"
        ));
        let mut count = 0;
        for line in lines.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            let (text, vi) = (case.0.as_str(), case.7.as_deref());
            let got: Case = (
                text.to_owned(),
                detect_content_lang(text).map(str::to_owned),
                longest_undiacriticked_run(text),
                looks_vietnamese(text),
                vietnamese_word_share(text),
                reads_as_vietnamese(text),
                may_be_vietnamese(text),
                case.7.clone(),
                title_shown_translated_in_english(text, vi),
                title_shown_translated_in_english(text, None),
            );
            assert_eq!(got, case);
            count += 1;
        }
        assert!(count > 400, "{count}");
    }

    /// Every character alone, as ranges of: its language, whether it is a letter, a Vietnamese mark, a letter of Vietnamese alone.
    #[test]
    fn every_character_is_judged_as_in_typescript() {
        assert!(LETTER.is_some());
        let mut ranges: Vec<(u32, String)> = Vec::new();
        for c in (0..=0x0010_ffff_u32).filter_map(char::from_u32) {
            let s = c.to_string();
            let kind = format!(
                "{}{}{}{}",
                detect_content_lang(&s).unwrap_or("-"),
                u8::from(has_letter(&s)),
                u8::from(has_vi_diacritic(&s)),
                u8::from(has_vi_specific(&s)),
            );
            if ranges.last().is_none_or(|last| last.1 != kind) {
                ranges.push((u32::from(c), kind));
            }
        }
        let recorded: Vec<(u32, String)> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-9-characters.json"
        ))
        .unwrap();
        assert!(ranges == recorded, "{} {}", ranges.len(), recorded.len());
    }
}
