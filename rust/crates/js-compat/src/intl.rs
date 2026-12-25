//! The `Intl` formats the server prints in English and Vietnamese. The other nine languages, compact numbers, units, relative
//! time, display names and word segmentation are not here: see `README.md`.

use crate::date::{Fields, utc_fields};
use crate::number::Decimal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    /// `en-US` for numbers, `en-GB` for dates.
    En,
    /// `vi-VN`.
    Vi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Utc,
    /// `Asia/Ho_Chi_Minh` as UTC+7, true of every instant since 13 June 1975.
    Vietnam,
}

/// `new Intl.NumberFormat(locale, { minimumFractionDigits, maximumFractionDigits }).format(n)`. A bare `toLocaleString()` is
/// `(0, 3)`. Halves of the printed digits go away from zero: 1.005 to two places is 1.01 here and "1.00" from `toFixed`.
#[must_use]
pub fn format_number(n: f64, locale: Locale, min_fraction: u8, max_fraction: u8) -> String {
    let sign = if n.is_sign_negative() && !n.is_nan() {
        "-"
    } else {
        ""
    };
    format!("{sign}{}", magnitude(n, locale, min_fraction, max_fraction))
}

/// `new Intl.NumberFormat(locale, { style: 'currency', currency: 'USD' }).format(dollars)`: `$25.00`, `25,00 US$`.
#[must_use]
pub fn format_usd(dollars: f64, locale: Locale) -> String {
    let sign = if dollars.is_sign_negative() && !dollars.is_nan() {
        "-"
    } else {
        ""
    };
    let amount = magnitude(dollars, locale, 2, 2);
    match locale {
        Locale::En => format!("{sign}${amount}"),
        Locale::Vi => format!("{sign}{amount}\u{a0}US$"),
    }
}

fn magnitude(n: f64, locale: Locale, min_fraction: u8, max_fraction: u8) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return "∞".to_owned();
    }
    let (group, point) = match locale {
        Locale::En => (',', '.'),
        Locale::Vi => ('.', ','),
    };
    let (whole, mut fraction) = Decimal::shortest(n)
        .rounded(i32::from(max_fraction))
        .split();
    while fraction.len() < usize::from(min_fraction) {
        fraction.push('0');
    }
    let mut out = String::with_capacity(whole.len() * 4 / 3 + fraction.len() + 1);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(point);
        out.push_str(&fraction);
    }
    out
}

/// The calendar at an instant in a zone, `None` for an invalid date.
#[must_use]
pub fn fields_in(ms: f64, zone: Zone) -> Option<Fields> {
    utc_fields(match zone {
        Zone::Utc => ms,
        Zone::Vietnam => ms + 7.0 * 3_600_000.0,
    })
}

const EN_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `2026-12-25`: `sv-SE`, or `en-CA` with a 2-digit month and day.
#[must_use]
pub fn iso_day(ms: f64, zone: Zone) -> Option<String> {
    fields_in(ms, zone).map(|f| format!("{:04}-{:02}-{:02}", f.year, f.month + 1, f.day))
}

/// `{ day: 'numeric', month: 'long', year: 'numeric' }`: `25 December 2026`, `25 tháng 12 2026`.
#[must_use]
pub fn long_date(ms: f64, locale: Locale, zone: Zone) -> Option<String> {
    fields_in(ms, zone).map(|f| match locale {
        Locale::En => format!("{} {} {}", f.day, EN_LONG[usize::from(f.month)], f.year),
        Locale::Vi => format!("{} tháng {} {}", f.day, f.month + 1, f.year),
    })
}

/// `{ day: 'numeric', month: 'short' }`: `5 Sept`, `5 thg 9`.
#[must_use]
pub fn short_date(ms: f64, locale: Locale, zone: Zone) -> Option<String> {
    fields_in(ms, zone).map(|f| match locale {
        // The British short form of September has four letters.
        Locale::En => format!(
            "{} {}",
            f.day,
            if f.month == 8 {
                "Sept"
            } else {
                &EN_LONG[usize::from(f.month)][..3]
            }
        ),
        Locale::Vi => format!("{} thg {}", f.day, f.month + 1),
    })
}

/// `en-GB` `{ day: '2-digit', month: '2-digit', year: 'numeric' }`: `05/09/2026`.
#[must_use]
pub fn padded_date(ms: f64, zone: Zone) -> Option<String> {
    fields_in(ms, zone).map(|f| format!("{:02}/{:02}/{}", f.day, f.month + 1, f.year))
}

/// `{ day: 'numeric', month: 'numeric', year: 'numeric' }`: `05/09/2026` in English, `5/9/2026` in Vietnamese.
#[must_use]
pub fn numeric_date(ms: f64, locale: Locale, zone: Zone) -> Option<String> {
    match locale {
        Locale::En => padded_date(ms, zone),
        Locale::Vi => fields_in(ms, zone).map(|f| format!("{}/{}/{}", f.day, f.month + 1, f.year)),
    }
}

/// The visa pack's stamp: `25/12/2026 17:00`.
#[must_use]
pub fn minute_stamp(ms: f64, zone: Zone) -> Option<String> {
    let f = fields_in(ms, zone)?;
    Some(format!(
        "{} {:02}:{:02}",
        padded_date(ms, zone)?,
        f.hour,
        f.minute
    ))
}
