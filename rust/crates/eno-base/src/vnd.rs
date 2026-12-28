//! `src/lib/vnd.ts`; unit `shared:lib#67`, note `shared-lib-67.md`.
//!
//! Prices are JavaScript numbers. [`huge_vnd`], [`compact_vnd`] and [`vnd_words`] know English, Vietnamese and, but for the last, the
//! languages of [`portable_compact`]. The other machine-translated languages need the browser's own compact numbers: only pages show
//! them, and pages stay in TypeScript. Here they read as English.
//!
//! ⛔ [`portable_compact`] starts at a million (short) and a tỷ (long; Burmese ten million). Below that TypeScript asks `Intl` for km, lo,
//! my and ta too, and here they read as English: `compact_vnd(0.0, "km")` is `0M đ`, in TypeScript `0 đ`. Port those words before a
//! server path passes any language but en and vi.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::intl::{self, Locale};
use js_compat::number::{parse_int, round, to_fixed, to_string};

use crate::i18n_portable_words::portable_compact;
use crate::price_unit::price_unit_suffix;

const THOUSAND: f64 = 1e3;
const MILLION: f64 = 1e6;
/// A tỷ.
const BILLION: f64 = 1e9;

/// From here a narrow surface shows an amount in words.
pub const HUGE_VND: f64 = 1e10;
/// From here a card shows a price per month, hour and so on in millions.
pub const RATE_COMPACT_VND: f64 = 1e6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoneyLocale {
    En,
    Vi,
}

impl MoneyLocale {
    fn is_vi(self) -> bool {
        self == Self::Vi
    }
}

/// Vietnamese has its own separators, every other language the English ones.
#[must_use]
pub fn money_locale(lang: &str) -> MoneyLocale {
    if lang == "vi" {
        MoneyLocale::Vi
    } else {
        MoneyLocale::En
    }
}

/// At most three decimals.
fn group(n: f64, locale: MoneyLocale) -> String {
    intl::format_number(n, intl_of(locale), 0, 3)
}

fn intl_of(locale: MoneyLocale) -> Locale {
    match locale {
        MoneyLocale::En => Locale::En,
        MoneyLocale::Vi => Locale::Vi,
    }
}

/// Every digit: `12,000,000 đ`, `12.000.000 đ`, `$1,200`. The currency is the sign a listing carries.
#[must_use]
pub fn format_money_full(price: f64, currency: &str, l: MoneyLocale) -> String {
    let amount = group(round(price), l);
    if currency == "₫" {
        format!("{amount} đ")
    } else {
        format!("{currency}{amount}")
    }
}

/// `3,000,000 VND`, for a text read outside the market.
#[must_use]
pub fn format_vnd_iso(price: f64) -> String {
    format!("{} VND", group(round(price), MoneyLocale::En))
}

/// `63,730`, `63.730`
#[must_use]
pub fn format_integer(n: f64, locale: &MoneyLocale) -> String {
    group(round(n), *locale)
}

/// `$25.00`, `25,00 US$`
#[must_use]
pub fn format_usd_cents(cents: f64, locale: &MoneyLocale) -> String {
    intl::format_usd(cents / 100.0, intl_of(*locale))
}

/// `1.2k`, `3,4tr`: views and followers, not money.
#[must_use]
pub fn format_count(n: f64, locale: &MoneyLocale) -> String {
    let l = *locale;
    if n >= MILLION {
        let unit = if l.is_vi() { "tr" } else { "M" };
        format!("{}{unit}", short(n / MILLION, l))
    } else if n >= THOUSAND {
        format!("{}k", short(n / THOUSAND, l))
    } else {
        group(n, l)
    }
}

/// `4.8`, `4,8`
#[must_use]
pub fn format_rating(n: f64, locale: &MoneyLocale) -> String {
    with_comma(to_fixed(n, 1), *locale)
}

fn with_comma(text: String, locale: MoneyLocale) -> String {
    if locale.is_vi() {
        text.replacen('.', ",", 1)
    } else {
        text
    }
}

/// `-12%`, and `-50%+` from half the price on. `None` where the price has not fallen by one percent.
#[must_use]
pub fn drop_percent(from: f64, to: f64) -> Option<String> {
    // Not a number is no price before, but passes as the price after.
    if from.is_nan() || from <= 0.0 || to >= from {
        return None;
    }
    let ratio = 1.0 - to / from;
    // Before rounding: 49.6 % is not "at least half".
    if ratio >= 0.5 {
        return Some("-50%+".to_owned());
    }
    let percent = round(ratio * 100.0);
    if percent < 1.0 {
        None
    } else {
        Some(format!("-{}%", to_string(percent)))
    }
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The digits of a typed text as one number, 0 without any.
#[must_use]
pub fn parse_vnd(s: &str) -> f64 {
    let digits = digits(s);
    if digits.is_empty() {
        0.0
    } else {
        parse_int(&digits, Some(10))
    }
}

/// The digits of a typed text, grouped; empty without any.
#[must_use]
pub fn group_vnd(input: &str, locale: &MoneyLocale) -> String {
    let digits = digits(input);
    if digits.is_empty() {
        digits
    } else {
        group(parse_int(&digits, Some(10)), *locale)
    }
}

/// One decimal, none if it is a zero.
fn short(n: f64, locale: MoneyLocale) -> String {
    let rounded = round(n * 10.0) / 10.0;
    let text = if rounded.fract() == 0.0 {
        to_string(rounded)
    } else {
        to_fixed(rounded, 1)
    };
    with_comma(text, locale)
}

/// The label of a map pin: `850K`, `51M`, `1.2B`; `500k`, `51tr`, `1,2 tỷ`.
#[must_use]
pub fn compact_price(n: f64, locale: &MoneyLocale) -> String {
    let l = *locale;
    let (billions, millions, thousands) = match l {
        MoneyLocale::En => ("B", "M", "K"),
        MoneyLocale::Vi => (" tỷ", "tr", "k"),
    };
    if n >= BILLION {
        format!("{}{billions}", short(n / BILLION, l))
    } else if n >= MILLION {
        format!("{}{millions}", short(n / MILLION, l))
    } else if n >= THOUSAND {
        format!("{}{thousands}", to_string(round(n / THOUSAND)))
    } else {
        group(n, l)
    }
}

/// `8.2M–9.6M đ`, `8,2tr–9,6tr`, `1,2 tỷ–1,5 tỷ đ`; one figure where both ends read the same.
#[must_use]
pub fn compact_vnd_range(lo: f64, hi: f64, locale: &MoneyLocale) -> String {
    let (low, high) = (compact_price(lo, locale), compact_price(hi, locale));
    let range = if low == high {
        low
    } else {
        format!("{low}–{high}")
    };
    if !locale.is_vi() || hi >= BILLION {
        format!("{range} đ")
    } else {
        range
    }
}

/// `95 billion đ`, `95 tỷ đ`
#[must_use]
pub fn huge_vnd(n: f64, lang: &str) -> String {
    if let Some(written) = portable_compact(lang, n, true) {
        return format!("{written} đ");
    }
    let locale = money_locale(lang);
    let unit = if locale.is_vi() { "tỷ" } else { "billion" };
    format!("{} {unit} đ", group(n / BILLION, locale))
}

/// A card's price: `8.5M đ`, `8,5 triệu` (without a đ, as the market writes it), and [`huge_vnd`] from a tỷ on.
#[must_use]
pub fn compact_vnd(n: f64, lang: &str) -> String {
    if n >= BILLION {
        return huge_vnd(n, lang);
    }
    if let Some(written) = portable_compact(lang, n, false) {
        return format!("{written} đ");
    }
    let locale = money_locale(lang);
    let millions = group(n / MILLION, locale);
    match locale {
        MoneyLocale::En => format!("{millions}M đ"),
        MoneyLocale::Vi => format!("{millions} triệu"),
    }
}

/// An amount in words, one decimal: `12 million đ`, `12 triệu đ`. Empty for 0.
#[must_use]
pub fn vnd_words(n: f64, lang: &str) -> String {
    if n == 0.0 || n.is_nan() {
        return String::new();
    }
    let locale = money_locale(lang);
    let (unit, en, vi) = if n >= BILLION {
        (BILLION, "billion", "tỷ")
    } else if n >= MILLION {
        (MILLION, "million", "triệu")
    } else if n >= THOUSAND {
        (THOUSAND, "thousand", "nghìn")
    } else {
        return format!("{} đ", group(n, locale));
    };
    let word = if locale.is_vi() { vi } else { en };
    format!("{} {word} đ", short(n / unit, locale))
}

/// [`compact_vnd`] is exact to this: a thousand đồng, a million from a tỷ on.
#[must_use]
pub fn compact_vnd_step(n: f64) -> f64 {
    if n >= BILLION { MILLION } else { THOUSAND }
}

/// The price of a card, the struck one before it, and what it is per.
#[derive(Clone, Debug)]
pub struct CompactPair<'a> {
    pub price: f64,
    pub prev_price: Option<f64>,
    pub price_unit: Option<&'a str>,
}

impl CompactPair<'_> {
    /// The price before, if the card strikes it.
    fn dropped_from(&self) -> Option<f64> {
        self.prev_price
            .filter(|before| drop_percent(*before, self.price).is_some())
    }

    fn is_rate(&self) -> bool {
        price_unit_suffix(self.price_unit).is_some()
    }
}

/// From which amount on both prices of a pair are written short, where a sale price keeps every digit.
#[must_use]
pub fn rate_compact_above(p: &CompactPair<'_>) -> f64 {
    if p.is_rate() && p.price >= RATE_COMPACT_VND {
        return RATE_COMPACT_VND;
    }
    let from_huge = p.dropped_from().is_some_and(|before| before >= HUGE_VND);
    if from_huge && p.price >= BILLION {
        BILLION
    } else {
        HUGE_VND
    }
}

/// The same for a card or a row: a sale price of a million or more is short too, but only if nothing is rounded away.
#[must_use]
pub fn card_compact_above(p: &CompactPair<'_>) -> f64 {
    if p.is_rate() || p.price < RATE_COMPACT_VND {
        return rate_compact_above(p);
    }
    let exact = |n: f64| n % compact_vnd_step(n) == 0.0;
    if exact(p.price) && p.dropped_from().is_none_or(exact) {
        RATE_COMPACT_VND
    } else {
        rate_compact_above(p)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use js_compat::number::from_text;
    use serde_json::Value;

    use super::*;

    fn answer(case: &[Value]) -> Option<String> {
        let text = |at: usize| case[at].as_str().unwrap();
        let n = |at: usize| from_text(text(at));
        let l = |at: usize| money_locale(text(at));
        let pair = || CompactPair {
            price: n(1),
            prev_price: case[2].as_str().map(from_text),
            price_unit: case[3].as_str(),
        };
        Some(match text(0) {
            "locale" => match l(1) {
                MoneyLocale::En => "en".to_owned(),
                MoneyLocale::Vi => "vi".to_owned(),
            },
            "iso" => format_vnd_iso(n(1)),
            "step" => to_string(compact_vnd_step(n(1))),
            "full" => format_money_full(n(1), text(2), l(3)),
            "int" => format_integer(n(1), &l(2)),
            "usd" => format_usd_cents(n(1), &l(2)),
            "count" => format_count(n(1), &l(2)),
            "rating" => format_rating(n(1), &l(2)),
            "price" => compact_price(n(1), &l(2)),
            "huge" => huge_vnd(n(1), text(2)),
            "vnd" => compact_vnd(n(1), text(2)),
            "words" => vnd_words(n(1), text(2)),
            "drop" => return drop_percent(n(1), n(2)),
            "range" => compact_vnd_range(n(1), n(2), &l(3)),
            "rate" => to_string(rate_compact_above(&pair())),
            "card" => to_string(card_compact_above(&pair())),
            "parse" => to_string(parse_vnd(text(1))),
            "group" => group_vnd(text(1), &l(2)),
            other => panic!("{other}"),
        })
    }

    fn compare(recorded: &str) -> usize {
        compare_all(&recorded.lines().collect::<Vec<_>>())
    }

    fn compare_all(lines: &[&str]) -> usize {
        let wrong: Vec<String> = lines
            .iter()
            .filter_map(|line| {
                let case: Vec<Value> = serde_json::from_str(line).unwrap();
                let got = answer(&case);
                (got.as_deref() != case.last().unwrap().as_str()).then(|| format!("{line} {got:?}"))
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "{}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
        lines.len()
    }

    #[test]
    fn answers_as_typescript() {
        let seen = compare(include_str!("../tests/fixtures/shared-lib-67-vnd.jsonl"))
            + compare(include_str!(
                "../tests/fixtures/shared-lib-67-vnd-pairs.jsonl"
            ));
        assert!(seen > 2500, "{seen}");
    }

    /// A deliberate difference: TypeScript has `0 đ` and `1.25 លាន đ`.
    #[test]
    fn below_the_portable_words_it_is_english() {
        assert_eq!(compact_vnd(0.0, "km"), "0M đ");
        assert_eq!(huge_vnd(1_250_000.0, "km"), "0.001 billion đ");
        assert_eq!(compact_vnd(1_250_000.0, "km"), "1.25 លាន đ");
    }

    /// `ENO_LIB67_FULL`: the unpacked `oracle/full/vnd.jsonl.gz`.
    #[test]
    #[ignore = "needs the full recording"]
    fn the_full_recording() {
        let path = std::env::var("ENO_LIB67_FULL").unwrap();
        let recorded = std::fs::read_to_string(path).unwrap();
        let lines: Vec<&str> = recorded.lines().collect();
        let seen: usize = std::thread::scope(|threads| {
            let parts = lines.chunks(lines.len().div_ceil(4));
            let parts: Vec<_> = parts
                .map(|part| threads.spawn(|| compare_all(part)))
                .collect();
            parts.into_iter().map(|part| part.join().unwrap()).sum()
        });
        assert_eq!(seen, lines.len());
        println!("{seen} cases");
    }
}
