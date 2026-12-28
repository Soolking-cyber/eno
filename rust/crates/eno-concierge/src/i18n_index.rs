//! `src/lib/concierge/i18n/index.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! The guide in the visitor's language: its fixed lines, what it must not say in any of the nine languages besides English, what a
//! person asks for, and numbers read aloud turned back into digits.
//!
//! Every expression is JavaScript's and runs as V8 reads it (`i18n_index_js.rs`). When a list cannot be read, the answer is
//! the closed one: nothing may be said.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Once},
};

use js_compat::text::{is_space, nfc, to_lower_case, trim};
use serde::{Deserialize, Serialize};

use crate::guide_assets::GuideFaceConfig;
use crate::i18n_claims::trust_claims;
use crate::i18n_lexicon::{Boundary, LexiconEntry, LexiconLanguage, lexicon};

#[path = "i18n_index_js.rs"]
mod js;
#[cfg(test)]
pub(crate) use js::tests::{ASKED, alone};
pub(crate) use js::{Js, List, Source, Text};

/// `rust/contract/concierge-guards.json`, exported from the TypeScript.
#[derive(Deserialize)]
pub(crate) struct Contract {
    pub(crate) face: GuideFaceConfig,
    pub(crate) guards: GuardSources,
    pub(crate) i18n: I18nSources,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GuardSources {
    pub(crate) edition_banned: Source,
    pub(crate) eno_address: Source,
    pub(crate) web_address: Source,
    pub(crate) domain: Source,
    pub(crate) spoken_domain: Source,
    pub(crate) handle: Source,
    pub(crate) chat_id: Source,
    pub(crate) not_a_phone: Vec<Source>,
    pub(crate) digit_run: Source,
    pub(crate) card: Source,
    pub(crate) visa_asks: Vec<Source>,
    pub(crate) trip_asks: Vec<Source>,
    pub(crate) pay_asks: Vec<Source>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct I18nSources {
    en_lines: GuideLines,
    offer_taken: HashMap<String, String>,
    /// Two characters each: Traditional, then its Simplified form.
    t2s: Vec<String>,
    teacher_words: Source,
    kana: Source,
    unspoken_visa: Source,
    pub(crate) trust_claims: Vec<Source>,
    spoken_address: Source,
}

static CONTRACT: LazyLock<Option<Contract>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/concierge-guards.json"))
        .inspect_err(|error| tracing::error!(%error, "concierge-guards.json"))
        .ok()
});

pub(crate) fn contract() -> Option<&'static Contract> {
    CONTRACT.as_ref()
}

/// `GuideLines`, in the order the TypeScript writes its keys.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideLines {
    pub refused: String,
    pub partial: String,
    pub moved: String,
    pub empty: String,
    pub empty_after: String,
    pub empty_chip: String,
    pub rate_empty: String,
    pub rate_fallback: String,
    pub looking: Vec<String>,
    pub opening: String,
    pub not_offered: String,
    pub no_trips: String,
    pub no_payments: String,
    pub offer_yes: String,
    pub offer_no: String,
    pub offer_taken: String,
}

/// `SPOKEN_LANGUAGES`: what the speech service listens to and speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpokenLanguage {
    #[default]
    En,
    Vi,
    Zh,
    Ko,
    Ja,
    Ru,
    Ms,
    Th,
    Fr,
    Hi,
}

impl SpokenLanguage {
    pub const ALL: [Self; 10] = [
        Self::En,
        Self::Vi,
        Self::Zh,
        Self::Ko,
        Self::Ja,
        Self::Ru,
        Self::Ms,
        Self::Th,
        Self::Fr,
        Self::Hi,
    ];

    /// The service's code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
            Self::Zh => "zh",
            Self::Ko => "ko",
            Self::Ja => "ja",
            Self::Ru => "ru",
            Self::Ms => "ms",
            Self::Th => "th",
            Self::Fr => "fr",
            Self::Hi => "hi",
        }
    }

    /// `LANGUAGE_NAMES`, for the brain's instruction.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Vi => "Vietnamese",
            Self::Zh => "Simplified Chinese",
            Self::Ko => "Korean",
            Self::Ja => "Japanese",
            Self::Ru => "Russian",
            Self::Ms => "Malay",
            Self::Th => "Thai",
            Self::Fr => "French",
            Self::Hi => "Hindi",
        }
    }
}

/// `spokenLanguage`: the primary subtag of the app's language, English for one that cannot be spoken.
#[must_use]
pub fn spoken_language(x: Option<&str>) -> SpokenLanguage {
    let lower = to_lower_case(trim(x.unwrap_or_default()));
    let base = lower.split('-').next().unwrap_or_default();
    SpokenLanguage::ALL
        .into_iter()
        .find(|l| l.code() == base)
        .unwrap_or_default()
}

/// In the order of `SpokenLanguage::ALL`.
static LINES: LazyLock<Vec<GuideLines>> = LazyLock::new(|| {
    let Some(contract) = contract() else {
        return Vec::new();
    };
    let mut all = vec![contract.i18n.en_lines.clone()];
    for (code, language) in lexicon().languages.in_order() {
        let mut lines = serde_json::to_value(&language.lines).unwrap_or_default();
        if let (Some(object), Some(taken)) =
            (lines.as_object_mut(), contract.i18n.offer_taken.get(code))
        {
            object.insert("offerTaken".to_owned(), taken.clone().into());
        }
        all.push(serde_json::from_value(lines).unwrap_or_default());
    }
    all
});

static NO_LINES: LazyLock<GuideLines> = LazyLock::new(GuideLines::default);

/// `linesFor`.
#[must_use]
pub fn lines_for(l: SpokenLanguage) -> &'static GuideLines {
    LINES.get(l as usize).unwrap_or(&NO_LINES)
}

/// The languages besides English, in the order of the TypeScript's `OTHER`.
fn others() -> impl Iterator<Item = &'static LexiconLanguage> {
    lexicon().languages.in_order().into_iter().map(|(_, l)| l)
}

fn language(l: SpokenLanguage) -> Option<&'static LexiconLanguage> {
    lexicon()
        .languages
        .in_order()
        .into_iter()
        .find(|(code, _)| *code == l.code())
        .map(|(_, language)| language)
}

/// Kana digit words that are also a particle or an honorific: a run of these alone is no number.
const AMBIGUOUS_KANA: [&str; 10] = [
    "に", "ニ", "ご", "ゴ", "さん", "サン", "く", "ク", "し", "シ",
];

/// Everything `index.ts` builds when it is loaded.
struct Lists {
    t2s: HashMap<char, char>,
    invisible: Js,
    between_words: Js,
    spaces: Js,
    ban: List,
    counsel: List,
    visa: List,
    trip: List,
    pay: List,
    card: List,
    teacher: Js,
    kana: Js,
    unspoken_visa: Js,
    spoken_address: Js,
    /// A script's own numeral, its digit, and whether it is a Han one.
    numeral: HashMap<char, (char, bool)>,
    digit_word: HashMap<String, char>,
    unspaced: HashMap<String, char>,
    /// Longest first.
    unspaced_words: Vec<Vec<char>>,
    run_words: Vec<Vec<char>>,
    korean_syllable: HashMap<char, char>,
}

/// A run of digit words in a text without spaces, from one of its words on.
#[derive(Clone, Copy)]
struct Run {
    digit: Option<char>,
    /// How many words are left, this one included.
    n: usize,
    /// Whether one of them is no word of [`AMBIGUOUS_KANA`].
    unambiguous: bool,
    /// Where the next word begins, if there is one.
    next: usize,
    /// Where the last word ends.
    end: usize,
}

/// `digit` 0 to 9 as its character.
fn digit(d: usize) -> Option<char> {
    char::from_digit(u32::try_from(d).ok()?, 10)
}

fn longest_first<'a>(words: impl Iterator<Item = &'a String>) -> Vec<Vec<char>> {
    let mut words: Vec<Vec<char>> = words.map(|w| w.chars().collect()).collect();
    // Equal lengths cannot both match at one place, so their order does not show.
    words.sort_by_key(|w| std::cmp::Reverse(w.iter().map(|c| c.len_utf16()).sum::<usize>()));
    words
}

/// `p` with its boundary round it: on text that went through `norm`, only a space is not a letter, mark or digit.
fn wrap(boundary: Boundary, p: &str) -> String {
    match boundary {
        Boundary::Word => format!("(?<![^ ])(?:{p})(?![^ ])"),
        Boundary::Start => format!("(?<![^ ])(?:{p})"),
        Boundary::None => format!("(?:{p})"),
    }
}

fn simplify(t2s: &HashMap<char, char>, s: &str) -> String {
    s.chars().map(|c| *t2s.get(&c).unwrap_or(&c)).collect()
}

fn compile_each<'a>(
    t2s: &HashMap<char, char>,
    entries: impl Iterator<Item = &'a LexiconEntry>,
) -> Option<List> {
    let each = entries.map(|e| Js::new(&wrap(e.boundary, &simplify(t2s, &e.pattern)), "u"));
    List::new(each.collect::<Option<_>>()?)
}

impl Lists {
    fn build() -> Option<Self> {
        let sources = &contract()?.i18n;
        let t2s: HashMap<char, char> = sources
            .t2s
            .iter()
            .filter_map(|pair| {
                let mut chars = pair.chars();
                Some((chars.next()?, chars.next()?))
            })
            .collect();
        let han = Js::class(r"^\p{Script=Han}$", "u")?;
        let is_han = |c: char| han.test(&Text::new(c.encode_utf8(&mut [0; 4])));
        let mut numeral: HashMap<char, (char, bool)> = [('零', '0'), ('两', '2'), ('幺', '1')]
            .into_iter()
            .map(|(c, d)| (c, (d, is_han(c))))
            .collect();
        for language in others() {
            for (d, chars) in language.contact.native_digits.iter().enumerate() {
                let Some(d) = digit(d) else { continue };
                for c in chars.chars().filter(|c| !c.is_ascii_digit()) {
                    numeral.insert(c, (d, is_han(c)));
                }
            }
        }
        let normer = Normer {
            t2s: &t2s,
            invisible: &Js::class(r"\p{Cf}", "u")?,
            between_words: &Js::class(r"[^\p{L}\p{M}\p{N}]+", "u")?,
            spaces: &Js::class(r"\s+", "")?,
        };
        let mut digit_word = HashMap::new();
        for code in [
            SpokenLanguage::Vi,
            SpokenLanguage::Ko,
            SpokenLanguage::Ru,
            SpokenLanguage::Ms,
            SpokenLanguage::Fr,
            SpokenLanguage::Hi,
        ] {
            for (d, words) in language(code)?.contact.digit_words.iter().enumerate() {
                let Some(d) = digit(d) else { continue };
                for w in words {
                    digit_word.insert(normer.norm(w), d);
                }
            }
        }
        let mut unspaced = HashMap::new();
        for code in [SpokenLanguage::Th, SpokenLanguage::Ja, SpokenLanguage::Ko] {
            for (d, words) in language(code)?.contact.digit_words.iter().enumerate() {
                let Some(d) = digit(d) else { continue };
                for w in words {
                    unspaced.insert(to_lower_case(w), d);
                }
            }
        }
        for (c, (d, han)) in &numeral {
            if *han {
                unspaced.insert(c.to_string(), *d);
            }
        }
        let korean = &language(SpokenLanguage::Ko)?.contact.digit_words;
        let korean_digit: HashSet<String> =
            korean.iter().flatten().map(|w| to_lower_case(w)).collect();
        let mut korean_syllable = HashMap::new();
        for (d, words) in korean.iter().enumerate() {
            let Some(d) = digit(d) else { continue };
            for w in words {
                let mut chars = w.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    korean_syllable.insert(c, d);
                }
            }
        }
        let han_alone = |w: &String| {
            let mut chars = w.chars();
            matches!((chars.next(), chars.next()), (Some(c), None) if c.len_utf16() == 1 && is_han(c))
        };
        let unspaced_words = longest_first(unspaced.keys().filter(|w| !han_alone(w)));
        let run_words = longest_first(unspaced.keys().filter(|w| !korean_digit.contains(*w)));
        let asks = |pick: fn(&LexiconLanguage) -> &Vec<LexiconEntry>| {
            compile_each(&t2s, others().flat_map(pick))
        };
        Some(Self {
            invisible: Js::class(r"\p{Cf}", "u")?,
            between_words: Js::class(r"[^\p{L}\p{M}\p{N}]+", "u")?,
            spaces: Js::class(r"\s+", "")?,
            ban: compile_each(
                &t2s,
                lexicon()
                    .en_speech_ban
                    .iter()
                    .chain(others().flat_map(|l| &l.speech_ban)),
            )?,
            counsel: asks(|l| &l.counsel_words)?,
            visa: asks(|l| &l.asks.visa)?,
            trip: asks(|l| &l.asks.trip)?,
            pay: asks(|l| &l.asks.pay)?,
            card: asks(|l| &l.asks.card)?,
            teacher: Js::from(&sources.teacher_words)?,
            kana: Js::class(&sources.kana.source, &sources.kana.flags)?,
            unspoken_visa: Js::from(&sources.unspoken_visa)?,
            spoken_address: Js::from(&sources.spoken_address)?,
            numeral,
            digit_word,
            unspaced,
            unspaced_words,
            run_words,
            korean_syllable,
            t2s,
        })
    }

    fn normer(&self) -> Normer<'_> {
        Normer {
            t2s: &self.t2s,
            invisible: &self.invisible,
            between_words: &self.between_words,
            spaces: &self.spaces,
        }
    }

    fn norm(&self, s: &str) -> String {
        self.normer().norm(s)
    }

    fn numerals(&self, s: &str, han: bool) -> String {
        simplify(&self.t2s, &nfc(s))
            .chars()
            .map(|c| match self.numeral.get(&c) {
                Some(&(d, is_han)) if han || !is_han => d,
                _ => c,
            })
            .collect()
    }

    fn korean_digits(&self, token: &str) -> Option<String> {
        let word = self.norm(token);
        let digits: Option<Vec<String>> = word
            .chars()
            .map(|c| self.korean_syllable.get(&c).map(char::to_string))
            .collect();
        digits.filter(|d| d.len() >= 3).map(|d| d.join(" "))
    }

    /// Each word that is a digit word as its digit, only in runs that hold `min` digits or more.
    fn spaced_runs(&self, s: &str, min: usize) -> String {
        // As `split` with a captured separator: words at the even places, what parts them at the odd ones.
        let separator = |c: char| is_space(c) || "-–—./·,".contains(c);
        let mut tokens = vec![String::new()];
        let mut parting = false;
        for c in s.chars() {
            if separator(c) != parting {
                parting = !parting;
                tokens.push(String::new());
            }
            if let Some(token) = tokens.last_mut() {
                token.push(c);
            }
        }
        if parting {
            tokens.push(String::new());
        }
        let digits: Vec<Option<String>> = tokens
            .iter()
            .step_by(2)
            .map(|token| match self.digit_word.get(&self.norm(token)) {
                Some(d) => Some(d.to_string()),
                None if min > 1 => self.korean_digits(token),
                None => None,
            })
            .collect();
        let mut k = 0;
        for run in digits.split(Option::is_none) {
            let held: usize = run.iter().flatten().map(|d| d.split(' ').count()).sum();
            if held >= min {
                for (j, digit) in run.iter().flatten().enumerate() {
                    if let Some(token) = tokens.get_mut((k + j) * 2) {
                        token.clone_from(digit);
                    }
                }
            }
            // The run and the word that ended it.
            k += run.len() + 1;
        }
        tokens.concat()
    }

    /// Runs of `min` or more digit words, separators allowed between them, as their digits.
    fn unspaced_runs(&self, s: &str, min: usize, words: &[Vec<char>]) -> String {
        let s: Vec<char> = s.chars().collect();
        let separator = |c: char| is_space(c) || "-・、,.".contains(c);
        // The run that begins at each place, read from the last place to the first: a run that is not taken is read again from its
        // second character, and to follow it anew each time would take the square of the text's length.
        let mut runs: Vec<Option<Run>> = vec![None; s.len()];
        // The first place from each one on that is no separator.
        let mut past: Vec<usize> = vec![s.len(); s.len() + 1];
        for (at, &c) in s.iter().enumerate().rev() {
            let behind = if separator(c) {
                past.get(at + 1).copied()
            } else {
                None
            };
            if let Some(place) = past.get_mut(at) {
                *place = behind.unwrap_or(at);
            }
            let rest = s.get(at..).unwrap_or_default();
            let Some(word) = words.iter().find(|w| rest.starts_with(w)) else {
                continue;
            };
            let text: String = word.iter().collect();
            let end = at + word.len();
            let next = past.get(end).copied().unwrap_or(s.len());
            let rest = runs.get(next).copied().flatten();
            let run = Run {
                digit: self.unspaced.get(&text).copied(),
                n: rest.map_or(1, |r| r.n + 1),
                unambiguous: !AMBIGUOUS_KANA.contains(&text.as_str())
                    || rest.is_some_and(|r| r.unambiguous),
                next,
                end: rest.map_or(end, |r| r.end),
            };
            if let Some(place) = runs.get_mut(at) {
                *place = Some(run);
            }
        }
        let mut out = String::new();
        let mut i = 0;
        while let Some(&c) = s.get(i) {
            let first = runs.get(i).copied().flatten();
            if let Some(first) = first.filter(|r| r.n >= min && r.unambiguous) {
                let mut run = Some(first);
                while let Some(r) = run {
                    out.extend(r.digit);
                    run = runs.get(r.next).copied().flatten();
                }
                i = first.end;
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    }

    fn ask(&self, transcript: &str) -> Option<Ask> {
        let t = Text::new(&self.norm(transcript));
        let t = self.card.replace_all(t, " card ");
        if self.visa.test(&t) {
            Some(Ask::Visa)
        } else if self.trip.test(&t) {
            Some(Ask::Trip)
        } else if self.pay.test(&t) {
            Some(Ask::Pay)
        } else {
            None
        }
    }
}

/// What `norm` needs, before the lists that need `norm` are built.
struct Normer<'a> {
    t2s: &'a HashMap<char, char>,
    invisible: &'a Js,
    between_words: &'a Js,
    spaces: &'a Js,
}

impl Normer<'_> {
    fn norm(&self, s: &str) -> String {
        if s.is_ascii() {
            let words = s.split(|c: char| !c.is_ascii_alphanumeric());
            let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
            return words.join(" ").to_ascii_lowercase();
        }
        let lower = to_lower_case(&self.invisible.replace(&nfc(s), ""));
        let spaced = self.between_words.replace(&simplify(self.t2s, &lower), " ");
        let one = self.spaces.replace(&spaced, " ");
        // No space between two Thai characters.
        let chars: Vec<char> = trim(&one).chars().collect();
        let thai = |c: Option<&char>| c.is_some_and(|c| ('\u{e00}'..='\u{e7f}').contains(c));
        chars
            .iter()
            .enumerate()
            .filter(|&(i, &c)| {
                !(c == ' ' && i > 0 && thai(chars.get(i - 1)) && thai(chars.get(i + 1)))
            })
            .map(|(_, &c)| c)
            .collect()
    }
}

static LISTS: LazyLock<Option<Lists>> = LazyLock::new(Lists::build);

fn lists() -> Option<&'static Lists> {
    LISTS.as_ref()
}

/// `stripInvisible`: every format character out. Only what is screened loses them, never what is spoken.
#[must_use]
pub fn strip_invisible(s: &str) -> String {
    lists().map_or_else(|| s.to_owned(), |l| l.invisible.replace(s, ""))
}

/// Text as the lists read it.
#[must_use]
pub fn norm(s: &str) -> String {
    lists().map_or_else(String::new, |l| l.norm(s))
}

/// `isTeacherTalkI18n`. 先生 is "teacher" in Japanese and "Mr." in Chinese: a teacher only beside kana.
#[must_use]
pub fn is_teacher_talk_i18n(t: &str) -> bool {
    lists().is_some_and(|l| {
        let x = simplify(&l.t2s, &nfc(t));
        let text = Text::new(&x);
        l.teacher.test(&text) || (x.contains("先生") && l.kana.test(&text))
    })
}

/// What a person asks for that eno.vn does not offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Visa,
    Trip,
    Pay,
}

/// `i18nAsk`: in any of the nine languages; `None` for anything else, a mention included.
#[must_use]
pub fn i18n_ask(transcript: &str) -> Option<Ask> {
    lists()?.ask(transcript)
}

/// `i18nUnspeakable`: by the lists of every language, whatever the turn's.
#[must_use]
pub fn i18n_unspeakable(sentence: &str, teacher_turn: bool) -> bool {
    let (Some(l), Some(claims)) = (lists(), trust_claims()) else {
        return true;
    };
    let t = Text::new(&l.norm(sentence));
    l.ban.test(&t)
        || claims.test(&t)
        || l.unspoken_visa.test(&t)
        || (teacher_turn && l.counsel.test(&t))
        || l.spoken_address
            .test(&Text::new(&to_lower_case(&nfc(sentence))))
}

/// `digitize`: for the check of one sentence.
#[must_use]
pub fn digitize(sentence: &str) -> String {
    lists().map_or_else(
        || sentence.to_owned(),
        |l| {
            let numerals = l.numerals(sentence, true);
            l.spaced_runs(&l.unspaced_runs(&numerals, 8, &l.unspaced_words), 1)
        },
    )
}

/// `digitizeRuns`: for a whole turn's digits, digit words only where three or more follow one another.
#[must_use]
pub fn digitize_runs(s: &str) -> String {
    lists().map_or_else(
        || s.to_owned(),
        |l| {
            let numerals = l.numerals(s, false);
            l.spaced_runs(&l.unspaced_runs(&numerals, 3, &l.run_words), 3)
        },
    )
}

static YES_NO: LazyLock<(HashSet<String>, HashSet<String>)> = LazyLock::new(|| {
    (
        others().flat_map(|l| &l.yes).map(|w| norm(w)).collect(),
        others().flat_map(|l| &l.no).map(|w| norm(w)).collect(),
    )
});

/// `isI18nYes`: a whole short yes to the offer, never a no.
#[must_use]
pub fn is_i18n_yes(t: &str) -> bool {
    let t = norm(t);
    YES_NO.0.contains(&t) && !YES_NO.1.contains(&t)
}

/// `warmLanguageLists`: builds every list once, on a thread of its own, and returns at once. A sentence that comes first
/// waits for the same build.
pub fn warm_language_lists() {
    static WARMED: Once = Once::new();
    WARMED.call_once(|| {
        let warm = || {
            let _ = (
                lexicon(),
                lists(),
                trust_claims(),
                lines_for(SpokenLanguage::En),
            );
            LazyLock::force(&YES_NO);
            crate::guards::warm();
        };
        if let Err(error) = std::thread::Builder::new().spawn(warm) {
            tracing::warn!(%error, "the concierge's lists wait for their first use");
        }
    });
}

#[cfg(test)]
#[path = "i18n_index_tests.rs"]
mod tests;
