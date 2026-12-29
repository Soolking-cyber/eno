//! `src/lib/chat-lang.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! What language a chat line is in. Every word counts for Vietnamese or for English, by its letters, its shape and how often it is which
//! in eno's own texts; Vietnamese is often typed without its marks. The browser asks the TypeScript copy of this, so both must agree:
//! a change is made there, and the recorded lines of the tests with it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, nfd, to_lower_case};
use regress::Regex;

use crate::chat_lang_data::TABLES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatLang {
    Vi,
    En,
    Fr,
    Ms,
    /// In Latin letters, neither Vietnamese nor clearly English.
    Latin,
    Ko,
    Ja,
    Zh,
    Ru,
    Th,
    Km,
    Hi,
    Ar,
    /// Nothing to translate: no words, or greetings everybody knows.
    Und,
}

impl ChatLang {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
            Self::Fr => "fr",
            Self::Ms => "ms",
            Self::Latin => "latin",
            Self::Ko => "ko",
            Self::Ja => "ja",
            Self::Zh => "zh",
            Self::Ru => "ru",
            Self::Th => "th",
            Self::Km => "km",
            Self::Hi => "hi",
            Self::Ar => "ar",
            Self::Und => "und",
        }
    }
}

/// How many of the Vietnamese words carry their marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marks {
    None,
    Partial,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detected {
    /// `None`: too close to call.
    pub lang: Option<ChatLang>,
    pub marks: Marks,
}

struct Patterns {
    mark: Regex,
    /// A word, or a sign that ends a sentence.
    word_or_end: Regex,
    letters: Regex,
    lower: Regex,
    capitalised: Regex,
    french: Regex,
    malay: Regex,
}

/// `None` only if a pattern does not compile (a test says they do).
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    let iu = |source| Regex::with_flags(source, "iu").ok();
    Some(Patterns {
        mark: u(r"\p{M}+")?,
        word_or_end: u(r"\p{L}+(?:['’]\p{L}+)*|[.!?]")?,
        letters: u(r"\p{L}+")?,
        lower: u(r"^\p{Ll}")?,
        capitalised: u(r"^\p{Lu}\p{Ll}")?,
        french: iu(
            r"[éèêëàâçùûôîïœ]|\b(je|vous|nous|est|les|des|une|pour|avec|pas|merci|bonjour|bonsoir|salut|oui|très|appartement)\b",
        )?,
        malay: iu(
            r"\b(saya|anda|awak|tidak|boleh|dengan|untuk|yang|terima|kasih|ini|itu|sudah|belum|bilik|rumah)\b",
        )?,
    })
});

/// Without any mark, and đ as d. The result stays decomposed, as in TypeScript.
#[must_use]
pub fn deaccent(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let s = nfd(s);
    let bare = match PATTERNS.as_ref() {
        Some(patterns) => patterns.mark.replace_all(&s, ""),
        None => s,
    };
    bare.replace('đ', "d").replace('Đ', "D")
}

/// Longest first, so that `ngh` wins over `ng` over `n`.
const ONSETS: [&str; 27] = [
    "ngh", "ng", "gh", "gi", "kh", "nh", "ph", "qu", "th", "tr", "ch", "b", "c", "d", "g", "h",
    "k", "l", "m", "n", "p", "r", "s", "t", "v", "x", "",
];
/// `gi` swallows an i that follows it: gì, gìn, giữ.
const GI_EXTRA: [&str; 8] = ["", "n", "m", "t", "p", "ch", "nh", "ng"];

fn onset_fits(onset: &str, rhyme: &str) -> bool {
    match onset {
        "k" => rhyme.starts_with(['e', 'i', 'y']),
        "c" => !rhyme.starts_with(['e', 'i', 'y']),
        "gh" | "ngh" => rhyme.starts_with(['e', 'i']),
        "g" | "ng" => !rhyme.starts_with(['e', 'i']),
        "qu" => !["u", "oa", "oe"].iter().any(|no| rhyme.starts_with(no)),
        "gi" => !rhyme.starts_with('i'),
        _ => true,
    }
}

/// Whether this word could be one Vietnamese syllable if it had its marks.
#[must_use]
pub fn is_vi_syllable(token: &str) -> bool {
    is_bare_syllable(&to_lower_case(&deaccent(token)))
}

fn is_bare_syllable(word: &str) -> bool {
    if !(1..=7).contains(&word.len()) || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    ONSETS.iter().any(|&onset| {
        let Some(rhyme) = word.strip_prefix(onset) else {
            return false;
        };
        // y and more stands alone (yên) or after qu (quyết), never as in `dyen`.
        let y_glides = rhyme.len() > 1 && rhyme.starts_with('y');
        onset == "gi" && GI_EXTRA.contains(&rhyme)
            || TABLES.rhymes.contains(rhyme)
                && onset_fits(onset, rhyme)
                && (!y_glides || onset.is_empty() || onset == "qu")
    })
}

/// Letters only Vietnamese writes.
fn vi_only(c: char) -> bool {
    "ĂăĐđĨĩŨũƠơƯư".contains(c) || ('\u{1ea0}'..='\u{1ef9}').contains(&c)
}

/// Marks that French and others have too.
fn shared_mark(c: char) -> bool {
    "àáâãèéêìíòóôõùúýÀÁÂÃÈÉÊÌÍÒÓÔÕÙÚÝ".contains(c)
}

type Script = (ChatLang, fn(char) -> bool);
/// Kana before Han: Japanese writes both.
const SCRIPTS: [Script; 8] = [
    (
        ChatLang::Ko,
        |c| matches!(c, '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}'),
    ),
    (ChatLang::Ja, |c| matches!(c, '\u{3040}'..='\u{30ff}')),
    (ChatLang::Zh, |c| matches!(c, '\u{4e00}'..='\u{9fff}')),
    (ChatLang::Ru, |c| matches!(c, '\u{0400}'..='\u{04ff}')),
    (ChatLang::Th, |c| matches!(c, '\u{0e00}'..='\u{0e7f}')),
    (ChatLang::Km, |c| matches!(c, '\u{1780}'..='\u{17ff}')),
    (ChatLang::Hi, |c| matches!(c, '\u{0900}'..='\u{097f}')),
    (ChatLang::Ar, |c| matches!(c, '\u{0600}'..='\u{06ff}')),
];

/// In every run without white space, a space for all from the place that `cut` names.
fn cut_runs(text: &str, cut: impl Fn(&str) -> Option<usize>) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(is_space) {
        let run = piece.trim_end_matches(is_space);
        match cut(run) {
            Some(at) => {
                out.push_str(&run[..at]);
                out.push(' ');
            }
            None => out.push_str(run),
        }
        out.push_str(&piece[run.len()..]);
    }
    out
}

/// Where `/https?:\/\/\S+|www\.\S+|\S+@\S+\.\S+/i` begins in a run without white space; it always goes on to the end of the run.
/// Written out, because the expression takes minutes on a long line of `@`.
fn link_start(run: &str) -> Option<usize> {
    let mut signs = run.char_indices();
    signs.next()?;
    if let Some((at, _)) = signs.find(|&(_, c)| c == '@') {
        let host = &run[at + 1..];
        let dot = |(i, c): (usize, char)| c == '.' && i + 1 < host.len();
        if host.char_indices().skip(1).any(dot) {
            return Some(0);
        }
    }
    let bytes = run.as_bytes();
    (0..bytes.len()).find(|&at| {
        ["http://", "https://", "www."].iter().any(|start| {
            let end = at + start.len();
            end < bytes.len() && bytes[at..end].eq_ignore_ascii_case(start.as_bytes())
        })
    })
}

/// Where `/[@#]\S+/` begins.
fn tag_start(run: &str) -> Option<usize> {
    run.find(['@', '#']).filter(|at| at + 1 < run.len())
}

/// The points of a line.
#[derive(Default)]
struct Score {
    vi: f64,
    en: f64,
    vi_words: u32,
    marked: u32,
    /// Words that scored as English, of those that are no names, greetings or loanwords.
    english: u32,
    counted: u32,
}

impl Score {
    fn vietnamese(&mut self, points: f64, marked: bool) {
        self.vi += points;
        self.vi_words += 1;
        self.marked += u32::from(marked);
    }

    /// `word` in lower case, `bare` the same without marks. `share`: a quarter for a name, else 1.
    fn add(&mut self, word: &str, bare: &str, share: f64) {
        let t = &*TABLES;
        let known = t.neutral.contains(bare) || t.loan.contains(bare);
        let counted = u32::from(share == 1.0 && !known);
        self.counted += counted;
        // Vietnamese never writes one: don't, I'm.
        if word.contains(['\'', '’']) {
            self.en += 2.0 * share;
            self.english += counted;
        } else if word.contains(vi_only) {
            let points = if is_bare_syllable(bare) { 3.0 } else { 1.0 };
            self.vietnamese(points * share, true);
        } else if word.contains(shared_mark) {
            if is_bare_syllable(bare) {
                self.vietnamese(2.5 * share, true);
            } else {
                self.en += 2.0 * share;
            }
        } else if known {
        } else if let Some(points) = t
            .vi_teen
            .get(bare)
            .filter(|_| !t.vi_weight.contains_key(bare))
        {
            self.vietnamese(points * share, false);
        } else if !is_bare_syllable(bare) {
            let usual = t.en_words.contains(bare);
            self.en += if usual { 2.0 } else { 1.0 } * share;
            self.english += if usual { counted } else { 0 };
        } else {
            let points = t.vi_weight.get(bare).copied().unwrap_or(0.5);
            if points > 0.0 {
                self.vietnamese(points * share, false);
            } else if points < 0.0 {
                self.en -= points * share;
                self.english += counted;
            }
        }
    }
}

#[must_use]
pub fn detect_chat_lang(raw: &str) -> Detected {
    let unmarked = |lang| Detected {
        lang: Some(lang),
        marks: Marks::None,
    };
    let Some(patterns) = PATTERNS.as_ref() else {
        return unmarked(ChatLang::Und);
    };
    // Links, addresses, names and tags have no language.
    let text = cut_runs(&cut_runs(&nfc(raw), link_start), tag_start);

    let mut letters = 0;
    let mut scripts = [0; SCRIPTS.len()];
    for run in patterns.letters.find_iter(&text) {
        for c in text[run.range()].chars() {
            letters += 1;
            for (count, (_, holds)) in scripts.iter_mut().zip(SCRIPTS) {
                *count += u32::from(holds(c));
            }
        }
    }
    if letters == 0 {
        return unmarked(ChatLang::Und);
    }
    if let Some(at) = scripts.iter().position(|count| count * 2 >= letters) {
        return unmarked(SCRIPTS[at].0);
    }

    let mut words: Vec<&str> = Vec::new();
    // By the number of the word: whether it opens a sentence.
    let mut opens = vec![true];
    for found in patterns.word_or_end.find_iter(&text) {
        let found = &text[found.range()];
        if matches!(found, "." | "!" | "?") {
            opens[words.len()] = true;
        } else {
            words.push(found);
            opens.push(false);
        }
    }
    let lower: Vec<String> = words.iter().map(|word| to_lower_case(word)).collect();
    if lower.iter().all(|word| TABLES.neutral.contains(&**word)) {
        return unmarked(ChatLang::Und);
    }
    let bare: Vec<String> = lower.iter().map(|word| deaccent(word)).collect();

    let has_lower = words.iter().any(|w| patterns.lower.find(w).is_some());
    let mut score = Score::default();
    for (i, word) in words.iter().enumerate() {
        // A capital inside a sentence is most likely a name.
        let name = has_lower && !opens[i] && patterns.capitalised.find(word).is_some();
        score.add(&lower[i], &bare[i], if name { 0.25 } else { 1.0 });
    }
    for pair in bare.windows(2) {
        let pair = pair.join(" ");
        if TABLES.vi_bigrams.contains(&*pair) {
            score.vi += 2.5;
        }
        if TABLES.en_bigrams.contains(&*pair) {
            score.en += 2.5;
            score.english += 2;
        }
    }

    let marks = match score.marked {
        0 => Marks::None,
        marked if marked * 2 < score.vi_words => Marks::Partial,
        _ => Marks::Full,
    };
    let named = || {
        let french = patterns.french.find(&text).is_some();
        let malay = || patterns.malay.find(&text).is_some();
        let malay = || malay().then_some(ChatLang::Ms);
        french.then_some(ChatLang::Fr).or_else(malay)
    };
    let Score { vi, en, .. } = score;
    if vi >= 2.0 && vi >= 1.5 * en {
        return Detected {
            lang: Some(ChatLang::Vi),
            marks,
        };
    }
    if en >= 2.0 && en >= 1.5 * vi {
        // English only where English words carry it.
        return unmarked(if score.english * 2 >= score.counted {
            ChatLang::En
        } else {
            named().unwrap_or(ChatLang::Latin)
        });
    }
    // One word can still name French or Malay: `Merci`.
    if vi < 2.0
        && score.english == 0
        && let Some(lang) = named()
    {
        return unmarked(lang);
    }
    Detected { lang: None, marks }
}

/// Whether a line in `lang` has to be translated for somebody who reads `reader`. Only a language that is certain counts.
#[must_use]
pub fn foreign_to(lang: Option<ChatLang>, reader: &str) -> bool {
    let reader = reader.split('-').next().unwrap_or_default();
    match lang {
        None | Some(ChatLang::Und) => false,
        // Somebody who reads Latin letters may read this too.
        Some(ChatLang::Latin) => !["en", "fr", "ms"].contains(&reader),
        Some(lang) => lang.as_str() != reader,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// A line, its language, its marks, and for which of `READERS` it is foreign.
    type Line = (String, Option<String>, String, String);
    const LINES: &str = include_str!("../tests/fixtures/area-messages-1-lang.jsonl");
    const READERS: [&str; 7] = ["en", "vi", "zh-Hans", "fr", "ms", "ko", "de"];

    #[test]
    fn every_recorded_line() {
        assert!(PATTERNS.is_some());
        let mut seen = 0;
        for line in LINES.lines() {
            let (text, lang, marks, foreign): Line = serde_json::from_str(line).unwrap();
            let got = detect_chat_lang(&text);
            assert_eq!(got.lang.map(ChatLang::as_str), lang.as_deref(), "{text:?}");
            let got_marks = format!("{:?}", got.marks).to_lowercase();
            assert_eq!(got_marks, marks, "{text:?}");
            let sign = |reader| {
                if foreign_to(got.lang, reader) {
                    '1'
                } else {
                    '0'
                }
            };
            assert_eq!(READERS.map(sign).iter().collect::<String>(), foreign);
            seen += 1;
        }
        assert!(seen > 900);
    }

    #[test]
    fn every_syllable_and_every_bare_form() {
        #[derive(serde::Deserialize)]
        struct Recorded {
            /// Every onset with every rhyme and some more, those that are syllables.
            tails: Vec<String>,
            yes: Vec<String>,
            deaccent: Vec<(String, String)>,
            syllable: Vec<(String, bool)>,
        }
        let recorded = include_str!("../tests/fixtures/area-messages-1-syllables.json");
        let recorded: Recorded = serde_json::from_str(recorded).unwrap();
        let mut yes: Vec<String> = ONSETS
            .iter()
            .flat_map(|onset| recorded.tails.iter().map(move |t| format!("{onset}{t}")))
            .filter(|word| is_vi_syllable(word))
            .collect();
        yes.sort();
        yes.dedup();
        assert_eq!(yes, recorded.yes);
        for (text, bare) in recorded.deaccent {
            assert_eq!(deaccent(&text), bare, "{text:?}");
        }
        for (word, is) in recorded.syllable {
            assert_eq!(is_vi_syllable(&word), is, "{word:?}");
        }
    }

    /// The longest text the translate route takes.
    #[test]
    fn a_hostile_line_is_quick() {
        for piece in [
            "@", "@.", "a@", ".", "www", "http://", "a'", "Àa", "\u{301}", "#",
        ] {
            let text = piece.repeat(5000 / piece.chars().count());
            let started = Instant::now();
            let _ = detect_chat_lang(&text);
            assert!(started.elapsed().as_secs() < 2, "{piece:?}");
        }
    }
}
