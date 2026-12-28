//! `src/lib/ad-banned.ts`; unit `shared:lib#2`, note `shared-lib-2.md`.
//!
//! Which goods may not be advertised in Vietnam (spirits of 15 degrees and more, tobacco, vapes, infant formula under 24 months,
//! feeding bottles and teats, prescription drugs): three answers, `ban`, `review` and `ok`. The reasons for every rule are written
//! in the TypeScript, which `scripts/hide-ad-banned.ts` still runs: the two must not drift.
//!
//! The word lists and patterns are the TypeScript's own, in JavaScript's syntax, written into `rust/contract/ad-banned.json` by
//! `scripts/contract/export.ts`. Their order decides which word is reported.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::number::to_string as number_text;
use js_compat::text::{nfc, to_lower_case, trim, trim_end};
use regress::{Match, Regex};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::fold::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdBanVerdict {
    #[serde(rename = "ban")]
    Ban,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "ok")]
    Ok,
}

impl AdBanVerdict {
    fn rank(self) -> u8 {
        match self {
            Self::Ok => 0,
            Self::Review => 1,
            Self::Ban => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdBanRule {
    #[serde(rename = "spirits")]
    Spirits,
    #[serde(rename = "tobacco")]
    Tobacco,
    #[serde(rename = "vape")]
    Vape,
    #[serde(rename = "infant_formula")]
    InfantFormula,
    #[serde(rename = "feeding_bottle")]
    FeedingBottle,
    #[serde(rename = "teat")]
    Teat,
    #[serde(rename = "rx_drug")]
    RxDrug,
    #[serde(rename = "vet_drug")]
    VetDrug,
}

/// `AD_BAN_RULES`, in the order reports list them.
pub const AD_BAN_RULES: [AdBanRule; 8] = [
    AdBanRule::Spirits,
    AdBanRule::Tobacco,
    AdBanRule::Vape,
    AdBanRule::InfantFormula,
    AdBanRule::FeedingBottle,
    AdBanRule::Teat,
    AdBanRule::RxDrug,
    AdBanRule::VetDrug,
];

#[derive(Clone, Debug, Default)]
pub struct AdBanInput<'a> {
    pub title: Option<&'a str>,
    pub title_vi: Option<&'a str>,
    pub description: Option<&'a str>,
    pub description_vi: Option<&'a str>,
    pub category: Option<&'a str>,
    pub subcategory: Option<&'a str>,
    pub merchant: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AdBanResult {
    pub verdict: AdBanVerdict,
    pub rule: Option<AdBanRule>,
    pub matched: Option<String>,
}

const OK: AdBanResult = AdBanResult {
    verdict: AdBanVerdict::Ok,
    rule: None,
    matched: None,
};

fn res(verdict: AdBanVerdict, rule: AdBanRule, matched: impl Into<String>) -> AdBanResult {
    AdBanResult {
        verdict,
        rule: Some(rule),
        matched: Some(matched.into()),
    }
}

// ── The patterns ────────────────────────────────────────────────────────────────────────────────

/// The words that make a hit an accessory: Vietnamese ones precede the item, English ones surround it.
struct Accessories {
    vi: Regex,
    en: Regex,
}

/// One exported pattern, `{source, flags}`.
fn pattern(v: &Value) -> Option<Regex> {
    Regex::with_flags(v.get("source")?.as_str()?, v.get("flags")?.as_str()?).ok()
}

fn accessories(v: &Value) -> Option<Accessories> {
    Some(Accessories {
        vi: pattern(v.get("vi")?)?,
        en: pattern(v.get("en")?)?,
    })
}

fn pattern_list(v: &Value) -> Option<Vec<Regex>> {
    v.as_array()?.iter().map(pattern).collect()
}

/// A struct of one pattern per name, each read from the exported file under its TypeScript name.
macro_rules! rules {
    ($($field:ident: $name:literal,)*) => {
        struct Rules {
            $($field: Regex,)*
            non_goods_categories: Vec<String>,
            abv_trailing: Vec<Regex>,
            age_patterns: Vec<(Regex, u32)>,
            absinthe_thing_raw: Vec<Regex>,
            alc_acc: Accessories,
            tobacco_acc: Accessories,
            formula_acc: Accessories,
            bottle_acc: Accessories,
            teat_acc: Accessories,
            // The patterns the TypeScript writes inside its functions.
            not_a_word: Regex,
            newborn: Regex,
            ti_gia: Regex,
        }

        fn load(file: &Value) -> Option<Rules> {
            let get = |name: &str| file.get(name);
            Some(Rules {
                $($field: pattern(get($name)?)?,)*
                non_goods_categories: get("NON_GOODS_CATEGORIES")?
                    .as_array()?
                    .iter()
                    .map(|c| c.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?,
                abv_trailing: pattern_list(get("ABV_TRAILING")?)?,
                age_patterns: get("AGE_PATTERNS")?
                    .as_array()?
                    .iter()
                    .map(|p| Some((pattern(p.get(0)?)?, u32::try_from(p.get(1)?.as_u64()?).ok()?)))
                    .collect::<Option<_>>()?,
                absinthe_thing_raw: pattern_list(get("ABSINTHE_THING_RAW")?)?,
                alc_acc: accessories(get("ALC_ACC")?)?,
                tobacco_acc: accessories(get("TOBACCO_ACC")?)?,
                formula_acc: accessories(get("FORMULA_ACC")?)?,
                bottle_acc: accessories(get("BOTTLE_ACC")?)?,
                teat_acc: accessories(get("TEAT_ACC")?)?,
                not_a_word: Regex::with_flags(r"[^\p{L}\p{N}]+", "u").ok()?,
                newborn: Regex::new(r"\b(?:so sinh|newborn|new born|nhu nhi)\b").ok()?,
                ti_gia: Regex::new(r"\bt[iy] gia\b").ok()?,
            })
        }
    };
}

rules! {
    gift_word: "GIFT_WORD",
    book_noun: "BOOK_NOUN",
    book_format: "BOOK_FORMAT",
    book_volume: "BOOK_VOLUME",
    toy: "TOY",
    sticker: "STICKER",
    raw_sach: "RAW_SACH",
    discount_before: "DISCOUNT_BEFORE",
    temperature_before: "TEMPERATURE_BEFORE",
    abv_leading: "ABV_LEADING",
    bare_range: "BARE_RANGE",
    stage: "STAGE",
    compatible: "COMPATIBLE",
    alcohol_ctx: "ALCOHOL_CTX",
    spirit_brands: "SPIRIT_BRANDS",
    spirit_strong: "SPIRIT_STRONG",
    spirit_weak: "SPIRIT_WEAK",
    wine_beer: "WINE_BEER",
    spirit_false: "SPIRIT_FALSE",
    drink_any: "DRINK_ANY",
    drink_lead_word: "DRINK_LEAD_WORD",
    drink_signal: "DRINK_SIGNAL",
    non_drink_head: "NON_DRINK_HEAD",
    flavour_before: "FLAVOUR_BEFORE",
    non_drink_use: "NON_DRINK_USE",
    weight: "WEIGHT",
    raw_bath: "RAW_BATH",
    absinthe: "ABSINTHE",
    drink_volume: "DRINK_VOLUME",
    absinthe_thing: "ABSINTHE_THING",
    absinthe_beside: "ABSINTHE_BESIDE",
    absinthe_colour: "ABSINTHE_COLOUR",
    tobacco_brands: "TOBACCO_BRANDS",
    tobacco_products: "TOBACCO_PRODUCTS",
    tobacco_generic: "TOBACCO_GENERIC",
    tobacco_neg: "TOBACCO_NEG",
    vape: "VAPE",
    vape_neg: "VAPE_NEG",
    formula_brands: "FORMULA_BRANDS",
    milk_or_brand: "MILK_OR_BRAND",
    needs_milk: "NEEDS_MILK",
    any_milk_word: "ANY_MILK_WORD",
    infant_ctx: "INFANT_CTX",
    raw_infant: "RAW_INFANT",
    baby_merchant: "BABY_MERCHANT",
    not_infant_milk: "NOT_INFANT_MILK",
    bottle: "BOTTLE",
    bottle_brands: "BOTTLE_BRANDS",
    teat: "TEAT",
    raw_ti_gia: "RAW_TI_GIA",
    ti_gia_folded: "TI_GIA_FOLDED",
    nipple_words: "NIPPLE_WORDS",
    baby_feeding_ctx: "BABY_FEEDING_CTX",
    nipple_care: "NIPPLE_CARE",
    exchange_rate: "EXCHANGE_RATE",
    vet_rx: "VET_RX",
    vet_other: "VET_OTHER",
    rx: "RX",
    pet_ctx: "PET_CTX",
}

/// `None` only if the file or a pattern cannot be read; a test says they can.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let file: Value =
        serde_json::from_str(include_str!("../../../contract/ad-banned.json")).ok()?;
    load(&file)
});

// ── Text preparation ────────────────────────────────────────────────────────────────────────────

/// `prepAdText`: folded, without accents; everything but what words and numbers need is one space.
fn prep_ad_text(s: Option<&str>) -> String {
    let Some(s) = s.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let mut marked = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if rest
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("&amp;"))
        {
            marked.push('&');
            rest = rest.get(5..).unwrap_or_default();
            continue;
        }
        marked.push(match c {
            'º' => '°',
            '–' | '—' | '~' => '-',
            c => c,
        });
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    fold(&marked)
        .split(|c: char| !matches!(c, 'a'..='z' | '0'..='9' | '%' | '°' | '.' | ',' | '+' | '-'))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn raw_lower(s: &str) -> String {
    to_lower_case(&nfc(s))
}

fn test(re: &Regex, text: &str) -> bool {
    re.find(text).is_some()
}

/// A hit; `index` and `end` are byte places in the text.
#[derive(Clone, Copy)]
struct Hit<'a> {
    text: &'a str,
    index: usize,
    end: usize,
}

fn find_hits<'a>(re: &Regex, text: &'a str) -> Vec<Hit<'a>> {
    re.find_iter(text)
        .filter_map(|m| {
            Some(Hit {
                text: text.get(m.range())?,
                index: m.start(),
                end: m.end(),
            })
        })
        .collect()
}

fn first_hit<'a>(re: &Regex, text: &'a str) -> Option<Hit<'a>> {
    let m = re.find(text)?;
    Some(Hit {
        text: text.get(m.range())?,
        index: m.start(),
        end: m.end(),
    })
}

/// The first group of a match.
fn group<'a>(m: &Match, text: &'a str) -> Option<&'a str> {
    text.get(m.group(1)?)
}

/// The last `n` pieces between single spaces before `at`; empty pieces count.
fn words_before(text: &str, at: usize, n: usize) -> String {
    let parts: Vec<&str> = trim(text.get(..at).unwrap_or_default())
        .split(' ')
        .collect();
    let from = parts.len().saturating_sub(n);
    parts.get(from..).unwrap_or_default().join(" ")
}

fn words_after(text: &str, at: usize, n: usize) -> String {
    trim(text.get(at..).unwrap_or_default())
        .split(' ')
        .take(n)
        .collect::<Vec<_>>()
        .join(" ")
}

fn accessory_hit(text: &str, h: Hit<'_>, acc: Option<&Accessories>) -> bool {
    let Some(acc) = acc else {
        return false;
    };
    let pre = words_before(text, h.index, 4);
    if test(&acc.vi, &format!("{pre} {}", h.text))
        || test(&acc.en, &pre)
        || test(&acc.en, &words_after(text, h.end, 3))
    {
        return true;
    }
    let head = text.split(' ').take(4).collect::<Vec<_>>().join(" ");
    h.index >= head.len() && test(&acc.vi, &head)
}

fn negated_hit(text: &str, h: Hit<'_>, neg: &Regex) -> bool {
    test(neg, &words_before(text, h.index, 2))
}

// ── Whole-listing exclusions ────────────────────────────────────────────────────────────────────

const HEAD_WORDS: usize = 4;
const GIFT_WINDOW: usize = 3;

fn gift_before(r: &Rules, before: &[&str]) -> bool {
    let win = before
        .get(before.len().saturating_sub(GIFT_WINDOW)..)
        .unwrap_or_default();
    win.iter().any(|w| test(&r.gift_word, w))
        || win
            .split_last()
            .is_some_and(|(_, earlier)| earlier.contains(&"combo"))
}

fn words_up_to(text: &str, at: usize) -> Vec<&str> {
    trim(text.get(..at).unwrap_or_default())
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect()
}

fn head_hit(r: &Rules, text: &str, re: &Regex) -> bool {
    find_hits(re, text).iter().any(|h| {
        let before = words_up_to(text, h.index);
        before.len() < HEAD_WORDS && !gift_before(r, &before)
    })
}

fn anywhere_hit(r: &Rules, text: &str, re: &Regex) -> bool {
    find_hits(re, text)
        .iter()
        .any(|h| !gift_before(r, &words_up_to(text, h.index)))
}

/// "sách" (book) at the head, on the raw text: "sạch" (clean) folds to the same letters.
fn raw_head_sach(r: &Rules, raw: &str) -> bool {
    let Some(end) = r.raw_sach.find(raw).and_then(|m| Some(m.group(1)?.end)) else {
        return false;
    };
    let head = raw.get(..end).unwrap_or_default();
    let mut pieces = Vec::new();
    let mut from = 0;
    for gap in r.not_a_word.find_iter(head) {
        pieces.push(head.get(from..gap.start()).unwrap_or_default());
        from = gap.end();
    }
    pieces.push(head.get(from..).unwrap_or_default());
    let before: Vec<String> = pieces
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| fold(p))
        .collect();
    let before: Vec<&str> = before.iter().map(String::as_str).collect();
    before.len() < HEAD_WORDS && !gift_before(r, &before)
}

fn excluded(
    r: &Rules,
    titles: &[String],
    raw_titles: &[String],
    category: &str,
    subcategory: &str,
) -> bool {
    r.non_goods_categories.iter().any(|c| c == category)
        || category == "books-stationery"
        || subcategory == "toys"
        || titles.iter().any(|t| {
            head_hit(r, t, &r.book_noun)
                || anywhere_hit(r, t, &r.book_format)
                || anywhere_hit(r, t, &r.book_volume)
                || head_hit(r, t, &r.toy)
                || head_hit(r, t, &r.sticker)
        })
        || raw_titles.iter().any(|t| raw_head_sach(r, t))
}

/// The titles of a listing that say anything.
fn said<'a>(title: Option<&'a str>, title_vi: Option<&'a str>) -> Vec<&'a str> {
    [title, title_vi]
        .into_iter()
        .flatten()
        .filter(|s| !trim(s).is_empty())
        .collect()
}

/// `isBookListing`: a book by its category, a book noun at the head of a title, or a book's format.
#[must_use]
pub fn is_book_listing(
    title: Option<&str>,
    title_vi: Option<&str>,
    category: Option<&str>,
) -> bool {
    if to_lower_case(category.unwrap_or_default()) == "books-stationery" {
        return true;
    }
    let Some(r) = RULES.as_ref() else {
        return false;
    };
    let raw = said(title, title_vi);
    raw.iter().any(|s| {
        let t = prep_ad_text(Some(s));
        head_hit(r, &t, &r.book_noun)
            || anywhere_hit(r, &t, &r.book_format)
            || anywhere_hit(r, &t, &r.book_volume)
    }) || raw.iter().any(|s| raw_head_sach(r, &raw_lower(s)))
}

// ── Strength (ABV) parsing ──────────────────────────────────────────────────────────────────────

/// The `n` characters before `at`. The TypeScript counts UTF-16 units: the same on prepared text, which holds no other.
fn back(text: &str, at: usize, n: usize) -> &str {
    let head = text.get(..at).unwrap_or_default();
    let from = head
        .char_indices()
        .rev()
        .take(n)
        .last()
        .map_or(head.len(), |(i, _)| i);
    head.get(from..).unwrap_or_default()
}

/// The highest strength in % ABV the text states, on prepared text.
fn parse_abv(r: &Rules, text: &str, needs_drink_word: bool) -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut take = |raw: &str, at: usize, generic: bool| {
        let Ok(n) = raw.replacen(',', ".", 1).parse::<f64>() else {
            return;
        };
        if !(0.5..=75.0).contains(&n)
            || (generic && needs_drink_word && !test(&r.alcohol_ctx, back(text, at, 40)))
            || test(&r.discount_before, trim_end(back(text, at, 18)))
            || test(&r.temperature_before, back(text, at, 26))
        {
            return;
        }
        best = Some(best.map_or(n, |b| b.max(n)));
    };
    for (i, re) in r.abv_trailing.iter().enumerate() {
        for m in re.find_iter(text) {
            if let Some(raw) = group(&m, text) {
                take(raw, m.start(), i < 2);
            }
        }
    }
    for m in r.abv_leading.find_iter(text) {
        if let Some(raw) = group(&m, text) {
            take(raw, m.end().saturating_sub(raw.len()), false);
        }
    }
    best
}

// ── Age and stage (infant formula) ──────────────────────────────────────────────────────────────

/// The youngest age a formula says it is for. `explicit` when a unit was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InfantAge {
    lo_months: u32,
    explicit: bool,
}

fn first_number(m: &Match, text: &str) -> Option<u32> {
    group(m, text)?.parse().ok()
}

fn parse_infant_age(r: &Rules, text: &str) -> Option<InfantAge> {
    let mut lowest: Option<u32> = None;
    let mut add = |months: u32| lowest = Some(lowest.map_or(months, |l| l.min(months)));
    for (re, mult) in &r.age_patterns {
        for m in re.find_iter(text) {
            if let Some(n) = first_number(&m, text) {
                add(n * mult);
            }
        }
    }
    if test(&r.newborn, text) {
        add(0);
    }
    if let Some(lo_months) = lowest {
        return Some(InfantAge {
            lo_months,
            explicit: true,
        });
    }
    let m = r.bare_range.find(text)?;
    Some(InfantAge {
        lo_months: first_number(&m, text)? * 12,
        explicit: false,
    })
}

fn parse_stage(r: &Rules, text: &str) -> Option<u32> {
    first_number(&r.stage.find(text)?, text)
}

// ── Per-rule detectors ──────────────────────────────────────────────────────────────────────────

struct Ctx {
    /// Folded title variants.
    titles: Vec<String>,
    /// Raw lower-case title variants, same order.
    raw_titles: Vec<String>,
    /// Folded description variants, joined.
    desc: String,
    category: String,
    /// Folded.
    merchant: String,
}

impl Ctx {
    fn raw(&self, i: usize) -> &str {
        self.raw_titles.get(i).map_or("", String::as_str)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    None,
    Product,
    Accessory,
    Mixed,
}

struct Reading {
    kind: Kind,
    matched: String,
}

impl Reading {
    fn is_thing(&self) -> bool {
        matches!(self.kind, Kind::Product | Kind::Mixed)
    }
}

/// For each title the FIRST hit decides product or accessory.
fn title_reading(
    r: &Rules,
    titles: &[String],
    re: &Regex,
    acc: Option<&Accessories>,
    neg: Option<&Regex>,
) -> Reading {
    let (mut product, mut accessory, mut matched) = (false, false, String::new());
    for t in titles {
        let first = find_hits(re, t)
            .into_iter()
            .find(|h| neg.is_none_or(|neg| !negated_hit(t, *h, neg)));
        let Some(first) = first else {
            continue;
        };
        if accessory_hit(t, first, acc) {
            accessory = true;
            if matched.is_empty() {
                first.text.clone_into(&mut matched);
            }
        } else {
            // "fits Avent teats": the item takes the regulated thing but is not it.
            if test(&r.compatible, &words_before(t, first.index, 4)) {
                accessory = true;
            }
            product = true;
            first.text.clone_into(&mut matched);
        }
    }
    let kind = match (product, accessory) {
        (true, true) => Kind::Mixed,
        (true, false) => Kind::Product,
        (false, true) => Kind::Accessory,
        (false, false) => Kind::None,
    };
    Reading { kind, matched }
}

fn cap_mixed(reading: &Reading) -> AdBanVerdict {
    if reading.kind == Kind::Mixed {
        AdBanVerdict::Review
    } else {
        AdBanVerdict::Ban
    }
}

// ---- Spirits of 15 % ABV and more ---------------------------------------------------------------

fn drink_head(r: &Rules, t: &str) -> bool {
    first_hit(&r.drink_any, t).is_some_and(|first| {
        words_up_to(t, first.index)
            .iter()
            .all(|w| test(&r.drink_lead_word, w))
    })
}

fn non_drink(r: &Rules, t: &str, raw: &str) -> bool {
    if test(&r.non_drink_use, t) || test(&r.weight, t) || test(&r.raw_bath, raw) {
        return true;
    }
    first_hit(&r.drink_any, t).is_some_and(|first| {
        test(&r.non_drink_head, t.get(..first.index).unwrap_or_default())
            || test(&r.flavour_before, &words_before(t, first.index, 2))
    })
}

fn only_absinthe(r: &Rules, t: &str) -> bool {
    let hits = find_hits(&r.drink_any, t);
    !hits.is_empty() && hits.iter().all(|h| test(&r.absinthe, h.text))
}

/// "Absinthe" is also a colour and a perfume.
fn absinthe_drink(r: &Rules, t: &str, raw: &str) -> bool {
    if test(&r.non_drink_head, t)
        || test(&r.absinthe_thing, t)
        || r.absinthe_thing_raw.iter().any(|re| test(re, raw))
    {
        return false;
    }
    let strength = parse_abv(r, t, false).is_some();
    if test(&r.absinthe_colour, t) {
        strength && test(&r.drink_volume, t)
    } else {
        strength || (test(&r.drink_volume, t) && !test(&r.absinthe_beside, t))
    }
}

fn without_false_spirits(r: &Rules, t: &str) -> String {
    r.spirit_false.replace_all(t, " ")
}

fn spirits(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let titles: Vec<String> = ctx
        .titles
        .iter()
        .map(|t| without_false_spirits(r, t))
        .collect();
    let sure = titles.iter().enumerate().any(|(i, t)| {
        test(&r.drink_any, t)
            && if only_absinthe(r, t) {
                absinthe_drink(r, t, ctx.raw(i))
            } else {
                drink_head(r, t) || test(&r.drink_signal, t) || parse_abv(r, t, false).is_some()
            }
    }) && !titles
        .iter()
        .enumerate()
        .any(|(i, t)| non_drink(r, t, ctx.raw(i)));
    // Every 'ban' goes through here: without a sure drink it is a 'review'.
    let settle = |v: AdBanVerdict| {
        if v == AdBanVerdict::Ban && !sure {
            AdBanVerdict::Review
        } else {
            v
        }
    };
    let any_alcohol = titles
        .iter()
        .any(|t| test(&r.alcohol_ctx, t) || test(&r.spirit_strong, t));
    if !any_alcohol {
        // A spirit BRAND named only in the description: never more than a review.
        let d = without_false_spirits(r, &ctx.desc);
        if let Some(hit) = first_hit(&r.spirit_brands, &d)
            && parse_abv(r, &d, true).is_none_or(|abv| abv >= 15.0)
        {
            let matched = format!("description: {}", hit.text);
            return res(AdBanVerdict::Review, AdBanRule::Spirits, matched);
        }
        return OK;
    }
    let read = |re: &Regex| title_reading(r, &titles, re, Some(&r.alc_acc), None);
    let strong = read(&r.spirit_strong);
    let weak = read(&r.spirit_weak);
    let wine = read(&r.wine_beer);
    let readings = [&strong, &weak, &wine];
    if readings.iter().all(|x| x.kind == Kind::None) {
        return OK;
    }
    let abv = parse_abv(r, &titles.join(" | "), false).or_else(|| parse_abv(r, &ctx.desc, true));
    let accessory = readings
        .iter()
        .all(|x| matches!(x.kind, Kind::None | Kind::Accessory));
    let mixed = readings.iter().any(|x| x.kind == Kind::Mixed);
    let label = readings
        .iter()
        .map(|x| x.matched.as_str())
        .find(|m| !m.is_empty())
        .unwrap_or_default();
    if let Some(abv) = abv {
        if abv < 15.0 {
            return OK;
        }
        let shown = number_text(abv);
        if accessory {
            let matched = format!("{label} {shown}% (accessory?)");
            return res(AdBanVerdict::Review, AdBanRule::Spirits, matched);
        }
        let v = if mixed {
            AdBanVerdict::Review
        } else {
            AdBanVerdict::Ban
        };
        return res(settle(v), AdBanRule::Spirits, format!("{label} {shown}%"));
    }
    if accessory {
        return OK;
    }
    if strong.is_thing() {
        let v = settle(cap_mixed(&strong));
        return res(v, AdBanRule::Spirits, strong.matched);
    }
    // Only weak words, or wine and beer: a bare "rượu" or a soju with no strength cannot be settled.
    if weak.is_thing() && !(wine.kind == Kind::Product && weak.matched == "ruou") {
        return res(AdBanVerdict::Review, AdBanRule::Spirits, weak.matched);
    }
    OK
}

// ---- Tobacco ------------------------------------------------------------------------------------

fn tobacco(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let read = |re: &Regex| {
        title_reading(
            r,
            &ctx.titles,
            re,
            Some(&r.tobacco_acc),
            Some(&r.tobacco_neg),
        )
    };
    let product = read(&r.tobacco_products);
    if product.is_thing() {
        return res(cap_mixed(&product), AdBanRule::Tobacco, product.matched);
    }
    if product.kind == Kind::Accessory {
        return OK;
    }
    let generic = read(&r.tobacco_generic);
    if generic.is_thing() {
        return res(AdBanVerdict::Review, AdBanRule::Tobacco, generic.matched);
    }
    first_hit(&r.tobacco_brands, &ctx.desc).map_or(OK, |d| {
        let matched = format!("description: {}", d.text);
        res(AdBanVerdict::Review, AdBanRule::Tobacco, matched)
    })
}

// ---- E-cigarettes, vapes, heated tobacco --------------------------------------------------------

fn vape(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let t = title_reading(r, &ctx.titles, &r.vape, None, Some(&r.vape_neg));
    if t.kind != Kind::None {
        return res(AdBanVerdict::Ban, AdBanRule::Vape, t.matched);
    }
    find_hits(&r.vape, &ctx.desc)
        .into_iter()
        .find(|h| !negated_hit(&ctx.desc, *h, &r.vape_neg))
        .map_or(OK, |d| {
            let matched = format!("description: {}", d.text);
            res(AdBanVerdict::Review, AdBanRule::Vape, matched)
        })
}

// ---- Breast-milk substitutes for children under 24 months ---------------------------------------

fn infant_formula(r: &Rules, ctx: &Ctx) -> AdBanResult {
    // A brand that also sells chocolate is not a hit where no milk word stands.
    let titles: Vec<String> = ctx
        .titles
        .iter()
        .map(|t| {
            if test(&r.needs_milk, t) && !test(&r.any_milk_word, t) {
                r.needs_milk.replace_all(t, " ")
            } else {
                t.clone()
            }
        })
        .collect();
    let reading = title_reading(r, &titles, &r.milk_or_brand, Some(&r.formula_acc), None);
    if !reading.is_thing() {
        return OK;
    }
    let title_text = titles.join(" | ");
    let age = parse_infant_age(r, &title_text)
        .or_else(|| parse_infant_age(r, &ctx.desc).filter(|a| a.explicit));
    let stage = parse_stage(r, &title_text);
    let infant = test(&r.formula_brands, &title_text)
        || test(&r.infant_ctx, &title_text)
        || ctx.raw_titles.iter().any(|t| test(&r.raw_infant, t))
        || test(&r.baby_merchant, &ctx.merchant)
        || age.is_some()
        || stage.is_some();
    if !infant || (age.is_none() && test(&r.not_infant_milk, &title_text)) {
        return OK;
    }
    let m = &reading.matched;
    let rule = AdBanRule::InfantFormula;
    if let Some(age) = age {
        let lo = age.lo_months;
        return match (age.explicit, lo < 24) {
            (true, true) => res(cap_mixed(&reading), rule, format!("{m} · from {lo} months")),
            (true, false) => OK,
            // A range without a unit starts at a whole number of years.
            (false, true) => res(cap_mixed(&reading), rule, format!("{m} · {}-…", lo / 12)),
            (false, false) => res(
                AdBanVerdict::Review,
                rule,
                format!("{m} · age without a unit"),
            ),
        };
    }
    match stage {
        Some(s @ 0..=1) => res(cap_mixed(&reading), rule, format!("{m} · stage {s}")),
        Some(s @ 2..=3) => res(AdBanVerdict::Review, rule, format!("{m} · stage {s}")),
        Some(_) => OK,
        None => res(AdBanVerdict::Review, rule, format!("{m} · no age")),
    }
}

// ---- Feeding bottles ----------------------------------------------------------------------------

fn feeding_bottle(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let x = title_reading(r, &ctx.titles, &r.bottle, Some(&r.bottle_acc), None);
    if x.is_thing() {
        res(cap_mixed(&x), AdBanRule::FeedingBottle, x.matched)
    } else {
        OK
    }
}

// ---- Teats and pacifiers ------------------------------------------------------------------------

fn teat(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let titles: Vec<String> = ctx
        .titles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let raw = ctx.raw(i);
            // The pacifier spelled with its accents is a teat whatever surrounds it.
            let mut out = if test(&r.raw_ti_gia, raw) {
                r.ti_gia.replace_all(t, "ti ngam")
            } else {
                t.clone()
            };
            let baby = test(&r.bottle_brands, &out)
                || test(&r.infant_ctx, &out)
                || test(&r.baby_feeding_ctx, &out)
                || test(&r.raw_infant, raw);
            let as_teat = baby && !test(&r.exchange_rate, &out);
            out = r
                .ti_gia_folded
                .replace_all(&out, if as_teat { "num ti" } else { " " });
            let feeding = test(&r.baby_feeding_ctx, &out) && !test(&r.nipple_care, &out);
            r.nipple_words
                .replace_all(&out, if feeding { "num ti" } else { " " })
        })
        .collect();
    let x = title_reading(r, &titles, &r.teat, Some(&r.teat_acc), None);
    if x.is_thing() {
        res(cap_mixed(&x), AdBanRule::Teat, x.matched)
    } else {
        OK
    }
}

// ---- Prescription and veterinary drugs ----------------------------------------------------------

fn drugs(r: &Rules, ctx: &Ctx) -> AdBanResult {
    let title_text = ctx.titles.join(" | ");
    if let Some(vet) = first_hit(&r.vet_rx, &title_text) {
        return res(AdBanVerdict::Ban, AdBanRule::VetDrug, vet.text);
    }
    if let Some(rx) = first_hit(&r.rx, &title_text) {
        let rule = if ctx.category == "pets" || test(&r.pet_ctx, &title_text) {
            AdBanRule::VetDrug
        } else {
            AdBanRule::RxDrug
        };
        return res(AdBanVerdict::Ban, rule, rx.text);
    }
    if let Some(other) = first_hit(&r.vet_other, &title_text) {
        return res(AdBanVerdict::Review, AdBanRule::VetDrug, other.text);
    }
    if let Some(vet) = first_hit(&r.vet_rx, &ctx.desc) {
        let matched = format!("description: {}", vet.text);
        return res(AdBanVerdict::Review, AdBanRule::VetDrug, matched);
    }
    first_hit(&r.rx, &ctx.desc).map_or(OK, |rx| {
        let matched = format!("description: {}", rx.text);
        res(AdBanVerdict::Review, AdBanRule::RxDrug, matched)
    })
}

// ── The classifier ──────────────────────────────────────────────────────────────────────────────

/// On a tie the first of these wins.
const DETECTORS: [fn(&Rules, &Ctx) -> AdBanResult; 7] = [
    vape,
    tobacco,
    spirits,
    infant_formula,
    feeding_bottle,
    teat,
    drugs,
];

/// `classifyAdBanned`: the most severe answer across the rules.
///
/// Should the patterns ever fail to load, the answer is `review` without a rule, so that nothing is published unread.
#[must_use]
pub fn classify_ad_banned(i: &AdBanInput<'_>) -> AdBanResult {
    let Some(r) = RULES.as_ref() else {
        return AdBanResult {
            verdict: AdBanVerdict::Review,
            rule: None,
            matched: None,
        };
    };
    let raw = said(i.title, i.title_vi);
    let empty = |s: Option<&str>| s.is_none_or(str::is_empty);
    if raw.is_empty() && empty(i.description) && empty(i.description_vi) {
        return OK;
    }
    let titles: Vec<String> = raw.iter().map(|s| prep_ad_text(Some(s))).collect();
    let raw_titles: Vec<String> = raw.iter().map(|s| raw_lower(s)).collect();
    let category = to_lower_case(i.category.unwrap_or_default());
    let subcategory = to_lower_case(i.subcategory.unwrap_or_default());
    if excluded(r, &titles, &raw_titles, &category, &subcategory) {
        return OK;
    }
    let desc: Vec<String> = [i.description, i.description_vi]
        .into_iter()
        .map(prep_ad_text)
        .filter(|d| !d.is_empty())
        .collect();
    let ctx = Ctx {
        titles,
        raw_titles,
        desc: desc.join(" | "),
        category,
        merchant: prep_ad_text(i.merchant),
    };
    let mut best = OK;
    for detect in DETECTORS {
        let found = detect(r, &ctx);
        if found.verdict.rank() > best.verdict.rank() {
            best = found;
        }
        if best.verdict == AdBanVerdict::Ban {
            break;
        }
    }
    best
}

#[cfg(test)]
#[path = "ad_banned_tests.rs"]
mod tests;
