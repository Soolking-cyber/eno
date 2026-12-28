//! The first pay figure a post states, as whole VND per unit.

use std::cell::LazyCell;

use js_compat::number::{from_text, round};
use js_compat::text::{trim, utf16_truncate};

use super::pattern::{Pattern, Units, after, before, cut, group};
use super::requirements::Clauses;
use super::{Pay, PayUnit, USD_VND, patterns as p};

static UNITS: [(&Pattern, PayUnit); 4] = [
    (&p::UNIT_HOUR, PayUnit::Hour),
    (&p::UNIT_SESSION, PayUnit::Session),
    (&p::UNIT_DAY, PayUnit::Day),
    (&p::UNIT_MONTH, PayUnit::Month),
];

/// Where the words of a pattern stand in the whole text, looked for once: a post can hold thousands of figures in one clause.
/// Only for words without digits, "$" and "usd", so that none runs into a figure.
struct Words {
    pattern: &'static Pattern,
    found: Vec<(usize, usize)>,
}

impl Words {
    /// Longer than any word looked for.
    const LONGEST: usize = 24;

    fn of(pattern: &'static Pattern, t: &Units) -> Self {
        let found = pattern.all(t).map(|m| (m.start(), m.end())).collect();
        Self { pattern, found }
    }

    /// Where the last one in `t.slice(from, at)` starts. `from`: the start of a clause or of a word; `at`: the start of a figure.
    fn last(&self, t: &Units, from: usize, at: usize) -> Option<usize> {
        // "bonus5tr": the slice ends the word, the whole text does not.
        let tail = cut(t, from.max(at.saturating_sub(Self::LONGEST)), at);
        let cut_off = self.pattern.all(tail).last();
        if let Some(m) = cut_off.filter(|m| m.end() == tail.len()) {
            return Some(at - tail.len() + m.start());
        }
        let ahead = self.found.partition_point(|(_, end)| *end <= at);
        let (start, _) = self.found.get(ahead.checked_sub(1)?)?;
        (*start >= from).then_some(*start)
    }
}

struct PayWords {
    benefit: Words,
    pay: Words,
    total: Words,
}

impl PayWords {
    fn of(t: &Units) -> Self {
        Self {
            benefit: Words::of(&p::BENEFIT_WORD, t),
            pay: Words::of(&p::PAY_WORD, t),
            total: Words::of(&p::TOTAL_WORD, t),
        }
    }

    /// Whether the figure at `at` is a benefit's ("Accommodation allowance: 2,000,000 VND/month"): a benefit word in its clause, nearer
    /// before it than any pay word, that is neither joined to a pay word ("Salary + bonus: 20M") nor followed by a total.
    fn benefit_figure(&self, t: &Units, clauses: &Clauses, at: usize) -> bool {
        let (from, _) = clauses.around(at, at);
        let Some(benefit) = self.benefit.last(t, from, at) else {
            return false;
        };
        // Looked for across an abbreviation's full stop, so not only in the clause.
        let window = at.saturating_sub(60);
        let packaged = || {
            p::PACKAGE
                .all(cut(t, window, at))
                .any(|m| window + m.end() >= benefit)
        };
        self.pay.last(t, from, at).is_none_or(|pay| benefit > pay)
            && self.total.last(t, benefit, at).is_none()
            && !packaged()
    }
}

fn is_grouped(raw: &Units) -> bool {
    p::GROUPED.test(raw)
}

fn number(raw: &Units, magnitude: &str, usd: bool) -> Option<f64> {
    let text = String::from_utf16_lossy(raw);
    // "1.200.000" is grouped, "1,5" a decimal.
    let n = if is_grouped(raw) {
        from_text(&text.replace(['.', ','], ""))
    } else {
        from_text(&text.replacen(',', ".", 1))
    };
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    let magnitude: Vec<u16> = magnitude.encode_utf16().collect();
    let times = if p::MILLION.test(&magnitude) {
        1e6
    } else if p::THOUSAND.test(&magnitude) {
        1e3
    } else {
        1.0
    };
    let v = n * times;
    #[expect(clippy::cast_precision_loss, reason = "26,000")]
    let rate = USD_VND as f64;
    Some(round(if usd { v * rate } else { v }))
}

/// `readPay`. Without a unit the size decides: 5 million or more is a month, 50,000 to 2 million an hour.
pub fn read_pay(t: &Units, clauses: &Clauses) -> Option<Pay> {
    let words = LazyCell::new(|| PayWords::of(t));
    p::MONEY.all(t).find_map(|m| {
        let (at, end) = (m.start(), m.end());
        let whole = cut(t, at, end);
        let units_of = |i| m.group(i).map(|r| cut(t, r.start, r.end));
        let is_there = |i: usize| m.group(i).is_some();
        // The magnitude and the currency of a range may stand on either end.
        let usd = is_there(1)
            || is_there(8)
            || [5, 12]
                .into_iter()
                .filter_map(units_of)
                .any(|currency| p::USD_SIGN.test(currency));
        let (first, second) = (group(t, &m, 3), group(t, &m, 10));
        let mag1 = first.as_deref().or(second.as_deref()).unwrap_or("");
        let mag2 = second.as_deref().or(first.as_deref()).unwrap_or("");
        let range = is_there(7);
        let (low, high) = (units_of(2)?, units_of(9));
        let mut a = number(low, mag1, usd)?;
        let b = if range { number(high?, mag2, usd)? } else { a };
        // A figure that starts with 0 is a phone.
        if [Some(low), high]
            .into_iter()
            .flatten()
            .any(|n| p::PHONE_START.test(n))
        {
            return None;
        }
        // "40-45,000,000": the low end shares the zeros that keep it at or below the high end, and within 20 times of it.
        if range && !usd && a < 10_000.0 && high.is_some_and(is_grouped) {
            let zeros = [1e6, 1e3]
                .into_iter()
                .find(|z| a * z <= b && a * z * 20.0 >= b);
            a *= zeros.unwrap_or(1.0);
        }
        let dong = p::DONG.test(whole);
        let around = cut(t, at.saturating_sub(40), end + 40);
        // A bare small number with nothing about money near it is a time, an age, a count.
        if !usd && mag1.is_empty() && mag2.is_empty() && !dong && !p::PAY_CUE.test(around) {
            return None;
        }
        if a < 10_000.0 && !usd {
            return None;
        }
        let next = after(t, end, 24);
        // A bare "m" is also metres: pay only beside a pay word or a unit, never before a word of distance.
        if (mag1 == "m" || mag2 == "m") && !usd && !dong {
            let paid = || {
                p::PAY_BEFORE.test(before(t, at, 30))
                    || UNITS
                        .iter()
                        .any(|(pattern, unit)| *unit != PayUnit::Session && pattern.test(next))
            };
            if p::DISTANCE_AFTER.test(next) || !paid() {
                return None;
            }
        }
        let (lo, hi) = (a.min(b), a.max(b));
        let unit = match UNITS.iter().find(|(pattern, _)| pattern.test(next)) {
            Some((_, unit)) => *unit,
            None if hi >= 5e6 => PayUnit::Month,
            None if (5e4..=2e6).contains(&hi) => PayUnit::Hour,
            None => return None,
        };
        // Outside the market it is a misread: a part of a phone, a year, a code.
        let market = match unit {
            PayUnit::Month => 3e6..=3e8,
            PayUnit::Day => 1e5..=1e7,
            _ => 5e4..=5e6,
        };
        if !market.contains(&hi) {
            return None;
        }
        // Asked last: most figures of a post are none of its pay.
        if words.benefit_figure(t, clauses, at) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "whole and at most 300 million"
        )]
        let (min, max) = (lo as i64, hi as i64);
        let text = utf16_truncate(trim(&String::from_utf16_lossy(whole)), 40);
        Some(Pay {
            min,
            max,
            unit,
            text,
        })
    })
}
