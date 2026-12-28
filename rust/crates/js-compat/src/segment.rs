//! `Intl.Segmenter`: text in words and in what a reader takes for one character. Joined, the pieces are the text again.

use std::sync::LazyLock;

use icu_segmenter::{
    GraphemeClusterSegmenter, WordSegmenter, WordSegmenterBorrowed,
    options::WordBreakInvariantOptions,
};

/// `granularity: 'word'`. Spaces and punctuation are pieces too; the second value is `isWordLike`. Chinese, Japanese, Thai, Lao, Khmer and
/// Burmese are cut with word lists, as Bun does it; the endings of Japanese verbs can still fall apart differently (`いま|す` for `い|ます`).
pub fn words(text: &str) -> impl Iterator<Item = (&str, bool)> {
    static SEGMENTER: LazyLock<WordSegmenterBorrowed<'static>> =
        LazyLock::new(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()));
    let mut cuts = SEGMENTER.segment_str(text);
    let mut start = cuts.next().unwrap_or(0);
    std::iter::from_fn(move || {
        let end = cuts.next()?;
        let piece = text.get(start..end)?;
        start = end;
        Some((piece, cuts.is_word_like()))
    })
}

/// `granularity: 'grapheme'`: an emoji with its skin colour, a letter with all of its marks.
pub fn characters(text: &str) -> impl Iterator<Item = &str> {
    let mut cuts = GraphemeClusterSegmenter::new().segment_str(text);
    let mut start = cuts.next().unwrap_or(0);
    std::iter::from_fn(move || {
        let end = cuts.next()?;
        let piece = text.get(start..end)?;
        start = end;
        Some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expected pieces are Bun's.
    #[test]
    fn text_is_cut_where_bun_cuts_it() {
        for (text, words) in [
            (
                "Căn hộ 2,5 tỷ ở Quận 7.",
                vec![
                    ("Căn", true),
                    (" ", false),
                    ("hộ", true),
                    (" ", false),
                    ("2,5", true),
                    (" ", false),
                    ("tỷ", true),
                    (" ", false),
                    ("ở", true),
                    (" ", false),
                    ("Quận", true),
                    (" ", false),
                    ("7", true),
                    (".", false),
                ],
            ),
            ("", vec![]),
            (
                "don't stop, it's 3.14 e-mail",
                vec![
                    ("don't", true),
                    (" ", false),
                    ("stop", true),
                    (",", false),
                    (" ", false),
                    ("it's", true),
                    (" ", false),
                    ("3.14", true),
                    (" ", false),
                    ("e", true),
                    ("-", false),
                    ("mail", true),
                ],
            ),
            (
                "我想在胡志明市租房子",
                vec![
                    ("我想", true),
                    ("在", true),
                    ("胡志明市", true),
                    ("租", true),
                    ("房子", true),
                ],
            ),
            (
                "ฉันรักประเทศไทย",
                vec![("ฉัน", true), ("รัก", true), ("ประเทศไทย", true)],
            ),
            (
                "東京の大学",
                vec![("東京", true), ("の", true), ("大学", true)],
            ),
            (
                "👍🏽 ok 👨\u{200d}👩\u{200d}👧x",
                vec![
                    ("👍🏽", false),
                    (" ", false),
                    ("ok", true),
                    (" ", false),
                    ("👨\u{200d}👩\u{200d}👧", false),
                    ("x", true),
                ],
            ),
            ("a\r\nb", vec![("a", true), ("\r\n", false), ("b", true)]),
        ] {
            assert_eq!(super::words(text).collect::<Vec<_>>(), words);
        }
        let text = "e\u{301}👍🏽👨\u{200d}👩\u{200d}👧\r\ncà";
        let expected = ["e\u{301}", "👍🏽", "👨\u{200d}👩\u{200d}👧", "\r\n", "c", "à"];
        assert_eq!(characters(text).collect::<Vec<_>>(), expected);
    }
}
