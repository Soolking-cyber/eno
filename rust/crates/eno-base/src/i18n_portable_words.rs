//! `src/lib/i18n/portable-words.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//! Words the browser may not have. The tables are CLDR's, exported into `rust/contract/i18n.json`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use js_compat::intl::{Locale, format_number};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Second,
    Minute,
    Hour,
    Day,
    Month,
    Year,
}

#[derive(Debug, Deserialize)]
struct Form {
    n: String,
    #[serde(rename = "1")]
    one: Option<String>,
    #[serde(rename = "2")]
    two: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Ago {
    now: String,
    minute: Form,
    hour: Form,
    day: Form,
    month: Form,
    year: Form,
}

#[derive(Debug, Deserialize)]
struct Scale {
    short: Vec<(f64, String)>,
    long: Vec<(f64, String)>,
    #[serde(default)]
    comma: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Months {
    long: Option<Vec<String>>,
    short: Option<Vec<String>>,
    #[serde(default)]
    year_first: bool,
    year: Option<String>,
    #[serde(default)]
    in_date: bool,
    #[serde(default)]
    month_day: bool,
}

#[derive(Debug, Default, Deserialize)]
struct Words {
    #[serde(rename = "AGO")]
    ago: HashMap<String, Ago>,
    #[serde(rename = "SCALE")]
    scale: HashMap<String, Scale>,
    #[serde(rename = "MONTHS")]
    months: HashMap<String, Months>,
}

#[derive(Debug, Default, Deserialize)]
struct File {
    portable: Words,
}

/// The file is compiled in and a test reads it, so the empty tables are never served.
static WORDS: LazyLock<Words> = LazyLock::new(|| {
    serde_json::from_str::<File>(include_str!("../../../contract/i18n.json"))
        .unwrap_or_else(|error| {
            tracing::error!(%error, "i18n.json");
            File::default()
        })
        .portable
});

/// "4 hours ago" in `lang`, or `None` when `Intl` is the same on both sides. `n` 0 is "now".
#[must_use]
pub fn portable_ago(lang: &str, n: f64, u: Unit) -> Option<String> {
    let w = WORDS.ago.get(lang)?;
    let form = match u {
        Unit::Second => return Some(w.now.clone()),
        Unit::Minute => &w.minute,
        Unit::Hour => &w.hour,
        Unit::Day => &w.day,
        Unit::Month => &w.month,
        Unit::Year => &w.year,
    };
    if n < 1.0 {
        return Some(w.now.clone());
    }
    let own = if n == 1.0 {
        form.one.as_ref()
    } else if n == 2.0 {
        form.two.as_ref()
    } else {
        None
    };
    Some(own.map_or_else(
        || form.n.replacen('#', &js_compat::number::to_string(n), 1),
        Clone::clone,
    ))
}

/// "27.99 លាន" for an amount the scale reaches, or `None`.
#[must_use]
pub fn portable_compact(lang: &str, n: f64, long: bool) -> Option<String> {
    let s = WORDS.scale.get(lang)?;
    let tiers = if long { &s.long } else { &s.short };
    let (from, word) = tiers.iter().find(|(from, _)| n >= *from)?;
    let locale = if s.comma { Locale::Vi } else { Locale::En };
    Some(format!("{}{word}", format_number(n / from, locale, 0, 6)))
}

/// "4 មករា 2026" from plain calendar numbers, or `None` when `Intl` is safe.
#[must_use]
pub fn portable_date(
    lang: &str,
    y: Option<i32>,
    m: u32,
    d: Option<u32>,
    long: bool,
) -> Option<String> {
    let w = WORDS.months.get(lang)?;
    let names = if long {
        w.long.as_ref()
    } else {
        w.short.as_ref().or(w.long.as_ref())
    }?;
    if w.in_date && d.is_none() {
        return None;
    }
    let name = (m as usize)
        .checked_sub(1)
        .and_then(|i| names.get(i))
        .map(String::as_str);
    let y = y.map(|y| y.to_string());
    let d = d.map(|d| d.to_string());
    if w.year_first {
        let parts: Vec<&str> = [y.as_deref(), name, d.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        return Some(parts.join(" "));
    }
    // A month outside 1 to 12 is a missing element: nothing alone, the word "undefined" beside a day or a year.
    if d.is_none() && y.is_none() {
        return name.map(str::to_owned);
    }
    let name = name.unwrap_or("undefined");
    let day = match &d {
        None => name.to_owned(),
        Some(d) if w.month_day && y.is_none() => format!("{name} {d}"),
        Some(d) => format!("{d} {name}"),
    };
    let Some(y) = y else {
        return Some(day);
    };
    let after = if d.is_none() {
        " #"
    } else {
        w.year.as_deref().unwrap_or(" #")
    };
    Some(format!("{day}{}", after.replacen('#', &y, 1)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_i18n-1-portable.jsonl");

    #[test]
    fn answers_as_typescript() {
        let mut seen = 0;
        for line in RECORDED.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            let lang = c["lang"].as_str().unwrap();
            let n = c["n"].as_f64().unwrap_or(f64::NAN);
            let long = c["long"].as_bool().unwrap_or_default();
            let got = match c["f"].as_str().unwrap() {
                "ago" => {
                    let unit = match c["unit"].as_str().unwrap() {
                        "second" => Unit::Second,
                        "minute" => Unit::Minute,
                        "hour" => Unit::Hour,
                        "day" => Unit::Day,
                        "month" => Unit::Month,
                        "year" => Unit::Year,
                        other => panic!("{other}"),
                    };
                    json!(portable_ago(lang, n, unit))
                }
                "compact" => json!(portable_compact(lang, n, long)),
                "date" => json!(portable_date(
                    lang,
                    c["y"].as_i64().map(|y| y as i32),
                    c["m"].as_u64().unwrap() as u32,
                    c["d"].as_u64().map(|d| d as u32),
                    long
                )),
                other => panic!("{other}"),
            };
            assert_eq!(got, c["out"], "{line}");
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
    }
}
