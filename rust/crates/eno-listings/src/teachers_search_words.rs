//! The word lists behind `Intl.Segmenter` as Bun (ICU 78) uses them, for `teachers_search_floor.rs`; unit `shared:lib/teachers#10`.
//!
//! `js_compat::segment` has the same lists, but takes the longest word each time. ICU looks three words ahead in Thai, Lao, Khmer and Burmese,
//! and weighs whole sentences in Chinese and Japanese (`dictbe.cpp`). On ordinary bios that is a word or two of difference.

use std::sync::LazyLock;

use icu_provider::{
    DataMarkerAttributes, DataProvider, DataRequest, prelude::DataIdentifierBorrowed,
};
use icu_segmenter::provider::{
    Baked, DictionaryBreakData, SegmenterDictionaryAutoV2, SegmenterDictionaryExtendedV2,
};
use js_compat::text::nfkc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    Thai,
    Lao,
    Khmer,
    Myanmar,
}

type List = Option<&'static DictionaryBreakData<'static>>;

macro_rules! list {
    ($marker:ty, $name:literal) => {{
        let request = DataRequest {
            id: DataIdentifierBorrowed::for_marker_attributes(
                const { DataMarkerAttributes::from_str_or_panic($name) },
            ),
            ..DataRequest::default()
        };
        let found = DataProvider::<$marker>::load(&Baked, request).ok();
        found.and_then(|found| found.payload.get_static())
    }};
}

static THAI: LazyLock<List> = LazyLock::new(|| list!(SegmenterDictionaryExtendedV2, "thaidict"));
static LAO: LazyLock<List> = LazyLock::new(|| list!(SegmenterDictionaryExtendedV2, "laodict"));
static KHMER: LazyLock<List> = LazyLock::new(|| list!(SegmenterDictionaryExtendedV2, "khmerdict"));
static MYANMAR: LazyLock<List> =
    LazyLock::new(|| list!(SegmenterDictionaryExtendedV2, "burmesedict"));
static CHINESE_JAPANESE: LazyLock<List> =
    LazyLock::new(|| list!(SegmenterDictionaryAutoV2, "cjdict"));

/// The words of a list at the start of a text.
#[derive(Default)]
struct Found {
    /// How long each is, in characters, and its cost; the shortest first.
    words: Vec<(usize, u32)>,
    /// How many characters were looked at, the one that did not fit included.
    looked_at: usize,
}

impl Found {
    fn none(&self) -> bool {
        self.words.is_empty()
    }

    fn longest(&self) -> usize {
        self.words.last().map_or(0, |(length, _)| *length)
    }
}

/// `matches`; `most` is in UTF-16 units.
fn matches(list: List, text: &[char], most: usize) -> Found {
    let mut found = Found::default();
    let Some(list) = list else { return found };
    let mut units = 0;
    // `at` gives the value after a character, and whether nothing can follow it.
    let mut walk = |step: &mut dyn FnMut(char) -> (Option<u32>, bool)| {
        for c in text {
            let (value, last) = step(*c);
            found.looked_at += 1;
            units += c.len_utf16();
            if let Some(value) = value {
                found.words.push((found.looked_at, value));
            }
            if last || units >= most {
                break;
            }
        }
    };
    match list {
        DictionaryBreakData::Char16Trie(trie) => {
            let mut cursor = trie.cursor();
            walk(&mut |c| {
                cursor.step(c);
                let value = cursor.value().and_then(|value| u32::try_from(value).ok());
                (value, cursor.is_empty())
            });
        }
        DictionaryBreakData::ZeroTrie { alphabet, trie } => {
            let mut cursor = trie.cursor();
            walk(&mut |c| {
                let letter = alphabet.position32(c.into());
                cursor.step(letter.and_then(|at| u8::try_from(at).ok()).unwrap_or(0xff));
                let value = cursor
                    .take_value()
                    .and_then(|value| u32::try_from(value).ok());
                (value, cursor.is_empty())
            });
        }
    }
    found
}

const PAIYANNOI: char = '\u{e2f}';
const MAIYAMOK: char = '\u{e46}';

impl Script {
    fn list(self) -> List {
        match self {
            Self::Thai => *THAI,
            Self::Lao => *LAO,
            Self::Khmer => *KHMER,
            Self::Myanmar => *MYANMAR,
        }
    }

    const fn begins_word(self, c: char) -> bool {
        match self {
            Self::Thai => matches!(c, '\u{e01}'..='\u{e2e}' | '\u{e40}'..='\u{e44}'),
            Self::Lao => {
                matches!(c, '\u{e81}'..='\u{eae}' | '\u{edc}'..='\u{edd}' | '\u{ec0}'..='\u{ec4}')
            }
            Self::Khmer => matches!(c, '\u{1780}'..='\u{17b3}'),
            Self::Myanmar => matches!(c, '\u{1000}'..='\u{102a}'),
        }
    }

    const fn ends_word(self, c: char) -> bool {
        match self {
            Self::Thai => !matches!(c, '\u{e31}' | '\u{e40}'..='\u{e44}'),
            Self::Lao => !matches!(c, '\u{ec0}'..='\u{ec4}'),
            Self::Khmer => c != '\u{17d2}',
            Self::Myanmar => true,
        }
    }
}

/// A word shorter than this takes unknown letters after it along,
const COMBINES_BELOW: usize = 3;
/// and a text shorter than this is one word (in Thai, also one just as long).
const TWO_WORDS: usize = 4;

/// How often ICU cuts inside a stretch of one of these scripts (letters and marks only).
pub(crate) fn cuts_by_lookahead(
    script: Script,
    text: &[char],
    mark: impl Fn(char) -> bool,
) -> usize {
    if text.len() < TWO_WORDS + usize::from(script == Script::Thai) {
        return 0;
    }
    let list = script.list();
    let at = |from: usize| matches(list, text.get(from..).unwrap_or_default(), usize::MAX);
    let is = |i: usize, what: &dyn Fn(char) -> bool| text.get(i).is_some_and(|c| what(*c));
    let (mut start, mut cuts) = (0, 0);
    while start < text.len() {
        let mut end = start + best_word(&at, start, text.len());
        if end < text.len() && end - start < COMBINES_BELOW {
            let next = at(end);
            if next.none() && (end == start || next.looked_at < COMBINES_BELOW) {
                // Unknown letters: on to where a known word may begin.
                loop {
                    end += 1;
                    if end >= text.len()
                        || (is(end - 1, &|c| script.ends_word(c))
                            && is(end, &|c| script.begins_word(c))
                            && !at(end).none())
                    {
                        break;
                    }
                }
            }
        }
        while is(end, &mark) {
            end += 1;
        }
        let suffix = |c: char| matches!(c, PAIYANNOI | MAIYAMOK);
        if script == Script::Thai && is(end, &suffix) && at(end).none() {
            if is(end, &|c| c == PAIYANNOI) && !is(end - 1, &suffix) {
                end += 1;
            }
            if is(end, &|c| c == MAIYAMOK) && !is(end - 1, &|c| c == MAIYAMOK) {
                end += 1;
            }
        }
        cuts += usize::from(end < text.len());
        start = end;
    }
    cuts
}

/// The word at `start` that two more words can follow, else one more, else the longest; 0 when none is known.
fn best_word(at: &impl Fn(usize) -> Found, start: usize, len: usize) -> usize {
    let first = at(start);
    let mut best = first.longest();
    if first.words.len() < 2 || start + best >= len {
        return best;
    }
    for (length, _) in first.words.iter().rev() {
        let next = start + length;
        let second = at(next);
        if second.none() {
            continue;
        }
        best = *length;
        let ends = next + second.longest() >= len;
        if ends
            || second
                .words
                .iter()
                .any(|(length, _)| !at(next + length).none())
        {
            break;
        }
    }
    best
}

/// What a character costs that no list knows.
const UNKNOWN: u32 = 255;
const LONGEST: usize = 20;
/// What a run of Katakana costs as one word, by its length.
const KATAKANA: [u32; 9] = [8192, 984, 408, 240, 204, 252, 300, 372, 480];

const fn katakana(c: char) -> bool {
    matches!(c, '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30fe}' | '\u{ff66}'..='\u{ff9f}')
}

/// How often ICU cuts inside a stretch of Chinese and Japanese: the cheapest way through the whole of it.
pub(crate) fn cuts_by_cost(original: &[char]) -> usize {
    // The lists hold composed letters. `from[i]`: where a letter stood before.
    let (mut text, mut from) = (Vec::new(), Vec::new());
    let mut i = 0;
    while let Some(c) = original.get(i) {
        let start = i;
        let mut letters = String::from(*c);
        i += 1;
        while let Some(voiced @ ('\u{ff9e}' | '\u{ff9f}')) = original.get(i) {
            letters.push(*voiced);
            i += 1;
        }
        for c in nfkc(&letters).chars() {
            text.push(c);
            from.push(start);
        }
    }
    // The cheapest way to each place: its cost, and where its last word begins.
    let mut ways: Vec<Option<(u32, usize)>> = vec![None; text.len() + 1];
    if let Some(first) = ways.first_mut() {
        *first = Some((0, 0));
    }
    let mut after_katakana = false;
    for (i, c) in text.iter().enumerate() {
        let Some((cost, _)) = ways.get(i).copied().flatten() else {
            continue;
        };
        let rest = text.get(i..).unwrap_or_default();
        let mut words = matches(*CHINESE_JAPANESE, rest, LONGEST).words;
        if words.first().is_none_or(|(length, _)| *length != 1) {
            words.push((1, UNKNOWN));
        }
        let is_katakana = katakana(*c);
        if is_katakana && !after_katakana {
            let run = rest.iter().take_while(|c| katakana(**c)).count();
            if run < LONGEST {
                words.push((run, KATAKANA.get(run).copied().unwrap_or(KATAKANA[0])));
            }
        }
        after_katakana = is_katakana;
        for (length, more) in words {
            if let Some(way) = ways.get_mut(i + length)
                && way.is_none_or(|(known, _)| cost + more < known)
            {
                *way = Some((cost + more, i));
            }
        }
    }
    let mut cuts: Vec<usize> = Vec::new();
    let mut end = text.len();
    while end > 0 {
        end = ways
            .get(end)
            .copied()
            .flatten()
            .map_or(0, |(_, start)| start);
        cuts.extend(from.get(end).filter(|at| **at > 0));
    }
    cuts.dedup();
    cuts.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_there_and_the_chinese_one_has_costs() {
        for list in [*THAI, *LAO, *KHMER, *MYANMAR, *CHINESE_JAPANESE] {
            assert!(list.is_some());
        }
        let words = matches(*CHINESE_JAPANESE, &['老', '师'], LONGEST).words;
        assert_eq!(
            words.iter().map(|(length, _)| *length).collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(
            words.iter().all(|(_, cost)| (1..=UNKNOWN).contains(cost)),
            "{words:?}"
        );
    }
}
