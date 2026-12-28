//! `src/lib/coffee-prices.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.

use js_compat::{
    date::{time_clip, to_iso_string},
    text::utf16_truncate,
};
use serde::Serialize;

pub const ENO_TRADING_SELLER_ID: &str = "98d8c622-777a-4852-856b-9200a1474ae6";
pub const BAG_KG: i64 = 60;
pub const CONTAINER_BAGS: i64 = 320;
/// Days of history a series shows unless the caller says otherwise.
pub const HISTORY_DAYS: u32 = 90;

/// Ho Chi Minh City is seven hours ahead of UTC all year.
const ICT_MS: f64 = 25_200_000.0;
const DAY_MS: f64 = 86_400_000.0;

/// A row of `PriceChange`. An instant is a JavaScript time value, NaN for an invalid date.
#[derive(Clone, Debug)]
pub struct PriceChange {
    pub old_price: f64,
    pub new_price: f64,
    pub created_at_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DayPrice {
    pub day: String,
    pub price: f64,
}

/// The day in Ho Chi Minh City, `2026-12-25`; `None` where JavaScript throws a `RangeError`.
#[must_use]
pub fn ict_day(ms: f64) -> Option<String> {
    to_iso_string(time_clip(ms) + ICT_MS).map(|iso| utf16_truncate(&iso, 10))
}

/// The start of that day, as the UTC midnight that carries its name.
fn midnight(ms: f64) -> Option<f64> {
    let ms = time_clip(time_clip(ms) + ICT_MS);
    (!ms.is_nan()).then(|| (ms / DAY_MS).floor() * DAY_MS)
}

/// The price at the end of each day in Ho Chi Minh City, from the listing's first day or the start of the window until today. Days before
/// the first change have its old price; `current` counts only where nothing ever changed.
///
/// `None` where JavaScript throws a `RangeError`: `created_at_ms` or `now_ms` is no date.
#[must_use]
pub fn daily_series(
    changes: &[PriceChange],
    current: f64,
    created_at_ms: f64,
    now_ms: f64,
    days: u32,
) -> Option<Vec<DayPrice>> {
    let mut sorted: Vec<(f64, &PriceChange)> = changes
        .iter()
        .map(|c| (time_clip(c.created_at_ms), c))
        .filter(|(at, c)| at.is_finite() && c.old_price.is_finite() && c.new_price.is_finite())
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let today = midnight(now_ms)?;
    let window_start = midnight(time_clip(now_ms) - (f64::from(days) - 1.0) * DAY_MS)?;
    let mut day = midnight(created_at_ms)?.max(window_start);

    let mut price = sorted.first().map_or(current, |(_, c)| c.old_price);
    let mut coming = sorted.iter().peekable();
    let mut series = Vec::new();
    while day <= today {
        let end = day - ICT_MS + DAY_MS;
        while let Some((_, change)) = coming.next_if(|(at, _)| *at < end) {
            price = change.new_price;
        }
        series.push(DayPrice {
            day: utf16_truncate(&to_iso_string(day)?, 10),
            price,
        });
        day += DAY_MS;
    }
    Some(series)
}

/// Whether the price ever moved in the series.
#[must_use]
pub fn has_movement(series: &[DayPrice]) -> bool {
    series.windows(2).any(|pair| pair[0].price != pair[1].price)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CoffeeKind {
    Commercial,
    Specialty,
}

/// Small letters as the flag `i` without `u` compares them: the Kelvin sign and the dotted capital I equal no ASCII letter.
fn small(title: &str) -> String {
    title
        .chars()
        .flat_map(|c| {
            let kept = matches!(c, '\u{212a}' | 'İ').then_some(c);
            let lower = kept.is_none().then(|| c.to_lowercase());
            kept.into_iter().chain(lower.into_iter().flatten())
        })
        .collect()
}

/// `\bword\b` with JavaScript's `\b`, which knows ASCII only: "đhoney" has the word "honey".
fn has_word(text: &str, word: &str) -> bool {
    let in_word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    text.match_indices(word).any(|(at, _)| {
        !in_word(text.as_bytes()[..at].last()) && !in_word(text.as_bytes().get(at + word.len()))
    })
}

#[must_use]
pub fn coffee_kind(title: &str) -> CoffeeKind {
    const WORDS: [&str; 6] = [
        "honey",
        "anaerobic",
        "premium",
        "specialty",
        "speciality",
        "fine robusta",
    ];
    const VIETNAMESE: [&str; 4] = ["mật ong", "yếm khí", "lên men", "đặc sản"];
    let title = small(title);
    if WORDS.iter().any(|word| has_word(&title, word))
        || VIETNAMESE.iter().any(|words| title.contains(words))
    {
        CoffeeKind::Specialty
    } else {
        CoffeeKind::Commercial
    }
}

/// Whether the lot is the beans sorted out of better ones.
#[must_use]
pub fn is_defect_lot(title: &str) -> bool {
    let title = small(title);
    ["defect", "defective", "lỗi"]
        .iter()
        .any(|word| has_word(&title, word))
}

/// The last price less the one `back` days before it; `None` for a series that short.
#[must_use]
pub fn change_over(series: &[DayPrice], back: usize) -> Option<f64> {
    let last = series.len().checked_sub(1)?;
    Some(series[last].price - series[last.checked_sub(back)?].price)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use js_compat::json::stringify;
    use serde_json::{Value, json};

    use super::*;

    /// A date of the recording: milliseconds, or null for an invalid one.
    fn number(v: &Value) -> f64 {
        v.as_f64().unwrap_or(f64::NAN)
    }

    fn series(v: &Value) -> Vec<DayPrice> {
        let price = |v: &Value| DayPrice {
            day: String::new(),
            price: number(v),
        };
        v.as_array().unwrap().iter().map(price).collect()
    }

    fn answer(function: &str, a: &[Value]) -> Value {
        let title = || a[0].as_str().unwrap();
        match function {
            "ictDay" => ict_day(number(&a[0])).map_or(json!("RangeError"), Value::from),
            "dailySeries" => {
                let changes: Vec<PriceChange> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| PriceChange {
                        old_price: number(&c[0]),
                        new_price: number(&c[1]),
                        created_at_ms: number(&c[2]),
                    })
                    .collect();
                let days = u32::try_from(a[4].as_u64().unwrap()).unwrap();
                daily_series(&changes, number(&a[1]), number(&a[2]), number(&a[3]), days)
                    .map_or(json!("RangeError"), |s| stringify(&s).unwrap().into())
            }
            "hasMovement" => has_movement(&series(&a[0])).into(),
            "changeOver" => {
                let back = usize::try_from(a[1].as_u64().unwrap()).unwrap();
                json!(change_over(&series(&a[0]), back))
            }
            "coffeeKind" => json!(coffee_kind(title())),
            "isDefectLot" => is_defect_lot(title()).into(),
            "constants" => {
                json!([ENO_TRADING_SELLER_ID, BAG_KG, CONTAINER_BAGS, HISTORY_DAYS])
            }
            other => json!(format!("no Rust for {other}")),
        }
    }

    /// Each line of the recording (`w/shared-lib-8/oracle/gen.ts`) is `[function, [arguments], answer]`.
    #[test]
    fn answers_as_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib-8.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let got = answer(case[0].as_str().unwrap(), case[1].as_array().unwrap());
            let same = got == case[2] || (got.is_number() && got.as_f64() == case[2].as_f64());
            assert!(same, "{line}\n  got {got}");
            seen += 1;
        }
        eprintln!("{seen} cases");
        assert!(seen > 100);
    }
}
