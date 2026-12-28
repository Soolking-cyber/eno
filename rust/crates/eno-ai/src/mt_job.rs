//! `src/lib/mt-job.ts`; unit `area:mt#2`, note `area-mt-2.md`.
//!
//! The daily listing translation: the work list Reach is given, the checks every returned row passes, and the write. The patterns and word
//! lists are `rust/contract/mt-job.json`, written from the TypeScript. The lists of the twelve new languages are `mt_job_words`.

#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use aws_lc_rs::digest;
use eno_base::{
    detect_lang::{
        VI_DIACRITIC, detect_content_lang, may_be_vietnamese, reads_as_vietnamese,
        vietnamese_word_share,
    },
    i18n_langs::{LANGS, LISTING_LANGS, Lang, in_every_language},
};
use eno_bridge::{Bridge, Purge};
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::Secret;
use indexmap::IndexMap;
use js_compat::text::{
    is_space, nfc, nfkc, to_lower_case, to_upper_case, trim, utf16_len, utf16_slice,
};
use regress::{Flags, Regex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};
use tokio::sync::Semaphore;

use crate::{
    mt_job_words::{self as words, HanTarget, NewLang},
    translate::spelled_place,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MtRowIn {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum MtError {
    Db(Arc<DbError>),
    Scope(ScopeError),
    /// `rust/contract/mt-job.json` does not load. A test holds that it does.
    Rules,
    /// The checking thread died.
    Panicked,
}

impl fmt::Display for MtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => error.fmt(f),
            Self::Scope(error) => error.fmt(f),
            Self::Rules => f.write_str("the translation rules did not load"),
            Self::Panicked => f.write_str("the translation check failed"),
        }
    }
}

impl std::error::Error for MtError {}

impl From<DbError> for MtError {
    fn from(error: DbError) -> Self {
        Self::Db(Arc::new(error))
    }
}

impl From<sqlx::Error> for MtError {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<ScopeError> for MtError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

pub const HAIKU_ROW_PREFIX: &str = "haiku1_";

pub const MAX_ROWS_PER_POST: usize = 200;

pub const MT_POST_BODY_CAP: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MtSource {
    pub hash: String,
    pub text: String,
    pub targets: Vec<Lang>,
    pub listings: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MtTodo {
    pub sources: Vec<MtSource>,
    pub pairs: usize,
    pub live: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rejected {
    pub hash: String,
    pub target: String,
    pub why: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MtWriteResult {
    pub written: usize,
    pub rejected: Vec<Rejected>,
    pub listing_ids: Vec<String>,
}

// ── The rules ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Source {
    source: String,
    flags: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    script: HashMap<String, Source>,
    phone: Source,
    contact: Source,
    visa_families: Vec<(String, Source)>,
    foreign_currencies: Vec<(String, Source)>,
    unit_words: Vec<(String, f64)>,
    unit_signs: Vec<(String, f64)>,
    unit_word: Source,
    amount: Source,
    journey: Source,
    hanh_trinh: Source,
    card: Source,
    digit_zeros: Vec<u32>,
    line_then_address: Source,
    script_seam: Source,
    messenger_then_address: Source,
    listing_words: HashSet<String>,
    en_glue: HashSet<String>,
    en_only: HashSet<String>,
    vi_listing_words: HashSet<String>,
    vi_unmarked: HashSet<String>,
    title_words: HashSet<String>,
}

struct Rules {
    file: File,
    script: HashMap<String, Regex>,
    phone: Regex,
    contact: Regex,
    visa_families: Vec<(String, Regex)>,
    foreign_currencies: Vec<(String, Regex)>,
    unit_word: Regex,
    amount: Regex,
    journey: Regex,
    hanh_trinh: Regex,
    card: Regex,
    line_then_address: Regex,
    script_seam: Regex,
    messenger_then_address: Regex,
    vi_diacritic: Regex,
    // The small literals written inside the functions of mt-job.ts.
    letter: Regex,
    number: Regex,
    upper: Regex,
    latin: Regex,
    capitalised: Regex,
    dong_and_so: Regex,
    list_comma: Regex,
    grouped: Regex,
    grouped_decimal: Regex,
}

fn flags(re: &str) -> Flags {
    // `g` is the caller's loop.
    Flags::from(re.replace('g', "").as_str())
}

fn compile(source: &str, with: &str) -> Option<Regex> {
    Regex::with_flags(source, flags(with)).ok()
}

fn rx(s: &Source) -> Option<Regex> {
    compile(&s.source, &s.flags)
}

fn list(s: &[(String, Source)]) -> Option<Vec<(String, Regex)>> {
    s.iter().map(|(k, s)| Some((k.clone(), rx(s)?))).collect()
}

static RULES: LazyLock<Option<Rules>> = LazyLock::new(Rules::load);

/// Which of the twelve new languages this is (`NEW_LISTING_LANGS`).
fn new_lang(l: Lang) -> Option<NewLang> {
    Some(match l {
        Lang::ZhHant => NewLang::ZhHant,
        Lang::Fil => NewLang::Fil,
        Lang::Id => NewLang::Id,
        Lang::Lo => NewLang::Lo,
        Lang::De => NewLang::De,
        Lang::Pl => NewLang::Pl,
        Lang::Ta => NewLang::Ta,
        Lang::Es => NewLang::Es,
        Lang::My => NewLang::My,
        Lang::Tr => NewLang::Tr,
        Lang::Ar => NewLang::Ar,
        Lang::He => NewLang::He,
        _ => return None,
    })
}

/// `NEW_LISTING_LANGS`, in its order.
const NEW_LANGS_IN_ORDER: [Lang; 12] = [
    Lang::ZhHant,
    Lang::Fil,
    Lang::Id,
    Lang::Lo,
    Lang::De,
    Lang::Pl,
    Lang::Ta,
    Lang::Es,
    Lang::My,
    Lang::Tr,
    Lang::Ar,
    Lang::He,
];

/// `NEW_LATIN`
fn new_latin(l: NewLang) -> bool {
    use NewLang::{De, Es, Fil, Id, Pl, Tr};
    matches!(l, Fil | Id | De | Pl | Es | Tr)
}

fn has(re: &Regex, s: &str) -> bool {
    re.find(s).is_some()
}

fn replace(re: &Regex, s: &str, with: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for m in re.find_iter(s) {
        out.push_str(&s[last..m.start()]);
        out.push_str(with);
        last = m.end();
    }
    out.push_str(&s[last..]);
    out
}

/// `split(/\s+/).filter(Boolean)`
fn spaced(s: &str) -> impl Iterator<Item = &str> {
    s.split(is_space).filter(|w| !w.is_empty())
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        // Writing into a String cannot fail.
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// `mtHash`
pub fn mt_hash(text: &str) -> String {
    hex(&Sha1::digest(text.as_bytes()))
}

/// `mtRowId`
pub fn mt_row_id(hash: &str, target: &str) -> String {
    let mut id = mt_hash(&format!("{hash}|{target}"));
    id.truncate(25);
    format!("{HAIKU_ROW_PREFIX}{id}")
}

struct Amount {
    value: f64,
    digits: String,
    parts: Vec<f64>,
}

fn digits_of(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn trim_punctuation(t: &str) -> &str {
    t.trim_end_matches(['.', ',', ';', ':', '!', '?'])
}

/// `[.+]` escaped, as the two contact patterns do before an address goes into them.
fn escape_address(a: &str) -> String {
    a.replace('.', "\\.").replace('+', "\\+")
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
}

fn is_bidi(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}')
}

fn no_spaces(l: Lang) -> bool {
    matches!(l, Lang::Km | Lang::Lo | Lang::My)
}

fn right_to_left(l: Lang) -> bool {
    matches!(l, Lang::Ar | Lang::He)
}

/// `tidied`, of a string: what is stored, before the trim.
pub fn tidied(value: &str, target: Lang) -> Cow<'_, str> {
    if no_spaces(target) {
        value.replace('\u{200b}', "").into()
    } else if right_to_left(target) {
        value.replace(is_direction_mark, "").into()
    } else {
        value.into()
    }
}

impl Rules {
    fn load() -> Option<Self> {
        let file: File =
            serde_json::from_str(include_str!("../../../contract/mt-job.json")).ok()?;
        Some(Self {
            script: file
                .script
                .iter()
                .map(|(k, s)| Some((k.clone(), rx(s)?)))
                .collect::<Option<_>>()?,
            phone: rx(&file.phone)?,
            contact: rx(&file.contact)?,
            visa_families: list(&file.visa_families)?,
            foreign_currencies: list(&file.foreign_currencies)?,
            unit_word: rx(&file.unit_word)?,
            amount: rx(&file.amount)?,
            journey: rx(&file.journey)?,
            hanh_trinh: rx(&file.hanh_trinh)?,
            card: rx(&file.card)?,
            line_then_address: rx(&file.line_then_address)?,
            script_seam: rx(&file.script_seam)?,
            messenger_then_address: rx(&file.messenger_then_address)?,
            vi_diacritic: compile(VI_DIACRITIC, "")?,
            letter: compile(r"\p{L}", "u")?,
            number: compile(r"\p{N}", "u")?,
            upper: compile(r"\p{Lu}", "u")?,
            latin: compile(r"\p{Script=Latin}", "u")?,
            capitalised: compile(r"^\p{Ll}*\p{Lu}", "u")?,
            dong_and_so: compile(r"(?<!\p{L})(?:đ|đồng)(?!\p{L})|(?<!\p{L})số(?=\s*\d)", "u")?,
            list_comma: compile(r"，(?!\d{3}(?![\d\p{Script=Latin}]))", "u")?,
            grouped: compile(r"^\d{1,3}(?:[.,\u00a0 ]\d{3})+$", "")?,
            grouped_decimal: compile(r"^(\d{1,3}(?:[.,\u00a0 ]\d{3})+)[.,](\d+)$", "")?,
            file,
        })
    }

    // ── Letters ──

    fn is_letter(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_alphabetic()
        } else {
            has(&self.letter, c.encode_utf8(&mut [0; 4]))
        }
    }

    fn is_number(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_digit()
        } else {
            has(&self.number, c.encode_utf8(&mut [0; 4]))
        }
    }

    fn is_upper(&self, c: char) -> bool {
        if c.is_ascii() {
            c.is_ascii_uppercase()
        } else {
            has(&self.upper, c.encode_utf8(&mut [0; 4]))
        }
    }

    fn letters(&self, s: &str) -> Vec<char> {
        s.chars().filter(|&c| self.is_letter(c)).collect()
    }

    fn starts_letter(&self, s: &str) -> bool {
        s.chars().next().is_some_and(|c| self.is_letter(c))
    }

    fn starts_upper(&self, s: &str) -> bool {
        s.chars().next().is_some_and(|c| self.is_upper(c))
    }

    /// Without the edges that are not letters.
    fn edges<'a>(&self, s: &'a str) -> &'a str {
        s.trim_matches(|c| !self.is_letter(c))
    }

    fn share(re: &Regex, letters: &[char]) -> f64 {
        let found = letters
            .iter()
            .filter(|c| has(re, c.encode_utf8(&mut [0; 4])))
            .count();
        found as f64 / letters.len() as f64
    }

    fn script_share(&self, text: &str, lang: Lang) -> f64 {
        let Some(re) = self.script.get(lang.as_str()) else {
            return 0.0;
        };
        let letters = self.letters(text);
        if letters.is_empty() {
            0.0
        } else {
            Self::share(re, &letters)
        }
    }

    /// `writtenIn`, for one of the twelve new languages.
    fn written_in(&self, text: &str, lang: Lang, new: NewLang) -> bool {
        if new_latin(new) {
            return words::in_latin(text, new);
        }
        self.script_share(text, lang) >= 0.5
            && (lang != Lang::ZhHant
                || (detect_content_lang(text) == Some("zh")
                    && !words::other_chinese("", text, HanTarget::Hant)))
    }

    // ── What a text needs ──

    fn targets_for(&self, text: &str, all_have_vi_twin: bool, is_new: bool) -> Vec<Lang> {
        let detected = detect_content_lang(text);
        let own = match detected {
            Some("ko") => Some(Lang::Ko),
            Some("ja") => Some(Lang::Ja),
            Some("zh") => Some(Lang::ZhHans),
            Some("ru") => Some(Lang::Ru),
            Some("th") => Some(Lang::Th),
            _ => None,
        };
        let base: &[Lang] = if is_new { &LANGS } else { &LISTING_LANGS };
        base.iter()
            .copied()
            .filter(|&l| match l {
                Lang::Vi => !all_have_vi_twin && !reads_as_vietnamese(text),
                Lang::En => may_be_vietnamese(text) || detected.is_some(),
                _ => !(own == Some(l) && self.script_share(text, l) >= 0.5),
            })
            .collect()
    }

    fn translatable(&self, text: &str) -> bool {
        !trim(text).is_empty()
            && has(&self.letter, text)
            && spelled_place(text, "en").is_none()
            && spelled_place(text, "vi").is_none()
    }

    // ── Amounts ──

    /// `unitAt`: the unit word's factor and how many bytes of `tail` it takes.
    fn unit_at(&self, tail: &str, lang: Option<NewLang>) -> Option<(f64, usize)> {
        let sp = tail
            .chars()
            .next()
            .filter(|&c| is_space(c))
            .map_or(0, char::len_utf8);
        let signs = &self.file.unit_signs;
        // The longest word is far shorter; the pattern is anchored, and searching the whole rest of a text would cost its square.
        let head = tail
            .char_indices()
            .nth(32)
            .map_or(tail, |(i, _)| &tail[..i]);
        if let Some(l) = lang {
            return match words::read_unit(l, tail) {
                Some(unit) => Some((unit.mult, unit.len)),
                None => (has(&self.unit_word, head)
                    || signs
                        .iter()
                        .any(|(w, _)| tail[sp..].starts_with(w.as_str())))
                .then_some((f64::NAN, 0)),
            };
        }
        for (word, mult) in signs {
            if tail[sp..].starts_with(word.as_str()) {
                return Some((*mult, sp + word.len()));
            }
        }
        let m = self.unit_word.find(head)?;
        let word = to_lower_case(&head[m.group(1)?]);
        let mult = self
            .file
            .unit_words
            .iter()
            .find(|(w, _)| *w == word)
            .map_or(1.0, |(_, n)| *n);
        Some((mult, m.end()))
    }

    fn value_of(&self, n: &str) -> f64 {
        let number = |s: &str| s.parse::<f64>().unwrap_or(f64::NAN);
        if has(&self.grouped, n) {
            return number(&digits_of(n));
        }
        if let Some(m) = self.grouped_decimal.find(n)
            && let (Some(whole), Some(fraction)) = (m.group(1), m.group(2))
        {
            return number(&format!("{}.{}", digits_of(&n[whole]), &n[fraction]));
        }
        number(&n.replacen(',', ".", 1))
    }

    fn amounts_of(&self, text: &str, lang: Option<NewLang>) -> Vec<Amount> {
        let mut out: Vec<Amount> = Vec::new();
        let (mut prev_end, mut prev_unit) = (0, false);
        while prev_end < text.len() {
            let Some(m) = self.amount.find_from(text, prev_end).next() else {
                break;
            };
            let unit = self.unit_at(&text[m.end()..], lang);
            let first = match (unit, lang) {
                (None, Some(l)) => words::unit_first(l, &text[prev_end..m.start()]),
                _ => None,
            };
            let number = &text[m.range()];
            let value = self.value_of(number) * unit.map(|u| u.0).or(first).unwrap_or(1.0);
            let joins = unit.is_some() && prev_unit && trim(&text[prev_end..m.start()]).is_empty();
            match out.last_mut() {
                Some(last) if joins => {
                    last.value += value;
                    last.parts.push(value);
                    last.digits.push_str(&digits_of(number));
                }
                _ => out.push(Amount {
                    value,
                    digits: digits_of(number),
                    parts: vec![value],
                }),
            }
            prev_end = m.end() + unit.map_or(0, |u| u.1);
            prev_unit = unit.is_some();
        }
        out
    }

    /// `newNumbers`: the digits of the amounts and phone numbers `out` has and `src` does not.
    fn new_numbers(&self, src: &str, out: &str, lang: Option<(Lang, NewLang)>) -> Vec<String> {
        let src_lang = lang.and_then(|_| {
            NEW_LANGS_IN_ORDER
                .iter()
                .filter_map(|&l| Some((l, new_lang(l)?)))
                .find(|&(l, n)| self.written_in(src, l, n))
                .map(|(_, n)| n)
        });
        let src_amounts = self.amounts_of(src, src_lang);
        let values: Vec<f64> = src_amounts
            .iter()
            .flat_map(|a| std::iter::once(a.value).chain(a.parts.iter().copied()))
            .collect();
        let runs: HashSet<String> = self
            .phone
            .find_iter(src)
            .map(|m| digits_of(&src[m.range()]))
            .chain(src_amounts.iter().map(|a| a.digits.clone()))
            .collect();
        let known = |a: &Amount| {
            if a.digits.starts_with('0') {
                runs.contains(&a.digits)
            } else {
                values.iter().any(|&v| near(v, a.value))
            }
        };
        let lang = lang.map(|(_, n)| n);
        let mut bad = Vec::new();
        let mut rest = String::with_capacity(out.len());
        let mut last = 0;
        for m in self.phone.find_iter(out) {
            rest.push_str(&out[last..m.start()]);
            last = m.end();
            let run = &out[m.range()];
            let digits = digits_of(run);
            if runs.contains(&digits) {
                rest.push(' ');
            } else if digits.len() >= 8 && !self.amounts_of(run, lang).iter().all(known) {
                bad.push(digits);
                rest.push(' ');
            } else {
                rest.push_str(run);
            }
        }
        rest.push_str(&out[last..]);
        for a in self.amounts_of(&rest, lang) {
            let new = if a.digits.starts_with('0') {
                a.digits.len() >= 3 && !runs.contains(&a.digits)
            } else {
                // NaN, an unclear unit, is not under 100.
                !matches!(a.value.partial_cmp(&100.0), Some(std::cmp::Ordering::Less)) && !known(&a)
            };
            if new {
                bad.push(a.digits);
            }
        }
        bad
    }

    // ── Contacts ──

    fn known_contact(&self, contact: &str, lower: &str) -> bool {
        let lowered = to_lower_case(contact);
        let said = trim_punctuation(&lowered);
        if lower.contains(said) {
            return true;
        }
        let Some(address) = self.line_then_address.find(said).and_then(|m| m.group(1)) else {
            return false;
        };
        let escaped = escape_address(trim_punctuation(&said[address]));
        compile(
            &format!(r"(?<!\p{{L}})line(?:\s*id)?\s*[:：]?\s*{escaped}(?![a-z0-9_+-]|\.[a-z0-9_])"),
            "u",
        )
        .is_some_and(|re| has(&re, lower))
    }

    fn same_messenger(&self, contact: &str, lower: &str) -> bool {
        let lowered = to_lower_case(contact);
        let said = trim_punctuation(&lowered);
        let Some(m) = self.messenger_then_address.find(said) else {
            return false;
        };
        let (Some(name), Some(address)) = (m.group(1), m.group(2)) else {
            return false;
        };
        let escaped = escape_address(&said[address]);
        compile(
            &format!(r"{}\W{{0,6}}{escaped}(?![a-z0-9_])", &said[name]),
            "u",
        )
        .is_some_and(|re| has(&re, lower))
    }

    fn ascii_digits(&self, t: &str) -> String {
        t.chars()
            .map(|c| {
                let code = u32::from(c);
                match self
                    .file
                    .digit_zeros
                    .iter()
                    .find(|&&zero| (zero..=zero + 9).contains(&code))
                {
                    Some(zero) => char::from_digit(code - zero, 10).unwrap_or(c),
                    None if c == '\u{66b}' => '.',
                    None if c == '\u{66c}' => ',',
                    None => c,
                }
            })
            .collect()
    }

    /// `addsToItsSource`: null when the translation says nothing its source does not; else what it adds.
    fn adds_to_its_source(
        &self,
        src: &str,
        out: &str,
        target: Option<Lang>,
    ) -> Option<&'static str> {
        const NUMBER: &str = "a number its source does not have";
        const CURRENCY: &str = "a currency its source does not have";
        const WORDING: &str = "visa, itinerary or PayPal wording its source does not have";
        let lang = target.and_then(|t| Some((t, new_lang(t)?)));
        let new = lang.map(|(_, n)| n);
        let plain = |t: &str| {
            let p = self.ascii_digits(&nfkc(t));
            match new {
                Some(l) => words::latin_messengers(&words::bare_letters(&p, l)),
                None => p,
            }
        };
        let apart = |t: &str| replace(&self.script_seam, t, " ");
        let (s, o) = (apart(&plain(src)), apart(&plain(out)));
        let wide = |t: &str| plain(&replace(&self.list_comma, t, ", "));
        if !self.new_numbers(&wide(src), &wide(out), lang).is_empty() {
            return Some(NUMBER);
        }
        let lower = to_lower_case(&s);
        if self.contact.find_iter(&o).any(|m| {
            let c = &o[m.range()];
            !self.known_contact(c, &lower) && !(new.is_some() && self.same_messenger(c, &lower))
        }) {
            return Some("a contact its source does not have");
        }
        if let Some(l) = new {
            for family in words::currencies(l) {
                let named = family.matches(&s)
                    || self
                        .foreign_currencies
                        .iter()
                        .any(|(kind, re)| kind == family.kind && has(re, &s));
                if !named && family.matches(&o) {
                    return Some(CURRENCY);
                }
            }
        } else if self
            .foreign_currencies
            .iter()
            .any(|(_, re)| has(re, &o) && !has(re, &s))
        {
            return Some(CURRENCY);
        }
        let so = match new {
            Some(_) => words::blank_card(&o),
            None => o.clone(),
        };
        let so = replace(&self.card, &so, " ");
        let ss = replace(&self.card, &s, " ");
        for (kind, re) in &self.visa_families {
            let said: Cow<'_, str> = if kind == "itinerary" && has(&self.journey, &ss) {
                replace(&self.hanh_trinh, &so, " ").into()
            } else {
                so.as_str().into()
            };
            if has(re, &said) && !has(re, &ss) {
                return Some(WORDING);
            }
        }
        for (kind, pattern) in new.map_or(&[][..], words::forbidden) {
            if !pattern.test(&so) || pattern.test(&ss) {
                continue;
            }
            let said = match *kind {
                "permit" => words::permit_source(&ss),
                "register" => words::register_source(&ss) || words::permit_source(&ss),
                kind => self
                    .visa_families
                    .iter()
                    .any(|(k, re)| k == kind && has(re, &ss)),
            };
            if !said {
                return Some(WORDING);
            }
        }
        None
    }

    // ── Names, copies ──

    fn name_like(&self, text: &str) -> bool {
        let all: Vec<&str> = spaced(text).collect();
        let named: Vec<&str> = all
            .iter()
            .copied()
            .filter(|w| self.starts_letter(w))
            .collect();
        let max = if named.iter().all(|w| has(&self.capitalised, w)) {
            6
        } else {
            3
        };
        let shouted = reads_as_vietnamese(text) && text == to_upper_case(text);
        let phrase = may_be_vietnamese(text) && !named.iter().all(|w| self.starts_upper(w));
        utf16_len(text) <= 60
            && named.len() <= max
            && !shouted
            && !phrase
            && !all.iter().any(|w| {
                let mut word = to_lower_case(w);
                word.retain(|c| !".,:;!?()".contains(c));
                self.file.listing_words.contains(&word)
            })
    }

    fn english_with_vietnamese_names(&self, text: &str) -> bool {
        let t = replace(&self.dong_and_so, &nfc(text), " ");
        if reads_as_vietnamese(&t)
            || !self
                .letters(&t)
                .iter()
                .all(|c| has(&self.latin, c.encode_utf8(&mut [0; 4])))
        {
            return false;
        }
        let found: Vec<&str> = spaced(&t)
            .map(|w| self.edges(w))
            .filter(|w| !w.is_empty())
            .collect();
        let count = |set: &HashSet<String>| found.iter().filter(|w| set.contains(**w)).count();
        let glue = count(&self.file.en_glue);
        if glue < 2 || count(&self.file.en_only) == 0 || glue * 12 < found.len() {
            return false;
        }
        if count(&self.file.vi_unmarked) >= 2 {
            return false;
        }
        let marked: Vec<&&str> = found
            .iter()
            .filter(|w| has(&self.vi_diacritic, w))
            .collect();
        marked.len() * 5 < found.len()
            && marked.iter().all(|w| {
                self.starts_upper(w) && !self.file.vi_listing_words.contains(&to_lower_case(w))
            })
    }

    /// Cut into runs that are words (letters and digits) and runs that are not, in order.
    fn runs<'a>(&self, s: &'a str) -> Vec<(bool, &'a str)> {
        let mut out = Vec::new();
        let (mut start, mut kind) = (0, None);
        for (i, c) in s.char_indices() {
            let word = self.is_letter(c) || self.is_number(c);
            if let Some(was) = kind
                && was != word
            {
                out.push((was, &s[start..i]));
                start = i;
            }
            kind = Some(word);
        }
        if let Some(was) = kind {
            out.push((was, &s[start..]));
        }
        out
    }

    fn words_of<'a>(&self, s: &'a str) -> impl Iterator<Item = &'a str> {
        self.runs(s).into_iter().filter(|r| r.0).map(|r| r.1)
    }

    fn lettersand_digits(&self, t: &str) -> String {
        let lower = to_lower_case(&nfc(t));
        self.words_of(&lower).collect::<Vec<_>>().join(" ")
    }

    fn copies_every_word(&self, src: &str, out: &str) -> bool {
        let (src, out) = (nfc(src), nfc(out));
        let mut want: HashMap<&str, usize> = HashMap::new();
        let mut total = 0;
        for w in self.words_of(&src).filter(|w| self.letters(w).len() >= 2) {
            *want.entry(w).or_default() += 1;
            total += 1;
        }
        let mut got: HashMap<&str, usize> = HashMap::new();
        for w in self.words_of(&out) {
            *got.entry(w).or_default() += 1;
        }
        total >= 2
            && want
                .iter()
                .all(|(w, n)| got.get(w).copied().unwrap_or(0) >= *n)
    }

    fn everyday(&self, lower: &str) -> bool {
        self.file.listing_words.contains(lower)
            || self.file.title_words.contains(lower)
            || self.file.en_glue.contains(lower)
    }

    fn copied_everyday_run(&self, src: &str, out: &str) -> usize {
        let src = nfc(src);
        let own: HashSet<&str> = self.words_of(&src).collect();
        let (mut run, mut max) = (0, 0);
        for t in spaced(&nfc(out)) {
            let w = self.edges(t);
            if !w.is_empty() && own.contains(w) && self.everyday(&to_lower_case(w)) {
                run += 1;
                max = max.max(run);
            } else {
                run = 0;
            }
        }
        max
    }

    /// The translation without the words `copied` says were taken from the source.
    fn without(&self, src: &str, out: &str, copied: impl Fn(&str) -> bool) -> String {
        let src = nfc(src);
        let own: HashSet<&str> = self.words_of(&src).collect();
        let out = nfc(out);
        self.runs(&out)
            .into_iter()
            .filter(|&(word, w)| !(word && own.contains(w) && copied(w)))
            .map(|(_, w)| w)
            .collect()
    }

    fn without_copied_names(&self, src: &str, out: &str) -> String {
        self.without(src, out, |w| {
            self.starts_upper(w) && !self.everyday(&to_lower_case(w))
        })
    }

    fn is_code(&self, w: &str) -> bool {
        let mixed = w.chars().any(|c| self.is_number(c)) && w.chars().any(|c| self.is_letter(c));
        mixed
            || (w.chars().count() >= 2
                && w.chars().all(|c| self.is_letter(c))
                && w.chars().skip(1).any(|c| self.is_upper(c)))
    }

    fn without_copied_codes(&self, src: &str, out: &str) -> String {
        self.without(src, out, |w| {
            let lower = to_lower_case(w);
            self.is_code(w)
                && !has(&self.vi_diacritic, w)
                && !self.everyday(&lower)
                && !self.file.vi_unmarked.contains(&lower)
        })
    }

    // ── The verdict ──

    fn refusal(&self, src: &str, value: &str, target: Lang) -> Option<&'static str> {
        const SCRIPT: &str = "not in the target script";
        const UNTRANSLATED: &str = "returned untranslated";
        const INVISIBLE: &str = "invisible characters";
        if no_spaces(target) && value.contains('\u{200b}') {
            return self
                .refusal(src, &value.replace('\u{200b}', ""), target)
                .or_else(|| self.refusal(src, &value.replace('\u{200b}', " "), target));
        }
        let stripped: Cow<'_, str> = if right_to_left(target) {
            value.replace(is_direction_mark, "").into()
        } else {
            value.into()
        };
        let v = trim(&stripped);
        if v.is_empty() {
            return Some("empty");
        }
        let new = new_lang(target);
        let own = new.is_some_and(|n| self.written_in(src, target, n));
        let same = v == trim(src);
        if own && same {
            return None;
        }
        let (length, source_length) = (utf16_len(v), utf16_len(src));
        if length > source_length * 3 + 200 {
            return Some("too long");
        }
        if source_length > 80 && (length as f64) < source_length as f64 * 0.15 {
            return Some("too short");
        }
        if v.contains("<unk>") || v.contains("```") {
            return Some("model artefact");
        }
        if v.contains('\0') {
            return Some("control characters");
        }
        if v.contains(is_invisible) && !src.contains(is_invisible) {
            return Some(INVISIBLE);
        }
        if new.is_some() && v.contains(is_bidi) && !src.contains(is_bidi) {
            return Some(INVISIBLE);
        }
        if let Some(adds) = self.adds_to_its_source(src, v, Some(target)) {
            return Some(adds);
        }
        if target == Lang::Ja
            && ["LDK", "DK", "ワンルーム"].iter().any(|room| {
                ["ではなく", "じゃなく"]
                    .iter()
                    .any(|not| v.contains(&format!("{room}{not}")))
            })
            && !src.to_ascii_lowercase().contains("ldk")
        {
            return Some("a note its source does not have");
        }
        let chinese = match target {
            Lang::ZhHant => Some(HanTarget::Hant),
            Lang::ZhHans => Some(HanTarget::Hans),
            _ => None,
        };
        if chinese.is_some_and(|t| words::other_chinese(src, v, t)) {
            return Some(SCRIPT);
        }
        if same && self.name_like(v) {
            return None;
        }
        if target == Lang::En && same && self.english_with_vietnamese_names(v) {
            return None;
        }
        if let Some(re) = self.script.get(target.as_str()) {
            let letters = self.letters(v);
            let lowered = to_lower_case(&nfc(src));
            let source_words: Vec<&str> = lowered.split(|c| !self.is_letter(c)).collect();
            let vietnamese = reads_as_vietnamese(src)
                || (source_words
                    .iter()
                    .filter(|w| self.file.vi_unmarked.contains(**w))
                    .count()
                    >= 2
                    && !source_words.iter().any(|w| self.file.en_only.contains(*w)));
            let rest = if vietnamese {
                self.without_copied_codes(src, v)
            } else {
                self.without_copied_codes(src, &self.without_copied_names(src, v))
            };
            let rest = self.letters(&rest);
            let in_script = |c: &char| has(re, c.encode_utf8(&mut [0; 4]));
            if !letters.iter().any(in_script)
                || (letters.len() >= 12
                    && ((!rest.is_empty() && Self::share(re, &rest) < 0.2)
                        || (self.copies_every_word(src, v) && Self::share(re, &letters) < 0.2)))
                || self.copied_everyday_run(src, v) >= 4
            {
                return Some(SCRIPT);
            }
        } else if same {
            return Some(UNTRANSLATED);
        }
        if target == Lang::En && reads_as_vietnamese(v) {
            return Some("still Vietnamese");
        }
        if let Some(n) = new.filter(|&n| new_latin(n)) {
            if !own
                && self.lettersand_digits(v) == self.lettersand_digits(src)
                && !self.name_like(trim(src))
            {
                return Some(UNTRANSLATED);
            }
            if let Some(wrong) = words::wrong_language(src, v, n) {
                return Some(wrong);
            }
        }
        if target == Lang::Vi && self.letters(v).len() > 30 && vietnamese_word_share(v) < 0.1 {
            return Some("not Vietnamese");
        }
        None
    }
}

/// `targetsFor`. Empty when the rules do not load.
pub fn targets_for(text: &str, all_have_vi_twin: bool, is_new: bool) -> Vec<Lang> {
    RULES
        .as_ref()
        .map_or_else(Vec::new, |r| r.targets_for(text, all_have_vi_twin, is_new))
}

/// Why a translation is refused, or `None`. A caller stores [`tidied`], never the value as sent.
pub fn refusal(src: &str, value: Option<&Value>, target: Lang) -> Option<&'static str> {
    let Some(Value::String(value)) = value else {
        return Some("not text");
    };
    match RULES.as_ref() {
        Some(rules) => rules.refusal(src, value, target),
        // Never taken (a test loads the rules); nothing unchecked is written.
        None => Some("not text"),
    }
}

/// `mtJobToken`: off until `MT_JOB_TOKEN` has 32 characters.
pub fn mt_job_token(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    get("MT_JOB_TOKEN").filter(|t| utf16_len(t) >= 32)
}

/// `mtJobAuthorized`. `Bearer` may be left out, as in TypeScript.
pub fn mt_job_authorized(header: Option<&str>, token: &str) -> bool {
    let header = header.unwrap_or("");
    let got = match header.split_at_checked(6) {
        Some((word, rest)) if word.eq_ignore_ascii_case("bearer") && rest.starts_with(is_space) => {
            rest.trim_start_matches(is_space)
        }
        _ => header,
    };
    let sha = |s: &str| digest::digest(&digest::SHA256, s.as_bytes());
    !got.is_empty()
        && Secret::new(&hex(sha(token).as_ref()))
            .is_some_and(|wanted| wanted.is(hex(sha(got).as_ref()).as_bytes()))
}

// ── The job ────────────────────────────────────────────────────────────────────

struct LiveText {
    text: String,
    listing_ids: Vec<String>,
    twin_all: bool,
    is_new: bool,
}

type SourceMap = IndexMap<String, LiveText>;

/// When the read began, and what it found.
type Snapshot = (Instant, Arc<SourceMap>);

/// One read of the listings serves the day's run.
const CACHE: Duration = Duration::from_secs(10 * 60);
/// How old the snapshot must be before a row it does not know makes it read again.
const RELOAD_AFTER: Duration = Duration::from_millis(60_000);
/// Checks that may run at once, off the async threads (decision 28).
const CHECKERS: usize = 2;

#[derive(sqlx::FromRow)]
struct ListingRow {
    id: String,
    title: Option<String>,
    description: Option<String>,
    title_vi: Option<String>,
    description_vi: Option<String>,
    created_at: DbTime,
    seller_id: String,
}

struct Kept {
    hash: String,
    target: Lang,
    value: String,
}

/// Cheap to clone; one for the process, which holds the snapshot.
#[derive(Clone)]
pub struct MtJob {
    db: Db,
    bridge: Bridge,
    scope: EditionScope,
    cached: Arc<Mutex<Option<Snapshot>>>,
    checkers: Arc<Semaphore>,
}

impl MtJob {
    #[must_use]
    pub fn new(db: Db, bridge: Bridge, scope: EditionScope) -> Self {
        Self {
            db,
            bridge,
            scope,
            cached: Arc::default(),
            checkers: Arc::new(Semaphore::new(CHECKERS)),
        }
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Option<Snapshot>> {
        self.cached.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn checked<T: Send + 'static>(
        &self,
        work: impl FnOnce(&'static Rules) -> T + Send + 'static,
    ) -> Result<T, MtError> {
        let rules = RULES.as_ref().ok_or(MtError::Rules)?;
        let place = self
            .checkers
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| MtError::Panicked)?;
        tokio::task::spawn_blocking(move || {
            let _place = place;
            work(rules)
        })
        .await
        .map_err(|_| MtError::Panicked)
    }

    /// `liveSources`: every active listing's title and description, by hash.
    async fn live_sources(&self) -> Result<SourceMap, MtError> {
        let scope = self.scope.scoped_listing(None, true).await?;
        let (only, never) = scope.seller.map_or((None, None), |f| (f.r#in, f.not_in));
        let rows: Vec<ListingRow> = sqlx::query_as(
            r#"SELECT id, title, description, "titleVi" AS title_vi, "descriptionVi" AS description_vi,
                      "createdAt" AS created_at, "sellerId" AS seller_id
               FROM "Listing"
               WHERE verified AND status = 'active'
                 AND ($1::text[] IS NULL OR "sellerId" = ANY($1))
                 AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
               ORDER BY "createdAt" DESC, id"#,
        )
        .bind(only)
        .bind(never)
        .fetch_all(&self.db)
        .await?;
        self.checked(move |rules| {
            let mut map = SourceMap::new();
            for r in rows {
                let is_new = in_every_language(r.created_at.millis() as f64, Some(&r.seller_id));
                for (text, twin) in [(r.title, r.title_vi), (r.description, r.description_vi)] {
                    let Some(text) = text.filter(|t| rules.translatable(t)) else {
                        continue;
                    };
                    let s = map.entry(mt_hash(&text)).or_insert_with(|| LiveText {
                        text,
                        listing_ids: Vec::new(),
                        twin_all: true,
                        is_new: false,
                    });
                    s.listing_ids.push(r.id.clone());
                    s.twin_all &= twin.is_some_and(|t| !trim(&t).is_empty());
                    s.is_new |= is_new;
                }
            }
            map
        })
        .await
    }

    async fn sources(&self) -> Result<Arc<SourceMap>, MtError> {
        let now = Instant::now();
        if let Some((at, map)) = self.cache().as_ref()
            && now.saturating_duration_since(*at) < CACHE
        {
            return Ok(map.clone());
        }
        let map = Arc::new(self.live_sources().await?);
        *self.cache() = Some((now, map.clone()));
        Ok(map)
    }

    /// The (hash, target) pairs not to redo: every row that is not a machine's.
    async fn done_keys(&self) -> Result<HashSet<String>, MtError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT hash, target FROM "Translation" WHERE id !~ '^c[a-z0-9]{24}$' AND id NOT LIKE 'gemma1_%'"#,
        )
        .fetch_all(&self.db)
        .await?;
        Ok(rows.into_iter().map(|(h, t)| format!("{h}|{t}")).collect())
    }

    /// `mtTodo`: every live text with the languages it still needs, newest listings first.
    pub async fn todo(&self) -> Result<MtTodo, MtError> {
        let map = self.sources().await?;
        let done = self.done_keys().await?;
        self.checked(move |rules| {
            let mut sources = Vec::new();
            let mut pairs = 0;
            for (hash, s) in map.iter() {
                let mut targets = rules.targets_for(&s.text, s.twin_all, s.is_new);
                targets.retain(|t| !done.contains(&format!("{hash}|{}", t.as_str())));
                if targets.is_empty() {
                    continue;
                }
                pairs += targets.len();
                sources.push(MtSource {
                    hash: hash.clone(),
                    text: s.text.clone(),
                    targets,
                    listings: s.listing_ids.len(),
                });
            }
            MtTodo {
                sources,
                pairs,
                live: map.len(),
            }
        })
        .await
    }

    /// `mtWrite`: writes the rows that pass, all or none. A row for a text no longer live, or a language it does not need, is refused.
    /// Run to its end even if the caller leaves.
    pub async fn write(&self, rows: &[Value]) -> Result<MtWriteResult, MtError> {
        let job = self.clone();
        let rows = rows.to_vec();
        let db = self.db.clone();
        db.run_to_end(async move { job.write_to_end(rows).await })
            .await
    }

    async fn write_to_end(self, input: Vec<Value>) -> Result<MtWriteResult, MtError> {
        let mut map = self.sources().await?;
        let unknown = input.iter().any(|r| {
            (r.is_object() || r.is_array())
                && !r
                    .get("hash")
                    .and_then(Value::as_str)
                    .is_some_and(|h| map.contains_key(h))
        });
        if unknown {
            let stale = {
                let mut cache = self.cache();
                let stale = cache
                    .as_ref()
                    .is_some_and(|(at, _)| at.elapsed() > RELOAD_AFTER);
                if stale {
                    *cache = None;
                }
                stale
            };
            if stale {
                map = self.sources().await?;
            }
        }

        let checking = map.clone();
        let (mut keep, mut rejected) = self
            .checked(move |rules| check(rules, &checking, &input))
            .await?;

        if !keep.is_empty() {
            let hashes: Vec<String> = keep
                .values()
                .map(|r| r.hash.clone())
                .collect::<indexmap::IndexSet<_>>()
                .into_iter()
                .collect();
            let existing: Vec<(String, String, String)> = sqlx::query_as(
                r#"SELECT id, hash, target FROM "Translation" WHERE hash = ANY($1) ORDER BY id"#,
            )
            .bind(&hashes)
            .fetch_all(&self.db)
            .await?;
            for (id, hash, target) in existing {
                let key = format!("{hash}|{target}");
                if keep.contains_key(&key) && !redone(&id) {
                    keep.shift_remove(&key);
                    rejected.push(Rejected {
                        hash,
                        target,
                        why: "a hand-written translation is kept",
                    });
                }
            }
        }

        let listing_ids: Vec<String> = keep
            .values()
            .filter_map(|r| map.get(&r.hash))
            .flat_map(|s| s.listing_ids.iter().cloned())
            .collect::<indexmap::IndexSet<_>>()
            .into_iter()
            .collect();
        let mut written = 0;
        if !keep.is_empty() {
            written = self
                .save(keep.into_values().collect(), &listing_ids)
                .await?;
            let mut pages = Purge::default();
            for id in &listing_ids {
                pages.listing(id);
            }
            self.bridge.refresh(&self.db, pages).await;
        }
        Ok(MtWriteResult {
            written,
            rejected,
            listing_ids,
        })
    }

    /// The rows and their pages' tombstones in one transaction: a row marked done always has its pages told.
    async fn save(&self, rows: Vec<Kept>, listing_ids: &[String]) -> Result<usize, MtError> {
        let ids: Vec<String> = rows
            .iter()
            .map(|r| mt_row_id(&r.hash, r.target.as_str()))
            .collect();
        let targets: Vec<&'static str> = rows.iter().map(|r| r.target.as_str()).collect();
        let (hashes, values): (Vec<String>, Vec<String>) =
            rows.into_iter().map(|r| (r.hash, r.value)).unzip();
        let tags: Vec<String> = listing_ids
            .iter()
            .flat_map(|id| ["en", "vi"].map(|l| format!("eno:isrtag:_N_T_/{l}/listings/{id}")))
            .collect();
        let written = self
            .db
            .transaction::<_, MtError, _>(move |tx| {
                Box::pin(async move {
                    // The rule of the read above, in the write itself: a hand-written row saved since is kept.
                    let written = sqlx::query(
                        r#"INSERT INTO "Translation" (id, hash, target, value, "createdAt")
                           SELECT u.id, u.hash, u.target, u.value, now()
                           FROM unnest($1::text[], $2::text[], $3::text[], $4::text[]) AS u(id, hash, target, value)
                           ON CONFLICT (hash, target) DO UPDATE SET value = excluded.value, id = excluded.id, "createdAt" = excluded."createdAt"
                           WHERE "Translation".id ~ '^c[a-z0-9]{24}$' OR starts_with("Translation".id, 'gemma1_') OR starts_with("Translation".id, $5)"#,
                    )
                    .bind(ids)
                    .bind(hashes)
                    .bind(targets)
                    .bind(values)
                    .bind(HAIKU_ROW_PREFIX)
                    .execute(&mut **tx)
                    .await?
                    .rows_affected();
                    mark_pages(tx, tags).await?;
                    Ok(written)
                })
            })
            .await?;
        Ok(usize::try_from(written).unwrap_or(usize::MAX))
    }
}

/// The one writer of `next_cache_tag` (decision 40): the tombstones `cache-handler.cjs` reads.
async fn mark_pages(tx: &mut sqlx::PgConnection, tags: Vec<String>) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO next_cache_tag (tag, stamp, expires_at)
           SELECT t, $1::bigint, now() + interval '35 days' FROM unnest($2::text[]) AS t
           ON CONFLICT (tag) DO UPDATE SET stamp = greatest(next_cache_tag.stamp, excluded.stamp),
             expires_at = greatest(next_cache_tag.expires_at, excluded.expires_at)"#,
    )
    .bind(DbTime::now().millis())
    .bind(tags)
    .execute(tx)
    .await?;
    Ok(())
}

/// May the job write over the row with this id: a machine's, or its own.
fn redone(id: &str) -> bool {
    let cuid = id.len() == 25
        && id.starts_with('c')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    cuid || id.starts_with("gemma1_") || id.starts_with(HAIKU_ROW_PREFIX)
}

/// The rows of a batch that pass every check that needs no database, and those that do not.
fn check(
    rules: &Rules,
    map: &SourceMap,
    input: &[Value],
) -> (IndexMap<String, Kept>, Vec<Rejected>) {
    let mut rejected = Vec::new();
    let mut keep: IndexMap<String, Kept> = IndexMap::new();
    for raw in input {
        let text = |name: &str| raw.get(name).and_then(Value::as_str).unwrap_or("");
        let (hash, target) = (text("hash"), text("target"));
        let well_formed =
            hash.len() == 40 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let Some(s) = well_formed.then(|| map.get(hash)).flatten() else {
            rejected.push(Rejected {
                hash: utf16_slice(hash, 0, Some(40)),
                target: utf16_slice(target, 0, Some(8)),
                why: "not a live listing text",
            });
            continue;
        };
        let needed = Lang::from_code(target).filter(|l| {
            l.as_str() == target && rules.targets_for(&s.text, s.twin_all, s.is_new).contains(l)
        });
        let Some(lang) = needed else {
            rejected.push(Rejected {
                hash: hash.to_owned(),
                target: utf16_slice(target, 0, Some(8)),
                why: "not a language this text needs",
            });
            continue;
        };
        let why = match raw.get("value") {
            Some(Value::String(value)) => match rules.refusal(&s.text, value, lang) {
                Some(why) => why,
                None => {
                    let value = trim(&tidied(value, lang)).to_owned();
                    keep.insert(
                        format!("{hash}|{target}"),
                        Kept {
                            hash: hash.to_owned(),
                            target: lang,
                            value,
                        },
                    );
                    continue;
                }
            },
            _ => "not text",
        };
        rejected.push(Rejected {
            hash: hash.to_owned(),
            target: target.to_owned(),
            why,
        });
    }
    (keep, rejected)
}
