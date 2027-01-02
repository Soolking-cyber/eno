//! `src/lib/concierge/understand.ts`: one sentence, the view it asks for. Plain rules, no AI, no database, no clock.
//!
//! The words are `rust/contract/concierge-understand.json`, the TypeScript's own tables; the patterns are the TypeScript's sources.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex, PoisonError},
};

use eno_base::{
    district_query::{districts, infer_district_from_query},
    explorer_url::{ExplorerSort, ExplorerUrlState, read_explorer_url},
    i18n_langs::Language,
    lang_pinned::{VI_PILOT, localized_href},
    lang_variant::variant_of_language,
    query_parse::{QueryFacetKind, parse_query},
    search_synonyms::{IntentType, split_intent_words, synonym_groups},
    taxonomy::{CATEGORY_BY_SLUG, LISTING_TYPES, facets_for, subcategories_for},
    vn_areas::VN_PROVINCES,
    vnd::{MoneyLocale, format_money_full},
};
use indexmap::IndexMap;
use js_compat::{
    number,
    text::{nfc, nfd, to_lower_case, trim, utf16_len, utf16_truncate},
    url::{Query, stringify_query},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    actions::{ResolvedAction, resolve_action},
    categories::is_concierge_category,
    guards::edition_banned,
    jsre::{Re, group, matched, part},
    types::{ConciergeAction, PageState},
};

/// The longest sentence read, in UTF-16 units.
pub const SENTENCE_MAX: usize = 200;

/// A piece of what was searched, for `tr(en, vi)` on the reader's side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Said {
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchView {
    pub href: String,
    pub said: Vec<Said>,
}

/// What the rules read, before it is an address. The filters keep the order they were set in: the address is written in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reading {
    pub category: String,
    pub subcategory: String,
    pub filters: IndexMap<String, String>,
    pub words: String,
}

impl Reading {
    pub(crate) fn filter(&self, key: &str) -> Option<&str> {
        self.filters
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }
}

/// The site's own strings in the reader's language, English → theirs.
pub type Names = HashMap<String, String>;

// ── tables ──────────────────────────────────────────────────────────────────

type Shelf = (String, Option<String>);

#[derive(Deserialize)]
struct RawClue {
    rank: u8,
    words: String,
    to: Vec<String>,
    buy: Option<Vec<String>>,
    #[serde(default)]
    stays: bool,
    set: Option<IndexMap<String, String>>,
}

/// Words that name an aisle. `a|b`; plain = it names the whole aisle and leaves the search; `+` after it = narrower than the
/// aisle, so it stays a search word too; `x>y` = y stays.
#[derive(Clone, Debug)]
pub(crate) struct Clue {
    rank: u8,
    words: String,
    to: Shelf,
    buy: Option<Shelf>,
    stays: bool,
    set: Option<IndexMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    en_number: Vec<(String, f64)>,
    vi_number: Vec<(String, f64)>,
    clues: Vec<RawClue>,
    job_aisles: Vec<(String, String)>,
    not_a_clue: Vec<String>,
    rent: Vec<String>,
    buy: Vec<String>,
    cheap: Vec<String>,
    newest: Vec<String>,
    dearest: Vec<String>,
    free: Vec<String>,
    asking: HashSet<String>,
    asking_at_ends: HashSet<String>,
    also_vietnamese: HashSet<String>,
    city_names: Vec<(String, String)>,
    named_aisles: Vec<Vec<String>>,
    rented: IndexMap<String, String>,
}

fn shelf_of(parts: &[String]) -> Shelf {
    (
        parts.first().cloned().unwrap_or_default(),
        parts.get(1).cloned(),
    )
}

struct Tables {
    f: File,
    clues: Vec<Clue>,
    /// Russian words, to the English one of their synonym group.
    cyrillic: HashMap<String, String>,
}

impl Tables {
    fn number(&self, word: &str) -> Option<f64> {
        let in_ = |list: &[(String, f64)]| list.iter().find(|(k, _)| k == word).map(|(_, v)| *v);
        in_(&self.f.en_number).or_else(|| in_(&self.f.vi_number))
    }

    /// `RENT`, `BUY` … as `&str`s.
    fn list(list: &[String]) -> Vec<&str> {
        list.iter().map(String::as_str).collect()
    }
}

#[derive(Deserialize)]
struct SynonymFile {
    groups: Vec<SynonymGroup>,
}

#[derive(Deserialize)]
struct SynonymGroup {
    #[serde(rename = "alsoTyped", default)]
    also_typed: Vec<String>,
    city: Option<serde_json::Value>,
}

static CYRILLIC_LETTER: LazyLock<Re> = LazyLock::new(|| Re::new("[а-я]"));

fn cyrillic_words(f: &File) -> HashMap<String, String> {
    let file: SynonymFile =
        serde_json::from_str(include_str!("../../../contract/search-synonyms.json"))
            .unwrap_or(SynonymFile { groups: Vec::new() });
    let mut out = HashMap::new();
    for (i, g) in file.groups.iter().enumerate() {
        let Some(terms) = synonym_groups().get(i) else {
            continue;
        };
        for w in g.also_typed.iter().filter(|w| CYRILLIC_LETTER.test(w)) {
            let first = terms.first();
            let to = if g.city.is_some() {
                let named = terms
                    .iter()
                    .find(|t| f.city_names.iter().any(|(_, n)| n == *t));
                named.or(first)
            } else {
                first
            };
            if let Some(to) = to {
                out.insert(w.clone(), to.clone());
            }
        }
    }
    out
}

static TABLES: LazyLock<Option<Tables>> = LazyLock::new(|| {
    let f: File = serde_json::from_str(include_str!("../../../contract/concierge-understand.json"))
        .inspect_err(|error| tracing::error!(%error, "concierge-understand.json"))
        .ok()?;
    let clues = f
        .clues
        .iter()
        .map(|c| Clue {
            rank: c.rank,
            words: c.words.clone(),
            to: shelf_of(&c.to),
            buy: c.buy.as_deref().map(shelf_of),
            stays: c.stays,
            set: c.set.clone(),
        })
        .collect();
    let cyrillic = cyrillic_words(&f);
    Some(Tables { f, clues, cyrillic })
});

// ── words ───────────────────────────────────────────────────────────────────

/// Scripts written without spaces: a name is found anywhere in them.
static UNSPACED: LazyLock<Re> = LazyLock::new(|| {
    Re::new(
        r"[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\p{Script=Thai}\p{Script=Khmer}\p{Script=Lao}\p{Script=Myanmar}]",
    )
});

fn plain(s: &str) -> String {
    nfd(s)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            c => c,
        })
        .collect()
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Past this the compiled patterns are thrown away.
const PATTERNS_MAX: usize = 5_000;
static PATTERNS: LazyLock<Mutex<HashMap<String, std::sync::Arc<Re>>>> =
    LazyLock::new(Default::default);

fn ends_in_three_letters(s: &str) -> bool {
    let tail: Vec<char> = s.chars().rev().take(3).collect();
    tail.len() == 3 && tail.iter().all(char::is_ascii_lowercase)
}

/// `phrase` as whole words; an English one takes its plural too. Group 1 is the edge before it.
fn pattern(phrase: &str) -> std::sync::Arc<Re> {
    let mut patterns = PATTERNS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(p) = patterns.get(phrase) {
        return p.clone();
    }
    let body = escape(phrase).replace(' ', r"\s+");
    let plural = if ends_in_three_letters(phrase) {
        "(?:e?s)?"
    } else {
        ""
    };
    let source = if UNSPACED.test(phrase) {
        format!("(){body}")
    } else {
        format!(r"(^|§E§){body}{plural}(?![\p{{L}}\p{{M}}])")
    };
    let p = std::sync::Arc::new(Re::new(&source));
    if patterns.len() > PATTERNS_MAX {
        patterns.clear();
    }
    patterns.insert(phrase.to_owned(), p.clone());
    p
}

/// Byte offsets.
#[derive(Clone, Copy, Debug)]
struct Span {
    from: usize,
    to: usize,
}

/// Where `text` says `phrase`. A Vietnamese phrase of two words or more is also found without its marks, in a text that has none.
fn find(text: &str, phrase: &str) -> Option<Span> {
    let mut m = pattern(phrase).exec(text);
    if m.is_none() && phrase.contains(' ') {
        let bare = plain(phrase);
        if bare != phrase && plain(text) == text {
            m = pattern(&bare).exec(text);
        }
    }
    let m = m?;
    Some(Span {
        from: m.group(1).map_or(m.range.start, |g| g.end),
        to: m.range.end,
    })
}

/// `s.replace(/\s+/g, ' ').trim()`.
pub(crate) fn one_space(s: &str) -> String {
    static SPACES: LazyLock<Re> = LazyLock::new(|| Re::new(r"\s+"));
    trim(&SPACES.blank(s, " ")).to_owned()
}

fn without(text: &str, span: Span, instead: &str) -> String {
    one_space(&format!(
        "{} {instead} {}",
        part(text, 0..span.from),
        part(text, span.to..text.len())
    ))
}

// ── numbers said aloud ──────────────────────────────────────────────────────

pub(crate) fn say_number(words: &str) -> Option<f64> {
    static BREAKS: LazyLock<Re> = LazyLock::new(|| Re::new(r"[\s-]+"));
    let t = TABLES.as_ref()?;
    let mut total = 0.0_f64;
    let lower = nfc(&to_lower_case(words));
    let spaced = BREAKS.blank(&lower, " ");
    let said: Vec<&str> = spaced.split(' ').filter(|w| !w.is_empty()).collect();
    for &w in &said {
        if w == "and" || (w == "a" && said.len() > 1) {
            continue;
        }
        if w == "hundred" || w == "trăm" {
            total = if total == 0.0 { 1.0 } else { total } * 100.0;
        } else if w == "mười" || (w == "chục" && total % 10.0 == 0.0) {
            total += 10.0;
        } else if w == "mươi" || w == "chục" {
            total = total - (total % 10.0) + (total % 10.0) * 10.0;
        } else {
            total += t.number(w).unwrap_or(0.0);
        }
    }
    (total != 0.0).then_some(total)
}

/// `Number(s)` of a run of digits, else a NaN.
fn as_number(s: &str) -> f64 {
    number::from_text(s)
}

/// `+n.toFixed(d)`, written back as JavaScript writes a number.
fn fixed(n: f64, digits: u8) -> String {
    number::to_string(number::from_text(&number::to_fixed(n, digits)))
}

struct Spoken {
    amount: Re,
    district: Re,
    half: Re,
    tenths: Re,
    tens: Re,
    and_a_half: Re,
    thousands: Re,
    billions: Re,
}

static SPOKEN: LazyLock<Spoken> = LazyLock::new(|| {
    let (en, vi): (Vec<&str>, Vec<&str>) = TABLES.as_ref().map_or_else(Default::default, |t| {
        (
            t.f.en_number.iter().map(|(k, _)| k.as_str()).collect(),
            t.f.vi_number.iter().map(|(k, _)| k.as_str()).collect(),
        )
    });
    let en_run = format!("(?:{}|hundred)", en.join("|"));
    let vi_run = format!("(?:{}|mười|mươi|chục|trăm)", vi.join("|"));
    let vi_names = vi.join("|");
    let en_one_to_twelve = en
        .iter()
        .skip(1)
        .take(12)
        .copied()
        .collect::<Vec<_>>()
        .join("|");
    Spoken {
        amount: Re::new(&format!(
            r"(^|§E§)({en_run}(?:(?:\s+and)?[\s-]+{en_run})*|{vi_run}(?:\s+{vi_run})*)(?=\s+(?:million|billion|thousand|bed|triệu|tỷ|tỉ|nghìn|ngàn|chục|dollars?|usd|đô|phòng ngủ))"
        )),
        district: Re::new(&format!(
            r"(^|§E§)(quận|district)\s+(mười một|mười hai|mười|nhất|{vi_names}|{en_one_to_twelve})(?![\p{{L}}\p{{M}}])"
        )),
        half: Re::new(&format!(
            r"(^|§E§)(?:(?:(\d+|{en_run}) and )?(?:a )?half (?:a )?)(million|billion)"
        )),
        tenths: Re::new(&format!(
            r"(?<![\d.,])(\d+)\s*(triệu|trieu|tr|tỷ|tỉ|ty)(?:(\d{{1,3}})(?![\p{{L}}\p{{N}}])|\s+(\d{{1,3}}|{vi_names})(?=\s*(?:$|[,;/]|(?:một |mỗi |1 )?tháng|trở|đổ|quận|ở |tại )))"
        )),
        tens: Re::new(r"(\d+)\s*chục"),
        and_a_half: Re::new(r"(\d+)\s+(triệu|tỷ|tỉ)\s+rưỡi"),
        thousands: Re::new(
            r"(\d+)\s*(millions?|triệu|trieu|tr)\s+(?:and\s+)?(\d{1,3})\s*(?:thousand|nghìn|nghin|ngàn|ngan|k)(?![\p{L}\p{M}\p{N}])",
        ),
        billions: Re::new(r"^t[ỷỉy]$"),
    }
});

/// "mười lăm triệu" → "15 triệu", "two bedrooms" → "2 bedrooms", "quận bảy" → "quận 7".
pub(crate) fn digits(s: &str) -> String {
    let p = &*SPOKEN;
    let s = p.half.replace_all(s, |m, s| {
        let n = group(m, s, 2);
        let v = if n.is_empty() {
            Some(0.0)
        } else {
            let v = as_number(n);
            if v != 0.0 && !v.is_nan() {
                Some(v)
            } else {
                say_number(n)
            }
        };
        match v {
            None => part(s, m.range.clone()).to_owned(),
            Some(v) => format!(
                "{}{} {}",
                group(m, s, 1),
                number::to_string(v + 0.5),
                group(m, s, 3)
            ),
        }
    });
    let s = p.district.replace_all(&s, |m, s| {
        let n = group(m, s, 3);
        let v = if to_lower_case(n) == "nhất" {
            Some(1.0)
        } else {
            say_number(n)
        };
        match v {
            Some(v) => format!(
                "{}{} {}",
                group(m, s, 1),
                group(m, s, 2),
                number::to_string(v)
            ),
            None => part(s, m.range.clone()).to_owned(),
        }
    });
    let s = p
        .amount
        .replace_all(&s, |m, s| match say_number(group(m, s, 2)) {
            Some(v) => format!("{}{}", group(m, s, 1), number::to_string(v)),
            None => part(s, m.range.clone()).to_owned(),
        });
    let s = p
        .tens
        .replace_all(&s, |m, s| format!("{}0", group(m, s, 1)));
    let s = p.and_a_half.replace_all(&s, |m, s| {
        format!("{}.5 {}", group(m, s, 1), group(m, s, 2))
    });
    // "2 million 500 thousand", "2 triệu 500 nghìn".
    let s = p.thousands.replace_all(&s, |m, s| {
        let v = as_number(group(m, s, 1)) + as_number(group(m, s, 3)) / 1000.0;
        format!("{} {}", fixed(v, 3), group(m, s, 2))
    });
    // "5tr5", "3 triệu 5", "2 tỷ 500": what follows the unit is its tenths.
    p.tenths.replace_all(&s, |m, s| {
        let f = matched(m, s, 3)
            .or_else(|| matched(m, s, 4))
            .unwrap_or_default();
        let lower = to_lower_case(f);
        let tenth = TABLES
            .as_ref()
            .and_then(|t| t.f.vi_number.iter().find(|(k, _)| *k == lower))
            .map_or_else(|| f.to_owned(), |(_, v)| number::to_string(*v));
        let unit = if p.billions.test(group(m, s, 2)) {
            "tỷ"
        } else {
            "triệu"
        };
        format!("{}.{tenth} {unit}", group(m, s, 1))
    })
}

// ── price ───────────────────────────────────────────────────────────────────

const UNIT: &str =
    "(?:triệu|trieu|tr|millions?|mil|tỷ|tỉ|ty|billions?|nghìn|nghin|ngàn|ngan|thousand|k)";
const NUM: &str = r"\d+(?:[.,]\d+)*";

fn amount_source() -> String {
    format!(r"{NUM}\s*{UNIT}(?![\p{{L}}\p{{M}}\p{{N}}])")
}

struct Priced {
    dollars: Re,
    mil: Re,
    ti: Re,
    thousand: Re,
    about: Re,
    plain_number: Re,
    after_it: Re,
    more: Re,
    bounds: [(Re, &'static str); 2],
    next_amount: Re,
    has_from: Re,
    range: Re,
    open_from: Re,
    beside: Re,
}

static PRICED: LazyLock<Priced> = LazyLock::new(|| {
    let amount = amount_source();
    let at = |body: &str| Re::new(&format!("(^|§E§)(?:{body})"));
    Priced {
        dollars: Re::new(r"\bdollars?\b"),
        mil: Re::new(r"(\d)\s*mil(?![\p{L}\p{M}])"),
        ti: Re::new(r"tỉ(?![\p{L}\p{M}])"),
        thousand: Re::new("thousand"),
        about: Re::new(&format!(
            r"(^|§E§)(?:around|about|approximately|roughly|khoảng|khoang|tầm|cỡ|chừng)\s+({NUM})\s*({UNIT})(?![\p{{L}}\p{{M}}\p{{N}}])"
        )),
        plain_number: Re::new(r"^\d+(?:[.,]\d{1,2})?$"),
        after_it: Re::new(&format!(
            r"({amount})\s+(or less|or under|or below|max|maximum|trở xuống|tro xuong|đổ lại|do lai|or more|or above|trở lên|tro len)(?![\p{{L}}\p{{M}}])"
        )),
        more: Re::new("more|above|lên|len"),
        bounds: [
            (
                at(
                    r"(?:nothing|no|not|never) (?:over|above|more than)|không (?:trên|hơn|vượt(?: quá)?)|khong (?:tren|hon)|less than|cheaper than|up to|at most|maximum(?: of)?|within|(?:my |the )?budget(?: is| of)?(?: about| around)?|tối đa|toi da|không quá|khong qua|rẻ hơn|re hon|thấp hơn|ngân sách|(?:giá )?dưới",
                ),
                "under ",
            ),
            (
                at(
                    "more than|at least|minimum(?: of)?|starting (?:at|from)|tối thiểu|toi thieu|ít nhất|it nhat|cao hơn|(?:giá )?trên",
                ),
                "over ",
            ),
        ],
        next_amount: Re::new(&format!(r"^\s*{amount}")),
        has_from: Re::new(r"(^|\s)(?:from|between|từ)\s+\d"),
        range: Re::new(&format!(
            r"(^|[^\p{{L}}\p{{M}}\p{{N}}.,])(?!(?:from|between|từ|tu)\s)({NUM}\s*{UNIT}?\s*(?:to|-|–|đến|tới)\s*{amount})"
        )),
        open_from: Re::new(&format!(
            r"(^|\s)(?:from|từ)\s+({amount})(?!\s*(?:to|and|-|–|đến|tới)\s*\d)"
        )),
        beside: Re::new(
            r"(^|\s)(?:giá|gia|price[ds]?|(?:a|per|each|mỗi|một|\/)\s*(?:month|tháng|day|ngày|hour|giờ)|monthly|hàng tháng)(?=\s|$)",
        ),
    }
});

struct Price {
    text: String,
    min: Option<f64>,
    max: Option<f64>,
}

fn price(text: &str) -> Price {
    let p = &*PRICED;
    let t = p.dollars.blank(text, "usd");
    let t = p
        .mil
        .replace_all(&t, |m, s| format!("{} million", group(m, s, 1)));
    let t = p.ti.blank(&t, "tỷ");
    let t = p.thousand.blank(&t, "nghìn");
    // "around 8 million": a fifth either side. Without the `g` flag.
    let t = p.about.replace_one(&t, |m, s| {
        let (edge, n, unit) = (group(m, s, 1), group(m, s, 2), group(m, s, 3));
        let v = as_number(&n.replacen(',', ".", 1));
        if v > 0.0 && p.plain_number.test(n) {
            format!(
                "{edge}from {} {unit} to {} {unit}",
                fixed(v * 0.8, 2),
                fixed(v * 1.2, 2)
            )
        } else {
            part(s, m.range.clone()).to_owned()
        }
    });
    let mut t = p.after_it.replace_all(&t, |m, s| {
        let how = if p.more.test(group(m, s, 2)) {
            "over"
        } else {
            "under"
        };
        format!("{how} {}", group(m, s, 1))
    });
    for (bound, word) in &p.bounds {
        t = bound.replace_all(&t, |m, s| {
            let after = part(s, m.range.end..s.len());
            if p.next_amount.test(after) {
                format!("{}{word}", group(m, s, 1))
            } else {
                part(s, m.range.clone()).to_owned()
            }
        });
    }
    if !p.has_from.test(&t) {
        t = p.range.replace_one(&t, |m, s| {
            format!("{}from {}", group(m, s, 1), group(m, s, 2))
        });
    }
    // "from 5 million" with no other end.
    let t = p.open_from.replace_all(&t, |m, s| {
        format!("{}over {}", group(m, s, 1), group(m, s, 2))
    });
    // "iphone 13 pro max 10 million": `max` there is the phone's.
    if let Some((text, min, max)) = eno_agents::agent_search_intent::read_price_of(&t) {
        return Price {
            text: p.beside.blank(&text, " "),
            min,
            max,
        };
    }
    // A bare amount is a budget.
    let bare = parse_query(&t, 2026);
    let Some(budget) = bare
        .facets
        .iter()
        .find(|f| f.kind == QueryFacetKind::PriceMax)
    else {
        return Price {
            text: text.to_owned(),
            min: None,
            max: None,
        };
    };
    let rest = match t.find(&budget.source) {
        Some(at) => format!(
            "{} {}",
            part(&t, 0..at),
            part(&t, at + budget.source.len()..t.len())
        ),
        None => bare.text.clone(),
    };
    Price {
        text: p.beside.blank(&rest, " "),
        min: None,
        max: Some(budget.value),
    }
}

// ── what is wanted ──────────────────────────────────────────────────────────

static DESCRIBES: LazyLock<Re> =
    LazyLock::new(|| Re::new(r"(?:^|\s)(?:with|near|close to|next to|for my|for a|có|kèm|gần)\s"));

struct Words {
    service: Re,
    quotes: Re,
    others: Re,
    edges: Re,
    of_a_place: Re,
    front: Re,
    back: Re,
}

static WORDS: LazyLock<Words> = LazyLock::new(|| Words {
    service: Re::new(r"(^|\s)(?:dịch vụ|dich vu)(?=\s|$)"),
    quotes: Re::new("['’]"),
    others: Re::new(r"[^\p{L}\p{M}\p{N}.+-]+"),
    edges: Re::new(r"^[.+-]+|[.-]+$"),
    of_a_place: Re::new(
        r"\b(?:hoi|nghe|long|tan|binh|di|thuan) an\b|\ban (?:phu|khanh|giang|dong|hoi|thoi|binh|nhon|lac)\b|\bcan (?:tho|gio|giuoc|ho)\b",
    ),
    front: Re::new(
        "^(?:đồ (?:ăn|chơi|bơi|uống|lót|điện|cổ)|món ăn|hàng hiệu|người mẫu|không (?:chung|dây|dầu))$",
    ),
    back: Re::new("^(?:tiếng anh|trẻ em|trẻ con|nhà hàng|cửa hàng|bán hàng|giao hàng|bàn là)$"),
});

/// `/…/i` without the `u` flag folds no more than these words need.
pub(crate) fn search_words(text: &str) -> String {
    let Some(t) = TABLES.as_ref() else {
        return String::new();
    };
    let p = &*WORDS;
    let vietnamese = plain(text) != text || p.of_a_place.test(text);
    let s = p.service.keep_first(&nfc(text), " ");
    let s = p.quotes.blank(&s, "");
    let s = p.others.blank(&s, " ");
    let mut all: Vec<String> = s
        .split(' ')
        .map(|w| p.edges.blank(w, ""))
        .filter(|w| {
            if w.is_empty() {
                return false;
            }
            let lower = to_lower_case(w);
            !t.f.asking.contains(&lower) || (vietnamese && t.f.also_vietnamese.contains(&lower))
        })
        .collect();
    let at_end = |w: &str| t.f.asking_at_ends.contains(&to_lower_case(w));
    let mut start = 0;
    while start < all.len() && at_end(&all[start]) {
        let two = all[start..all.len().min(start + 2)].join(" ");
        if p.front.test(&two) {
            break;
        }
        start += 1;
    }
    all.drain(..start);
    while all.last().is_some_and(|w| at_end(w)) {
        let two = all[all.len().saturating_sub(2)..].join(" ");
        if p.back.test(&two) {
            break;
        }
        all.pop();
    }
    let mut out = String::new();
    for w in &all {
        let next = format!("{out} {w}");
        if utf16_len(&next) > 60 {
            break;
        }
        out = trim(&next).to_owned();
    }
    out
}

// ── places ──────────────────────────────────────────────────────────────────

struct Places {
    heard: [(Re, &'static str); 4],
    anywhere_in: Re,
    the_city_of: Re,
    before_place: Re,
    short_district: Re,
}

static PLACES: LazyLock<Places> = LazyLock::new(|| Places {
    heard: [
        (
            Re::new(
                r"(^|[^\p{L}])h[oôồ]w?[\s-]?(?:ch|sh|t)[iíe]{1,2}[\s-]?m[iíe]{1,2}n[ghk]?(?:[\s-]?(?:city|sity|ct))?(?![\p{L}\p{M}])",
            ),
            "ho chi minh city",
        ),
        (
            Re::new(
                r"(^|[^\p{L}])(?:sa[iy]g[ou]+ng?|s[iy]gon|sai gong)(?:[\s-]city)?(?![\p{L}\p{M}])",
            ),
            "saigon",
        ),
        (
            Re::new(r"(^|[^\p{L}])ha[\s-]?no[iy](?:[\s-]city)?(?![\p{L}\p{M}])"),
            "hanoi",
        ),
        (
            Re::new(r"(^|[^\p{L}])d[ae][\s-]?nang(?:[\s-]city)?(?![\p{L}\p{M}])"),
            "danang",
        ),
    ],
    anywhere_in: Re::new(
        r"(^|\s)(?:(?:anywhere|somewhere|everywhere|all over|inside)(?: (?:in|of|the))*|(?:in |of )?(?:the )?(?:whole|entire)(?: of)?)(?=\s+(?:in\s+)?(?:ho chi minh city|saigon|hanoi|danang)(?![\p{L}\p{M}]))",
    ),
    the_city_of: Re::new(
        r"(^|\s)(?:thành phố|thanh pho|tp\.?)\s+(?=(?:ho chi minh city|saigon|hanoi|danang)(?![\p{L}\p{M}]))",
    ),
    before_place: Re::new(r"(?:^|\s)(?:in|at|near|around|ở|tại|gần|khu vực|tỉnh|thành phố|tp)\s*$"),
    short_district: Re::new(
        r"(^|\s)(in|at|near|around|ở|o|tại|gần)\s+[dq]\.?\s?(\d{1,2})(?![\p{L}\p{N}])",
    ),
});

/// A city as a speech reader spells it, said back to the names the rules know.
fn heard(s: &str) -> String {
    let p = &*PLACES;
    let mut t = s.to_owned();
    for (re, name) in &p.heard {
        t = re.keep_first(&t, name);
    }
    let t = p.anywhere_in.keep_first(&t, "in");
    p.the_city_of.keep_first(&t, "")
}

fn city(t: &Tables, text: &str) -> Option<(String, String)> {
    let p = &*PLACES;
    for (code, name) in &t.f.city_names {
        if let Some(span) = find(text, name) {
            let rest = without(text, span, "");
            return Some((code.clone(), p.before_place.blank(&rest, "")));
        }
    }
    // Without its marks a province is also everyday words: only right after "in", "ở".
    for province in VN_PROVINCES.iter() {
        if let Some(span) = find(text, &to_lower_case(province.name_en))
            && p.before_place.test(part(text, 0..span.from))
        {
            return Some((province.code.to_owned(), without(text, span, "")));
        }
    }
    None
}

// ── other languages: the names the site already has ─────────────────────────

fn shelf_name(category: &str, sub: Option<&str>) -> Option<&'static str> {
    match sub {
        Some(sub) => subcategories_for(category)
            .iter()
            .find(|s| s.slug == sub)
            .map(|s| s.name.as_str()),
        None => CATEGORY_BY_SLUG.get(category).map(|c| c.name.as_str()),
    }
}

/// The English names whose translations [`read`] looks for.
#[must_use]
pub fn named_strings() -> Vec<String> {
    let Some(t) = TABLES.as_ref() else {
        return Vec::new();
    };
    t.f.named_aisles
        .iter()
        .filter_map(|to| {
            let (category, sub) = shelf_of(to);
            shelf_name(&category, sub.as_deref()).map(str::to_owned)
        })
        .collect()
}

fn clues_of(t: &Tables, names: &Names) -> Vec<Clue> {
    t.f.named_aisles
        .iter()
        .filter_map(|to| {
            let (category, sub) = shelf_of(to);
            let word = to_lower_case(names.get(shelf_name(&category, sub.as_deref())?)?);
            if word.chars().count() < 2 || word.contains('|') {
                return None;
            }
            let rented = sub
                .as_deref()
                .filter(|_| category == "vehicles")
                .and_then(|s| t.f.rented.get(s));
            let rank = if category == "services" || category == "jobs" {
                1
            } else if category == "rentals" || rented.is_some() {
                2
            } else {
                3
            };
            Some(Clue {
                rank,
                words: word,
                to: match rented {
                    Some(r) => ("rentals".to_owned(), Some(r.clone())),
                    None => (category.clone(), sub.clone()),
                },
                buy: rented.map(|_| (category.clone(), sub.clone())),
                stays: false,
                set: None,
            })
        })
        .collect()
}

/// Russian words → the synonym group's English one, which the clues know.
fn from_cyrillic(t: &Tables, s: &str) -> String {
    static RUN: LazyLock<Re> = LazyLock::new(|| Re::new(r"[а-яё]+(?:\s+[а-яё]+)?"));
    static ONE: LazyLock<Re> = LazyLock::new(|| Re::new("[а-яё]+"));
    let of = |w: &str| t.cyrillic.get(&to_lower_case(w)).cloned();
    RUN.replace_all(s, |m, s| {
        let run = part(s, m.range.clone());
        of(run).unwrap_or_else(|| {
            ONE.replace_all(run, |m, s| {
                let w = part(s, m.range.clone());
                of(w).unwrap_or_else(|| w.to_owned())
            })
        })
    })
}

// ── reading ─────────────────────────────────────────────────────────────────

/// The text with `NOT_A_CLUE`'s phrases blanked, byte for byte, so that a place in one is the same place in the other.
fn masked(t: &Tables, text: &str) -> String {
    let mut text = text.to_owned();
    for phrase in &t.f.not_a_clue {
        while let Some(s) = find(&text, phrase) {
            if s.to <= s.from {
                break;
            }
            let blank = "_".repeat(s.to - s.from);
            text.replace_range(s.from..s.to, &blank);
        }
    }
    text
}

struct Hit<'a> {
    span: Span,
    /// UTF-16 units.
    long: usize,
    clue: &'a Clue,
    leave: String,
}

/// The clue that names what is wanted: the lowest rank, then the longest; a longer phrase around a clue beats it.
fn best_clue<'a>(t: &Tables, text: &str, clues: impl Iterator<Item = &'a Clue>) -> Option<Hit<'a>> {
    let seen = masked(t, text);
    let mut best: Option<Hit<'a>> = None;
    for clue in clues {
        for entry in clue.words.split('|') {
            let mut halves = entry.split('>');
            let phrase = halves.next().unwrap_or_default();
            let rest = halves.next();
            let keep = phrase.strip_suffix('+');
            let Some(span) = find(&seen, keep.unwrap_or(phrase)) else {
                continue;
            };
            let said = part(text, span.from..span.to);
            let leave = rest.map_or_else(
                || {
                    if keep.is_some() {
                        said.to_owned()
                    } else {
                        String::new()
                    }
                },
                str::to_owned,
            );
            let hit = Hit {
                span,
                long: utf16_len(said),
                clue,
                leave,
            };
            let better = match &best {
                None => true,
                Some(best) => {
                    let (long, was) = (hit.long, best.long);
                    let around =
                        span.from <= best.span.from && span.to >= best.span.to && long > was;
                    let inside =
                        best.span.from <= span.from && best.span.to >= span.to && was > long;
                    around
                        || (!inside
                            && (clue.rank < best.clue.rank
                                || (clue.rank == best.clue.rank && long > was)))
                }
            };
            if better {
                best = Some(hit);
            }
        }
    }
    best
}

fn take_any(text: String, phrases: &[&str]) -> (String, bool) {
    let mut text = text;
    let mut took = false;
    for p in phrases {
        while let Some(s) = find(&text, p) {
            let next = without(&text, s, "");
            took = true;
            if next == text {
                break;
            }
            text = next;
        }
    }
    (text, took)
}

/// Under this a home is rented by the month, over it bought.
const BUYING_FROM: f64 = 300_000_000.0;

struct Refused {
    bedrooms: Re,
    not_so: Re,
    not_wanted: Re,
    clause_end: Re,
    next_thing: Re,
    no_districts: Re,
    may_lack: Re,
    no_homes_there: Re,
    the_home: Re,
    its_thing: Re,
    deposit: Re,
    some_bedrooms: Re,
    delivered: Re,
    left_over: Re,
    budgets: Re,
    ends_no: Re,
    spaces: Re,
    leading: Re,
}

static REFUSED: LazyLock<Refused> = LazyLock::new(|| {
    let next_price = format!(
        r"\s\d+(?:[.,]\d+)*\s*{UNIT}(?![\p{{L}}\p{{M}}])|\s(?:(?:for|at|and) )?(?:under|below|over|up to|less than|cheaper than|more than|max|for|from|between|about|around|dưới|duoi|trên|từ|tầm|khoảng|tối đa|không quá|giá)\s+[$€]?\d"
    );
    Refused {
        bedrooms: Re::new(
            r"(^|[^\p{L}\p{N}.])([1-6])\s*-?\s*(?:bed ?rooms?|beds?|br|bdr|pn|phòng ngủ|phong ngu)(?![\p{L}\p{N}])",
        ),
        not_so: Re::new(
            r"(^|§E§)(?:(?:not|non|semi|partly|partially|part)[\s-]*(?:too |so |very |fully )?(?:furnished|native(?: speakers?)?|cheap|expensive|new|used)|(?:không|chưa)(?: có| cần| quá)? (?:nội thất|rẻ|đắt|mới|bản ngữ))(?![\p{L}\p{M}])",
        ),
        not_wanted: Re::new(
            r"(^|§E§)((?:but )?(?:(?:i |we )?(?:don'?t|do not|does not|doesn'?t) (?:want|need|like)|not(?! (?:more|less|over|under|above|below|sure|only|far|too)(?![\p{L}]))|no(?= [\p{L}])(?! (?:more|less)(?![\p{L}]))|without|except(?: for)?|excluding|other than|instead of|rather than|outside(?: of)?(?! (?:space|area|kitchen|toilet|bathroom|shower|terrace|patio|balcony|seating|seats?|parking|yard|garden|furniture|sofa|lights?|lighting|camera|tables?|chairs?|bench|unit|grill|stairs|doors?|play|toys?)(?![\p{L}]))|(?:anywhere|everywhere|anything) but|(?:tôi |mình )?không (?:muốn|phải|cần|thích|thuê|mua|ở|có)|khong (?:muon|can|co)|ngoại trừ|trừ|ngoài(?= (?:quận|q\.?\s?\d))|đừng))(?![\p{L}\p{M}])",
        ),
        clause_end: Re::new(
            r"$|[,;]|\.\s| but | nhưng | mà | chỉ |(?: i| we) (?:want|need)| (?:tôi|mình) (?:muốn|cần)",
        ),
        next_thing: Re::new(&format!(
            r"{next_price}|\s(?:with |có )?\d+\s*-?\s*(?:bed|br|bdr|pn|phòng ngủ|phong ngu)|\s(?:in|near|around|close to|ở|tại|gần)\s|\s(?:quận|quan|district)\s?\d|\s[dq]\.?\s?\d|\s(?:with|có)\s"
        )),
        no_districts: Re::new(
            r"^(?:\s(?:to|live|living|stay|staying|be|being|rent|sống|thuê|mua|nhà))*(?:\s(?:in|near|around|at|ở|tại|gần)){0,2}\s(?:quận|quan|district|[dq])\.?\s?\d{1,2}(?:\s?(?:,|or|and|nor|hoặc|hay|và)\s?(?:(?:in|ở)\s)?(?:(?:quận|quan|district|[dq])\.?\s?)?\d{1,2}(?![\p{L}\p{M}\p{N}]|[.,]\d|\s?-?\s?(?:bed|phòng|pn|br|tr|mil|bil|ty|tỷ|tỉ|ng|k(?![\p{L}]))))*(?![\p{L}\p{N}])",
        ),
        may_lack: Re::new("(?:without|no|không (?:cần|có)|khong (?:can|co))$"),
        no_homes_there: Re::new(
            r"^\s(?:more\s)?(?:apartments?|flats?|condos?|rooms?|houses?|homes?|studios?|villas?|places?|căn hộ|chung cư|nhà|phòng|phòng trọ|nhà trọ)\s(?:(?:in|at|near|around|under|below|over|ở|tại|gần|dưới|trên)\s|(?:quận|quan|district|[dq])\.?\s?\d)",
        ),
        the_home: Re::new(
            r"\s(?:apartments?|flats?|condos?|rooms?|houses?|studios?|motorbikes?|căn hộ|chung cư|phòng trọ|nhà nguyên căn)(?![\p{L}\p{M}])",
        ),
        its_thing: Re::new(r"^\s(?!(?:in|near|around|at|ở|tại|gần)\s)(?:\d+\s)?\S+"),
        deposit: Re::new(&format!(
            r"(^|§E§)(?:(?:with |a )*{NUM}\s*{UNIT}\s+(?:deposit|tiền cọc|đặt cọc|cọc)|(?:deposit(?: of)?|tiền cọc|đặt cọc|cọc)\s+{NUM}\s*{UNIT})(?![\p{{L}}\p{{M}}])"
        )),
        some_bedrooms: Re::new(
            r"(^|[^\p{L}\p{N}.])[1-6]\s*(?:-|–|to|or|hoặc|hay|đến)\s*[1-6]\s*-?\s*(?:bed ?rooms?|beds?|br|bdr|pn|phòng ngủ|phong ngu)(?![\p{L}\p{N}])",
        ),
        delivered: Re::new(
            r"(^|\s)(?:(?:with )?free (?:delivery|shipping|wifi|parking)|miễn phí (?:vận chuyển|giao hàng|ship)|freeship)(?![\p{L}])",
        ),
        left_over: Re::new(&format!(
            r"(^|§E§)(?:(?:under|over|from|to|about|around|dưới|trên|từ|đến|khoảng)\s+)?(?:[$€]\s?{NUM}|{NUM}\s*(?:usd|\$|€|euros?|dollars?|đô(?: la)?|triệu|trieu|tr|millions?|mil|tỷ|tỉ|billions?|nghìn|ngàn|thousand)|millions?|triệu)(?![\p{{L}}\p{{M}}\p{{N}}])"
        )),
        budgets: Re::new(
            r"(?:(?:don'?t|do not|doesn'?t) want to|can'?t|cannot|not) (?:pay|spend) (?:more than|over)(?= )|without (?:paying|spending|going) (?:more than|over|above)(?= )|không (?:muốn |thể )?(?:trả|chi) (?:quá|hơn|trên)(?= )",
        ),
        ends_no: Re::new("no$"),
        spaces: Re::new(r"\s+"),
        leading: Re::new(r"^[\s,;.]+"),
    }
});

/// What somebody does not want sets no filter; only its own thing goes.
fn wanted(sentence: &str) -> String {
    let p = &*REFUSED;
    // "don't want to pay more than 10 million" is a budget.
    let mut s = p.budgets.blank(sentence, "under");
    for re in [&p.not_so, &p.deposit, &p.some_bedrooms, &p.delivered] {
        s = re.keep_first(&s, " ");
    }
    while let Some(m) = p.not_wanted.exec(&s) {
        let rest = part(&s, m.range.end..s.len());
        let end = p.clause_end.search(rest).unwrap_or(rest.len());
        let clause = part(rest, 0..end);
        let districts = p.no_districts.exec(rest).map(|d| d.range.end);
        let not_this = group(&m, &s, 2);
        let own = (p.may_lack.test(not_this) && !p.no_homes_there.test(clause))
            .then(|| p.its_thing.exec(clause).map(|t| t.range.end))
            .flatten();
        let after = own.map_or("", |own| part(clause, own..clause.len()));
        let home = p
            .ends_no
            .test(not_this)
            .then(|| p.the_home.search(after))
            .flatten();
        let thing = p.next_thing.search(after);
        let next = match (home, thing) {
            (None, t) => t,
            (h, None) => h,
            (Some(h), Some(t)) => Some(h.min(t)),
        };
        let cut = districts.unwrap_or_else(|| next.map_or(end, |n| own.unwrap_or(0) + n));
        let edge_end = m.group(1).map_or(m.range.start, |g| g.end);
        let next_s = format!("{} {}", part(&s, 0..edge_end), part(rest, cut..rest.len()));
        if next_s == s {
            break;
        }
        s = next_s;
    }
    trim(&p.leading.blank(&p.spaces.blank(&s, " "), "")).to_owned()
}

struct Reader {
    punctuation: Re,
    curly: Re,
    bed_more: [&'static str; 2],
    services: Re,
    native: Re,
    english: Re,
    products: Re,
}

static READER: LazyLock<Reader> = LazyLock::new(|| Reader {
    punctuation: Re::new("[?!…。？！\"“”]+"),
    curly: Re::new("’"),
    bed_more: ["at least", "ít nhất"],
    services: Re::new("services?|dịch vụ"),
    native: Re::new("native|bản ngữ"),
    english: Re::new("english|esl|tiếng anh"),
    products: Re::new("products?|sản phẩm|đồ|hàng"),
});

fn set(filters: &mut IndexMap<String, String>, key: &str, value: impl Into<String>) {
    filters.insert(key.to_owned(), value.into());
}

/// `read`: `names` are the site's own strings in the reader's language.
#[must_use]
pub fn read(sentence: &str, names: &Names) -> Reading {
    let Some(tables) = TABLES.as_ref() else {
        return Reading::default();
    };
    let r = &*READER;
    let p = &*REFUSED;
    let mut filters: IndexMap<String, String> = IndexMap::new();
    let mut category = String::new();
    let mut subcategory = String::new();
    let flat = r.curly.blank(&nfc(sentence), "'");
    let flat = r.punctuation.blank(&flat, " ");
    let t = from_cyrillic(tables, &digits(&one_space(&flat)));
    let t = heard(&t);
    let left = wanted(&t);
    // Nothing but what is not wanted: the words as they are, and no filter from them.
    if left != t && search_words(&left).is_empty() {
        return Reading {
            category,
            subcategory,
            filters,
            words: search_words(&t),
        };
    }
    let mut t = left.clone();
    let sentence = left;

    // Where: before anything is taken out, since a short name is read by the words around it.
    let shortened = PLACES.short_district.replace_all(&t, |m, s| {
        format!(
            "{}{} district {}",
            group(m, s, 1),
            group(m, s, 2),
            group(m, s, 3)
        )
    });
    if let Some(d) = infer_district_from_query(Some(&shortened)) {
        set(&mut filters, "district", d.slug);
        t = d.rest;
    } else if let Some((code, rest)) = city(tables, &t) {
        set(&mut filters, "province", code);
        t = rest;
    }

    // The count, and the words that said it.
    let beds = p.bedrooms.exec(&t).map(|m| {
        let from = m.group(1).map_or(m.range.start, |g| g.end);
        let span = Span {
            from,
            to: m.range.end,
        };
        (
            group(&m, &t, 2).to_owned(),
            part(&t, m.range.clone()).to_owned(),
            span,
        )
    });
    if let Some((_, _, span)) = &beds {
        t = without(&t, *span, "");
    }

    let cost = price(&t);
    t = one_space(&p.left_over.keep_first(&cost.text, " "));

    let mut hours = "";
    let (next, on) = take_any(t, &["part time", "part-time", "bán thời gian"]);
    t = next;
    if on {
        hours = "parttime";
    }
    let (next, on) = take_any(t, &["full time", "full-time", "toàn thời gian"]);
    t = next;
    if on {
        hours = "fulltime";
    }

    // Renting or buying: from the words, else from a budget no month's rent reaches.
    let clear = masked(tables, &t);
    let (_, other, _) = split_intent_words(&clear);
    let rent_words = Tables::list(&tables.f.rent);
    let buy_words = Tables::list(&tables.f.buy);
    let rent = rent_words.iter().any(|p| find(&clear, p).is_some())
        || other == Some(IntentType::Rent)
        || (plain(&t) == t && find(&clear, "thue").is_some());
    let buy = !rent
        && (buy_words.iter().any(|p| find(&clear, p).is_some())
            || other == Some(IntentType::Sell)
            || cost.max.or(cost.min).unwrap_or(0.0) >= BUYING_FROM);

    // What: in the words before "with …" first; the rest describes it.
    let named = clues_of(tables, names);
    let clues = || tables.clues.iter().chain(named.iter());
    let cut = DESCRIBES.exec(&t).map(|m| m.range.start);
    let hit = cut
        .filter(|at| *at > 0)
        .and_then(|at| best_clue(tables, part(&t, 0..at), clues()))
        .or_else(|| best_clue(tables, &t, clues()));
    // A vehicle is bought unless renting is said; a home rented unless buying is.
    let bought = hit.as_ref().is_some_and(|h| {
        h.clue
            .buy
            .as_ref()
            .is_some_and(|b| if b.0 == "vehicles" { !rent } else { buy })
    });
    if let Some(hit) = &hit {
        let aisle = match &hit.clue.buy {
            Some(b) if bought => b,
            _ => &hit.clue.to,
        };
        // A shelf no page links is not opened: the words are searched everywhere instead.
        if is_concierge_category(&aisle.0) {
            let clue = hit.clue;
            category.clone_from(&aisle.0);
            subcategory = aisle.1.clone().unwrap_or_default();
            let keep_all = bought && clue.stays;
            let instead = if keep_all {
                part(&t, hit.span.from..hit.span.to).to_owned()
            } else {
                hit.leave.clone()
            };
            t = without(&t, hit.span, &instead);
            // The aisle's other names say nothing more.
            if !keep_all {
                let others: Vec<&str> = clue
                    .words
                    .split('|')
                    .filter(|w| !w.ends_with('+') && !w.contains('>'))
                    .collect();
                t = take_any(t, &others).0;
            }
            if let Some(extra) = &clue.set
                && category == "rentals"
            {
                for (k, v) in extra {
                    set(&mut filters, k, v.clone());
                }
            }
        }
    }
    if category == "jobs" && subcategory.is_empty() {
        subcategory = tables
            .f
            .job_aisles
            .iter()
            .find(|(_, words)| words.split('|').any(|w| find(&t, w).is_some()))
            .map(|(aisle, _)| aisle.clone())
            .unwrap_or_default();
    }

    if rent && category != "jobs" {
        let mut words = rent_words.clone();
        if plain(&t) == t {
            words.push("thue");
        }
        t = take_any(t, &words).0;
    }
    if buy {
        t = take_any(t, &buy_words).0;
    }
    if matches!(other, Some(IntentType::Rent | IntentType::Sell)) {
        t = split_intent_words(&t).0;
    }

    if beds.is_some() {
        t = take_any(t, &r.bed_more).0;
    }
    if let Some((count, said, _)) = &beds {
        if !category.is_empty() {
            let sub = Some(subcategory.as_str()).filter(|s| !s.is_empty());
            if facets_for(&category, sub)
                .iter()
                .any(|f| f.key == "bedrooms")
            {
                set(&mut filters, "bedrooms", count.clone());
            } else {
                t = format!("{t} {}", trim(said));
            }
        } else {
            // Bedrooms and nothing else: a home, and which kind is not said.
            category = if buy { "property" } else { "rentals" }.to_owned();
            t = format!("{t} {}", trim(said));
        }
    }
    if !hours.is_empty() && category == "jobs" {
        set(&mut filters, "jobtype", hours);
    } else if !hours.is_empty() {
        t = format!(
            "{t} {}",
            if hours == "parttime" {
                "part-time"
            } else {
                "full-time"
            }
        );
    }

    for (phrases, sort) in [
        (&tables.f.cheap, "price-low"),
        (&tables.f.newest, "recent"),
        (&tables.f.dearest, "price-high"),
    ] {
        let (next, on) = take_any(t, &Tables::list(phrases));
        t = next;
        if on && !filters.contains_key("sort") {
            set(&mut filters, "sort", sort);
        }
    }
    if category == "teachers" {
        let (next, on) = take_any(t, &["native speaker", "native", "bản ngữ", "nước ngoài"]);
        t = next;
        if on || r.native.test(&sentence) {
            set(&mut filters, "native", "native");
        }
        let (next, on) = take_any(
            t,
            &[
                "for kids",
                "for my kids",
                "for children",
                "for my son",
                "for my daughter",
                "for my child",
                "cho trẻ em",
                "cho bé",
                "cho con",
            ],
        );
        t = next;
        if on {
            set(&mut filters, "ageGroup", "kids");
        }
        if let Some(code) = filters.get("province").filter(|c| !c.is_empty()).cloned() {
            let name = VN_PROVINCES
                .iter()
                .find(|p| p.code == code)
                .map_or("", |p| p.name_en);
            set(&mut filters, "workIn", name);
            filters.shift_remove("province");
        }
        // Another subject than the shelf's: not this shelf, the words as they are.
        if subcategory == "english" && !r.english.test(&sentence) && !search_words(&t).is_empty() {
            category.clear();
            subcategory.clear();
            t = format!("{t} teacher");
        }
    }
    if matches!(
        subcategory.as_str(),
        "apartment-rental" | "house-rental" | "room-rental"
    ) {
        let (next, on) = take_any(
            t,
            &[
                "fully furnished",
                "furnished",
                "full nội thất",
                "đầy đủ nội thất",
                "có nội thất",
            ],
        );
        t = next;
        if on {
            set(&mut filters, "furnishing", "fully");
        }
    }
    if let Some(min) = cost.min {
        set(
            &mut filters,
            "priceMin",
            number::to_string(number::round(min)),
        );
    }
    if let Some(max) = cost.max {
        set(
            &mut filters,
            "priceMax",
            number::to_string(number::round(max)),
        );
    }

    if category.is_empty()
        || !matches!(
            category.as_str(),
            "rentals" | "jobs" | "services" | "teachers"
        )
    {
        let mut free = Tables::list(&tables.f.free);
        if !category.is_empty() {
            free.push("free");
        }
        let (next, on) = take_any(t, &free);
        t = next;
        if on {
            set(&mut filters, "type", "free");
        }
    }
    let words = search_words(&t);
    if category.is_empty() {
        let has_type = filters.get("type").is_some_and(|v| !v.is_empty());
        if rent && words.is_empty() {
            category = "rentals".to_owned();
        } else if words.is_empty() && r.services.test(&sentence) {
            category = "services".to_owned();
        } else if rent {
            set(&mut filters, "type", "rent");
        } else if !has_type && (buy || (words.is_empty() && r.products.test(&sentence))) {
            set(&mut filters, "type", "sell");
        }
    }
    Reading {
        category,
        subcategory,
        filters,
        words,
    }
}

// ── the address, and what it says ───────────────────────────────────────────

const TOP: [&str; 7] = [
    "type",
    "district",
    "province",
    "priceMin",
    "priceMax",
    "sort",
    "condition",
];

fn nowhere() -> PageState {
    PageState {
        href: "/".to_owned(),
        kind: "other".to_owned(),
        category: None,
        subcategory: None,
        filters: IndexMap::new(),
        search: String::new(),
        keep: None,
        total: None,
        cards: Vec::new(),
        summary: String::new(),
        rate_max: None,
    }
}

/// The address of a reading and what it says, or `None` when there is nothing to search for.
#[must_use]
pub fn view_of(r: &Reading, lang: &str) -> Option<SearchView> {
    let mut q = if r.category.is_empty() {
        let mut q = Query::default();
        for k in TOP {
            if let Some(v) = r.filter(k) {
                q.set(k, v);
            }
        }
        q
    } else {
        let action = ConciergeAction {
            kind: "browse".to_owned(),
            mode: "replace".to_owned(),
            category: r.category.clone(),
            subcategory: r.subcategory.clone(),
            filters: r
                .filters
                .iter()
                .map(|(k, v)| json!({ "key": k, "value": v }))
                .collect(),
            search: String::new(),
            target: String::new(),
        };
        let resolved = resolve_action(&action, &nowhere(), "en", &HashSet::new())?;
        let ResolvedAction::Browse { href, .. } = resolved else {
            return None;
        };
        let search = href.split_once('?').map_or("", |(_, q)| q);
        Query::parse(search.split('#').next().unwrap_or_default())
    };
    if !r.words.is_empty() {
        q.set("q", &r.words);
    }
    if q.is_empty() {
        return None;
    }
    let pairs: Vec<(&str, &str)> = q.iter().collect();
    let variant = variant_of_language(Language::from_code(lang).unwrap_or(Language::En));
    Some(SearchView {
        href: localized_href(
            &format!("/?{}", stringify_query(&pairs)),
            variant.as_str(),
            &VI_PILOT,
        ),
        said: say_view(&read_explorer_url(&q)),
    })
}

/// Categories a person would not guess from the aisle's name alone.
const NAMED_WITH_CATEGORY: [&str; 5] = ["rentals", "property", "jobs", "services", "teachers"];

fn say_view(s: &ExplorerUrlState) -> Vec<Said> {
    let mut out: Vec<Said> = Vec::new();
    let mut add = |en: &str, vi: &str| {
        out.push(Said {
            en: en.to_owned(),
            vi: vi.to_owned(),
        })
    };
    let listing_type = LISTING_TYPES.iter().find(|x| {
        serde_json::to_value(x.value).is_ok_and(|v| v.as_str() == Some(s.listing_type.as_str()))
    });
    let category = if s.category == "all" {
        None
    } else {
        CATEGORY_BY_SLUG.get(s.category.as_str()).copied()
    };
    let sub = category.and_then(|c| {
        subcategories_for(&c.slug)
            .iter()
            .find(|x| x.slug == s.subcategory)
    });
    if let Some(c) = category
        && (sub.is_none() || NAMED_WITH_CATEGORY.contains(&c.slug.as_str()))
    {
        add(&c.name, &c.name_vi);
    }
    // "office chair" says it better than its aisle, "Sofa".
    if let Some(sub) = sub {
        let own = TABLES
            .as_ref()
            .filter(|_| !s.query.is_empty())
            .and_then(|t| best_clue(t, &s.query, t.clues.iter()));
        let said_already = own.is_some_and(|own| {
            !own.leave.is_empty()
                && [Some(&own.clue.to), own.clue.buy.as_ref()].iter().any(|a| {
                    a.is_some_and(|a| {
                        category.is_some_and(|c| c.slug == a.0)
                            && a.1.as_deref() == Some(sub.slug.as_str())
                    })
                })
        });
        if !said_already {
            add(&sub.name, &sub.name_vi);
        }
    }
    if let Some(t) = listing_type {
        add(&t.label, &t.label_vi);
    }
    // Never a word eno.vn may not say in the mascot's own mouth; it stays in the search the person made.
    if !s.query.is_empty() && !edition_banned(&s.query) {
        let quoted = format!("“{}”", s.query);
        add(&quoted, &quoted);
    }
    for (key, value) in &s.custom_filters {
        let Some(c) = category else { continue };
        let facets = facets_for(&c.slug, sub.map(|s| s.slug.as_str()));
        let Some(f) = facets.iter().find(|x| x.key == *key) else {
            continue;
        };
        if key == "bedrooms" {
            let word = if value == "1" { "bedroom" } else { "bedrooms" };
            add(&format!("{value} {word}"), &format!("{value} phòng ngủ"));
            continue;
        }
        if let Some(o) = f.options.iter().find(|x| x.value == *value) {
            if key == "furnishing" {
                add("fully furnished", "đầy đủ nội thất");
            } else {
                add(&o.label, &o.label_vi);
            }
        }
    }
    if s.condition == "new" {
        add("New", "Mới");
    } else if s.condition == "used" {
        add("Used", "Đã sử dụng");
    }
    if let Some(d) = districts()
        .iter()
        .find(|x| x.slug == s.district && x.slug != "all")
    {
        static NOTE: LazyLock<Re> = LazyLock::new(|| Re::new(r" \(.*\)$"));
        add(&NOTE.blank(&d.name_en, ""), &NOTE.blank(&d.name, ""));
    }
    if let Some(p) = VN_PROVINCES.iter().find(|p| p.code == s.province) {
        add(p.name_en, p.name);
    }
    let (min, max) = if s.price_range == "all" {
        ("", "")
    } else {
        let mut ends = s.price_range.split('-');
        (
            ends.next().unwrap_or_default(),
            ends.next().unwrap_or_default(),
        )
    };
    let money = |n: &str, l: MoneyLocale| format_money_full(number::from_text(n), "₫", l);
    let (en, vi) = (MoneyLocale::En, MoneyLocale::Vi);
    if !min.is_empty() && !max.is_empty() {
        add(
            &format!("{} to {}", money(min, en), money(max, en)),
            &format!("từ {} đến {}", money(min, vi), money(max, vi)),
        );
    } else if !max.is_empty() {
        add(
            &format!("up to {}", money(max, en)),
            &format!("đến {}", money(max, vi)),
        );
    } else if !min.is_empty() {
        add(
            &format!("from {}", money(min, en)),
            &format!("từ {}", money(min, vi)),
        );
    }
    match s.sort {
        ExplorerSort::PriceLow => add("cheapest first", "rẻ nhất trước"),
        ExplorerSort::PriceHigh => add("most expensive first", "đắt nhất trước"),
        ExplorerSort::Recent => add("newest first", "mới nhất trước"),
        _ => {}
    }
    out
}

/// What [`understand_search`] found: the view, and the wider ones to offer when it is empty, nearest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Understood {
    pub href: String,
    pub said: Vec<Said>,
    pub wider: Vec<SearchView>,
}

/// The sentence as it is read: one line, no control characters, at most [`SENTENCE_MAX`].
pub(crate) fn tidy_sentence(sentence: &str) -> String {
    static ODD: LazyLock<Re> = LazyLock::new(|| Re::new(r"[\p{Cc}\p{Cf}]+"));
    utf16_truncate(&one_space(&ODD.blank(&nfc(sentence), " ")), SENTENCE_MAX)
}

/// `understandSearch`. `None`: nothing in it to search for.
#[must_use]
pub fn understand_search(sentence: &str, lang: &str, names: &Names) -> Option<Understood> {
    let said = tidy_sentence(sentence);
    if said.is_empty() {
        return None;
    }
    // What eno.vn itself does not offer: the person's own words in the plain search, and no aisle opened for them.
    let r = if edition_banned(&said) {
        Reading {
            words: search_words(&said),
            ..Reading::default()
        }
    } else {
        read(&said, names)
    };
    let view = view_of(&r, lang)?;
    let less = |keys: &[&str], words: &str| Reading {
        words: words.to_owned(),
        filters: r
            .filters
            .iter()
            .filter(|(k, _)| !keys.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        ..r.clone()
    };
    let price = ["priceMin", "priceMax"];
    let place = ["district", "province", "workIn"];
    let detail = [
        "bedrooms",
        "aptType",
        "furnishing",
        "native",
        "ageGroup",
        "jobtype",
    ];
    let both = [&price[..], &detail[..]].concat();
    let all = [&price[..], &place[..], &detail[..]].concat();
    let mut looser = Vec::new();
    if !r.category.is_empty() {
        looser.push(less(&[], ""));
    }
    looser.push(less(&detail, &r.words));
    looser.push(less(&price, &r.words));
    looser.push(less(&place, &r.words));
    looser.push(less(&both, &r.words));
    if !r.category.is_empty() {
        looser.push(less(&all, ""));
    }
    let mut seen: HashSet<String> = HashSet::from([view.href.clone()]);
    let wider = looser
        .iter()
        .filter_map(|x| view_of(x, lang))
        .filter(|v| seen.insert(v.href.clone()))
        .collect();
    Some(Understood {
        href: view.href,
        said: view.said,
        wider,
    })
}

/// Every pattern and table is there: a test asks.
#[cfg(test)]
pub(crate) fn everything_loads() -> bool {
    TABLES.is_some()
        && [&*UNSPACED, &CYRILLIC_LETTER, &DESCRIBES]
            .iter()
            .all(|r| r.compiled())
        && {
            let s = &*SPOKEN;
            [
                &s.amount,
                &s.district,
                &s.half,
                &s.tenths,
                &s.tens,
                &s.and_a_half,
                &s.thousands,
                &s.billions,
            ]
            .iter()
            .all(|r| r.compiled())
        }
        && {
            let p = &*PRICED;
            [
                &p.dollars,
                &p.mil,
                &p.ti,
                &p.thousand,
                &p.about,
                &p.plain_number,
                &p.after_it,
                &p.more,
                &p.bounds[0].0,
                &p.bounds[1].0,
                &p.next_amount,
                &p.has_from,
                &p.range,
                &p.open_from,
                &p.beside,
            ]
            .iter()
            .all(|r| r.compiled())
        }
        && {
            let w = &*WORDS;
            [
                &w.service,
                &w.quotes,
                &w.others,
                &w.edges,
                &w.of_a_place,
                &w.front,
                &w.back,
            ]
            .iter()
            .all(|r| r.compiled())
        }
        && {
            let p = &*PLACES;
            p.heard.iter().all(|(r, _)| r.compiled())
                && [
                    &p.anywhere_in,
                    &p.the_city_of,
                    &p.before_place,
                    &p.short_district,
                ]
                .iter()
                .all(|r| r.compiled())
        }
        && {
            let p = &*REFUSED;
            [
                &p.bedrooms,
                &p.not_so,
                &p.not_wanted,
                &p.clause_end,
                &p.next_thing,
                &p.no_districts,
                &p.may_lack,
                &p.no_homes_there,
                &p.the_home,
                &p.its_thing,
                &p.deposit,
                &p.some_bedrooms,
                &p.delivered,
                &p.left_over,
                &p.budgets,
                &p.ends_no,
                &p.spaces,
                &p.leading,
            ]
            .iter()
            .all(|r| r.compiled())
        }
        && {
            let r = &*READER;
            [
                &r.punctuation,
                &r.curly,
                &r.services,
                &r.native,
                &r.english,
                &r.products,
            ]
            .iter()
            .all(|r| r.compiled())
        }
}

#[cfg(test)]
#[path = "understand_tests.rs"]
mod tests;
