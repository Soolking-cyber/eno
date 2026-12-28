//! `src/lib/mt-job-words.ts`; unit `area:mt#1`, note `area-mt-1.md`.
//!
//! The word lists of the twelve new listing languages, for the checks of [`crate::mt_job`]. Every pattern, list and character set is
//! `rust/contract/mt-words.json`, written from the TypeScript (it builds most patterns inside closures). A pattern is compiled at its
//! first use.
//!
//! One difference in how, none in what: an "after an amount" pattern is searched with `(?=(?:word))` in front of it, so that its long
//! lookbehind runs only where the word starts.

#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{LazyLock, OnceLock},
};

use eno_base::detect_lang::reads_as_vietnamese;
use js_compat::text::{nfc, to_lower_case, utf16_len};
use regress::{Flags, Regex};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewLang {
    ZhHant,
    Fil,
    Id,
    Lo,
    De,
    Pl,
    Ta,
    Es,
    My,
    Tr,
    Ar,
    He,
}

/// In the TypeScript's order.
pub const NEW_LISTING_LANGS: [NewLang; 12] = [
    NewLang::ZhHant,
    NewLang::Fil,
    NewLang::Id,
    NewLang::Lo,
    NewLang::De,
    NewLang::Pl,
    NewLang::Ta,
    NewLang::Es,
    NewLang::My,
    NewLang::Tr,
    NewLang::Ar,
    NewLang::He,
];

impl NewLang {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ZhHant => "zh-Hant",
            Self::Fil => "fil",
            Self::Id => "id",
            Self::Lo => "lo",
            Self::De => "de",
            Self::Pl => "pl",
            Self::Ta => "ta",
            Self::Es => "es",
            Self::My => "my",
            Self::Tr => "tr",
            Self::Ar => "ar",
            Self::He => "he",
        }
    }

    /// `isNewListingLang`
    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        NEW_LISTING_LANGS.into_iter().find(|l| l.code() == code)
    }

    /// `NEW_LATIN`
    #[must_use]
    pub const fn is_latin(self) -> bool {
        matches!(
            self,
            Self::Fil | Self::Id | Self::De | Self::Pl | Self::Es | Self::Tr
        )
    }
}

// ── The data ───────────────────────────────────────────────────────────────────

struct Compiled {
    source: String,
    flags: String,
    regex: OnceLock<Option<Regex>>,
}

impl Compiled {
    fn new(source: String, flags: &str) -> &'static Self {
        // Made once, when the data loads, and kept for the life of the process.
        Box::leak(Box::new(Self {
            source,
            // `g` is the caller's loop.
            flags: flags.replace('g', ""),
            regex: OnceLock::new(),
        }))
    }

    /// `None` only for a pattern `regress` refuses; a test compiles every one.
    fn regex(&self) -> Option<&Regex> {
        self.regex
            .get_or_init(|| Regex::with_flags(&self.source, Flags::from(self.flags.as_str())).ok())
            .as_ref()
    }
}

#[derive(Clone, Copy)]
pub struct Pattern(&'static Compiled);

impl std::fmt::Debug for Pattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "/{}/{}", self.0.source, self.0.flags)
    }
}

impl Pattern {
    /// `re.test(text)`
    #[must_use]
    pub fn test(&self, text: &str) -> bool {
        self.0.regex().is_some_and(|re| re.find(text).is_some())
    }

    /// `text.replace(re, with)` of a global pattern; `with` has no `$`.
    fn replace_all<'a>(&self, text: Cow<'a, str>, with: &str) -> Cow<'a, str> {
        let Some(re) = self.0.regex() else {
            return text;
        };
        let mut out = String::new();
        let mut last = 0;
        let mut found = false;
        for m in re.find_iter(&text) {
            found = true;
            out.push_str(&text[last..m.start()]);
            out.push_str(with);
            last = m.end();
        }
        if !found {
            return text;
        }
        out.push_str(&text[last..]);
        out.into()
    }
}

/// One of a family's tests. `After` is `alone.test(text) && full.test(text)`.
#[derive(Debug)]
enum Matcher {
    One(Pattern),
    After { alone: Pattern, full: Pattern },
}

#[derive(Debug)]
pub struct CurrencyFamily {
    pub kind: &'static str,
    any: Vec<Matcher>,
}

impl CurrencyFamily {
    /// `re.some((r) => r.test(text))`
    #[must_use]
    pub fn matches(&self, text: &str) -> bool {
        self.any.iter().any(|m| match m {
            Matcher::One(re) => re.test(text),
            Matcher::After { alone, full } => alone.test(text) && full.test(text),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LangFile {
    one: usize,
    next: usize,
    /// `null` is NaN.
    factors: Vec<Option<f64>>,
    unit_first: Option<usize>,
    #[serde(default)]
    unit_first_table: Vec<(usize, Option<f64>)>,
    /// (kind, [(pattern, 1 when it counts only after an amount)])
    currencies: Vec<(String, Vec<(usize, u8)>)>,
    forbidden: Vec<(String, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    amount_prefix: HashMap<String, String>,
    langs: HashMap<String, LangFile>,
    unclear: usize,
    permit_source: Vec<usize>,
    register_source: usize,
    card: usize,
    messengers: Vec<(usize, String)>,
    common_words: HashMap<String, String>,
    english_little: String,
    english_listing: String,
    vi_words: String,
    vi_small: String,
    vi_unmarked: String,
    french_little: String,
    han_simplified: String,
    han_traditional: String,
    patterns: Vec<(String, String)>,
}

struct Tables {
    one: Pattern,
    next: Pattern,
    factors: Vec<f64>,
    unit_first: Option<Pattern>,
    unit_first_table: Vec<(Pattern, f64)>,
    currencies: Vec<CurrencyFamily>,
    forbidden: Vec<(&'static str, Pattern)>,
}

type Words = HashSet<String>;

struct Data {
    /// In the order of [`NewLang`].
    langs: Vec<Tables>,
    unclear: Pattern,
    permit_source: Vec<Pattern>,
    register_source: Pattern,
    card: Pattern,
    messengers: Vec<(Pattern, String)>,
    common: Vec<(NewLang, Words)>,
    english_little: Words,
    english_listing: Words,
    vi_words: Words,
    vi_small: Words,
    vi_unmarked: Words,
    english_all: Words,
    vietnamese_all: Words,
    french_little: Words,
    han_simplified: HashSet<char>,
    han_traditional: HashSet<char>,
    // The literals written inside the functions.
    word: Pattern,
    letter: Pattern,
    han: Pattern,
    latin: Pattern,
    capital: Pattern,
    mark: Pattern,
}

static DATA: LazyLock<Option<Data>> = LazyLock::new(Data::load);

fn words(list: &str) -> Words {
    list.split(' ').map(str::to_owned).collect()
}

impl Data {
    fn load() -> Option<Self> {
        let file: File =
            serde_json::from_str(include_str!("../../../contract/mt-words.json")).ok()?;
        let patterns: Vec<Pattern> = file
            .patterns
            .iter()
            .map(|(source, flags)| Pattern(Compiled::new(source.clone(), flags)))
            .collect();
        let at = |i: usize| patterns.get(i).copied();
        let mut langs = Vec::new();
        for lang in NEW_LISTING_LANGS {
            let l = file.langs.get(lang.code())?;
            let prefix = file.amount_prefix.get(lang.code())?;
            // An after-an-amount pattern is built once however many families use it.
            let mut full: HashMap<usize, Pattern> = HashMap::new();
            let mut currencies = Vec::new();
            for (kind, any) in &l.currencies {
                let mut matchers = Vec::new();
                for &(i, after) in any {
                    let alone = at(i)?;
                    matchers.push(if after == 0 {
                        Matcher::One(alone)
                    } else {
                        let word = &alone.0.source;
                        let full = *full.entry(i).or_insert_with(|| {
                            Pattern(Compiled::new(
                                format!("(?=(?:{word})){prefix}(?:{word})"),
                                &alone.0.flags,
                            ))
                        });
                        Matcher::After { alone, full }
                    });
                }
                currencies.push(CurrencyFamily {
                    kind: kind.clone().leak(),
                    any: matchers,
                });
            }
            langs.push(Tables {
                one: at(l.one)?,
                next: at(l.next)?,
                factors: l.factors.iter().map(|n| n.unwrap_or(f64::NAN)).collect(),
                unit_first: match l.unit_first {
                    Some(i) => Some(at(i)?),
                    None => None,
                },
                unit_first_table: l
                    .unit_first_table
                    .iter()
                    .map(|&(i, n)| Some((at(i)?, n.unwrap_or(f64::NAN))))
                    .collect::<Option<_>>()?,
                currencies,
                forbidden: l
                    .forbidden
                    .iter()
                    .map(|(kind, i)| Some((&*kind.clone().leak(), at(*i)?)))
                    .collect::<Option<_>>()?,
            });
        }
        let common = NEW_LISTING_LANGS
            .into_iter()
            .filter_map(|l| Some((l, words(file.common_words.get(l.code())?))))
            .collect();
        let english_little = words(&file.english_little);
        let english_listing = words(&file.english_listing);
        let vi_words = words(&file.vi_words);
        let vi_small = words(&file.vi_small);
        let vi_unmarked = words(&file.vi_unmarked);
        let literal = |source: &str| Pattern(Compiled::new(source.to_owned(), "u"));
        Some(Self {
            langs,
            unclear: at(file.unclear)?,
            permit_source: file
                .permit_source
                .iter()
                .map(|&i| at(i))
                .collect::<Option<_>>()?,
            register_source: at(file.register_source)?,
            card: at(file.card)?,
            messengers: file
                .messengers
                .iter()
                .map(|(i, name)| Some((at(*i)?, name.clone())))
                .collect::<Option<_>>()?,
            common,
            english_all: english_little.union(&english_listing).cloned().collect(),
            vietnamese_all: vi_words
                .iter()
                .chain(&vi_small)
                .chain(&vi_unmarked)
                .cloned()
                .collect(),
            french_little: words(&file.french_little),
            english_little,
            english_listing,
            vi_words,
            vi_small,
            vi_unmarked,
            han_simplified: file.han_simplified.chars().collect(),
            han_traditional: file.han_traditional.chars().collect(),
            word: literal(r"[\p{L}\p{M}]+(?:['’][\p{L}]+)?"),
            letter: literal(r"\p{L}"),
            han: literal(r"\p{Script=Han}"),
            latin: literal(r"\p{Script=Latin}"),
            capital: literal(r"^\p{Lu}"),
            mark: literal(r"\p{M}"),
        })
    }

    fn tables(&self, l: NewLang) -> Option<&Tables> {
        self.langs.get(l as usize)
    }

    /// `text.match(WORD)` of a text already in NFC.
    fn words_of<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.word.0.regex().map_or_else(Vec::new, |re| {
            re.find_iter(text).map(|m| &text[m.range()]).collect()
        })
    }

    fn is(&self, class: Pattern, c: char) -> bool {
        class.test(c.encode_utf8(&mut [0; 4]))
    }

    fn is_letter(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_alphabetic()
        } else {
            self.is(self.letter, c)
        }
    }

    /// As much of `tail` as a pattern anchored at its start can see: the few characters that may stand before a scale word (never more
    /// than eight), then the letters and marks of the word. `regress` would otherwise try such a pattern at every later place too, which
    /// for a text full of numbers is its length squared.
    fn window<'a>(&self, tail: &'a str) -> &'a str {
        let end = tail
            .char_indices()
            .enumerate()
            .find(|&(n, (_, c))| n >= 8 && !self.is_letter(c) && !self.is(self.mark, c));
        end.map_or(tail, |(_, (i, _))| &tail[..i])
    }

    fn han_of(&self, text: &str) -> Vec<char> {
        // No Han character is below U+2E80.
        text.chars()
            .filter(|&c| c >= '\u{2e80}' && self.is(self.han, c))
            .collect()
    }
}

// ── Amounts ────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Unit {
    /// NaN: a scale that cannot be read.
    pub mult: f64,
    /// In bytes of the text given.
    pub len: usize,
}

/// `NEW_UNITS[l].read(tail)`: the scale words right after a number.
#[must_use]
pub fn read_unit(l: NewLang, tail: &str) -> Option<Unit> {
    let data = DATA.as_ref()?;
    let t = data.tables(l)?;
    let (mut mult, mut len) = (1.0, 0);
    let mut pattern = t.one;
    while let Some(rest) = tail.get(len..).map(|rest| data.window(rest)) {
        let Some(m) = pattern.0.regex().and_then(|re| re.find(rest)) else {
            break;
        };
        if m.end() == 0 {
            break;
        }
        let group = m.captures.iter().position(Option::is_some);
        mult *= group
            .and_then(|g| t.factors.get(g))
            .copied()
            .unwrap_or(f64::NAN);
        len += m.end();
        pattern = t.next;
    }
    if len > 0 {
        Some(Unit { mult, len })
    } else {
        data.unclear.test(data.window(tail)).then_some(Unit {
            mult: f64::NAN,
            len: 0,
        })
    }
}

/// `NEW_UNITS[l].first(head)`: a unit written before its number (Burmese).
#[must_use]
pub fn unit_first(l: NewLang, head: &str) -> Option<f64> {
    let t = DATA.as_ref()?.tables(l)?;
    let m = t.unit_first?.0.regex()?.find(head)?;
    let word = &head[m.group(1)?];
    Some(
        t.unit_first_table
            .iter()
            .find(|(re, _)| re.test(word))
            .map_or(f64::NAN, |(_, n)| *n),
    )
}

// ── Currencies, wording, names ─────────────────────────────────────────────────

/// `NEW_CURRENCIES[l]`
#[must_use]
pub fn currencies(l: NewLang) -> &'static [CurrencyFamily] {
    DATA.as_ref()
        .and_then(|d| d.tables(l))
        .map_or(&[], |t| &t.currencies)
}

/// `NEW_FORBIDDEN[l]`
#[must_use]
pub fn forbidden(l: NewLang) -> &'static [(&'static str, Pattern)] {
    DATA.as_ref()
        .and_then(|d| d.tables(l))
        .map_or(&[], |t| &t.forbidden)
}

/// Some pattern of `PERMIT_SOURCE` matches.
#[must_use]
pub fn permit_source(s: &str) -> bool {
    DATA.as_ref()
        .is_some_and(|d| d.permit_source.iter().any(|re| re.test(s)))
}

/// `REGISTER_SOURCE.test(s)`
#[must_use]
pub fn register_source(s: &str) -> bool {
    DATA.as_ref().is_some_and(|d| d.register_source.test(s))
}

/// `s.replace(NEW_CARD, ' ')`
#[must_use]
pub fn blank_card(s: &str) -> String {
    DATA.as_ref().map_or_else(
        || s.to_owned(),
        |d| d.card.replace_all(s.into(), " ").into_owned(),
    )
}

/// `MESSENGERS`, one after another.
#[must_use]
pub fn latin_messengers(s: &str) -> String {
    DATA.as_ref().map_or_else(
        || s.to_owned(),
        |d| {
            d.messengers
                .iter()
                .fold(Cow::from(s), |text, (re, name)| re.replace_all(text, name))
                .into_owned()
        },
    )
}

/// `bareLetters`
#[must_use]
pub fn bare_letters(s: &str, l: NewLang) -> Cow<'_, str> {
    match l {
        NewLang::Ar => s
            .replace(
                |c| matches!(c, '\u{640}' | '\u{64b}'..='\u{652}' | '\u{670}'),
                "",
            )
            .into(),
        NewLang::He => s
            .replace(
                |c| {
                    matches!(
                        c,
                        '\u{591}'
                            ..='\u{5bd}'
                                | '\u{5bf}'
                                | '\u{5c1}'
                                | '\u{5c2}'
                                | '\u{5c4}'
                                | '\u{5c5}'
                                | '\u{5c7}'
                    )
                },
                "",
            )
            .into(),
        NewLang::Tr => s.replace('\u{130}', "i").into(),
        _ => s.into(),
    }
}

// ── Is it the language asked for? ──────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HanTarget {
    Hans,
    Hant,
}

/// `otherChinese`: Chinese written in the other script than `t`.
#[must_use]
pub fn other_chinese(src: &str, out: &str, t: HanTarget) -> bool {
    let Some(d) = DATA.as_ref() else {
        return false;
    };
    let han = d.han_of(src);
    let letters = src.chars().filter(|&c| d.is_letter(c)).count();
    let kept: HashSet<char> = if han.len() * 3 > letters {
        HashSet::new()
    } else {
        han.into_iter().collect()
    };
    let (mut simplified, mut traditional) = (0_usize, 0_usize);
    for c in d.han_of(&nfc(out)) {
        if !kept.contains(&c) {
            simplified += usize::from(d.han_simplified.contains(&c));
            traditional += usize::from(d.han_traditional.contains(&c));
        }
    }
    match t {
        HanTarget::Hant => simplified > traditional,
        HanTarget::Hans => traditional > simplified,
    }
}

/// `w.length === 1 ? w : w.toLowerCase()`
fn lowered(word: &str) -> Cow<'_, str> {
    if utf16_len(word) == 1 {
        word.into()
    } else {
        to_lower_case(word).into()
    }
}

fn count<'a>(list: &Words, among: impl IntoIterator<Item = &'a Cow<'a, str>>) -> usize {
    among
        .into_iter()
        .filter(|w| list.contains(w.as_ref()))
        .count()
}

/// `inLatin`: written in this one of the six Latin-letter languages. `false` for the other six (the TypeScript is never asked).
#[must_use]
pub fn in_latin(s: &str, l: NewLang) -> bool {
    let Some(d) = DATA.as_ref() else {
        return false;
    };
    let Some((_, mine)) = d.common.iter().find(|(lang, _)| *lang == l) else {
        return false;
    };
    let text = nfc(s);
    let all: Vec<Cow<'_, str>> = d.words_of(&text).into_iter().map(lowered).collect();
    let own: Vec<&str> = all
        .iter()
        .map(AsRef::as_ref)
        .filter(|w| mine.contains(*w))
        .collect();
    own.len() >= 2
        && own.iter().any(|w| utf16_len(w) >= 4)
        && d.common
            .iter()
            .filter(|(lang, _)| *lang != l)
            .map(|(_, list)| list)
            .chain([&d.english_all, &d.vietnamese_all, &d.french_little])
            .all(|list| count(list, &all) < own.len())
}

/// `wrongLanguage`: why an answer in one of the six Latin-letter languages is not in it.
#[must_use]
pub fn wrong_language(src: &str, out: &str, l: NewLang) -> Option<&'static str> {
    if !l.is_latin() {
        return None;
    }
    let d = DATA.as_ref()?;
    let (mut letters, mut latin) = (0_usize, 0_usize);
    for c in out.chars().filter(|&c| d.is_letter(c)) {
        letters += 1;
        latin += usize::from(c.is_ascii() || d.is(d.latin, c));
    }
    if latin * 2 < letters {
        return Some("not in the target script");
    }
    let (out, source) = (nfc(out), nfc(src));
    let words = d.words_of(&out);
    let source = d.words_of(&source);
    let as_written: HashSet<&str> = source.iter().copied().collect();
    // Each word of the answer with its small letters, made once.
    let small: Vec<Cow<'_, str>> = words.iter().copied().map(lowered).collect();
    let pairs = || words.iter().copied().zip(&small);
    let mine = d.common.iter().find(|(lang, _)| *lang == l).map(|c| &c.1)?;
    let own = count(mine, &small);
    let copied_is_prose = reads_as_vietnamese(src);
    let maybe_vi = || pairs().filter(|(w, _)| copied_is_prose || !as_written.contains(w));
    let vietnamese = count(&d.vi_words, maybe_vi().map(|p| p.1))
        + maybe_vi().filter(|(w, _)| d.vi_small.contains(*w)).count();
    if vietnamese >= 2 && vietnamese > own {
        return Some("still Vietnamese");
    }
    let unmarked = count(&d.vi_unmarked, &small);
    if unmarked >= 3 && unmarked > own {
        return Some("still Vietnamese");
    }
    let maybe_en = || {
        pairs()
            .filter(|(w, _)| own == 0 || !(as_written.contains(w) && d.capital.test(w)))
            .map(|p| p.1)
    };
    let little = count(&d.english_little, maybe_en());
    let english = little + count(&d.english_listing, maybe_en());
    let borrows = matches!(l, NewLang::Fil | NewLang::Id);
    if english >= 2 && english > own && (!borrows || little > own) {
        return Some("returned untranslated");
    }
    if own == 0
        && d.common
            .iter()
            .any(|(lang, list)| *lang != l && count(list, &small) >= 3)
    {
        return Some("not the target language");
    }
    let had: HashSet<String> = source.iter().map(|w| to_lower_case(w)).collect();
    let prose = count(&d.english_little, &small)
        + count(&d.english_listing, &small)
        + count(&d.vi_words, &small);
    if prose >= 1 && words.len() >= 2 && words.iter().all(|w| had.contains(&to_lower_case(w))) {
        return Some("returned untranslated");
    }
    None
}
