//! Number text, rounding and parsing.

use crate::text::trim_start;

/// `String(n)`.
#[must_use]
pub fn to_string(n: f64) -> String {
    ryu_js::Buffer::new().format(n).to_owned()
}

/// `Math.round(n)`: halves go up, so -2.5 is -2 and not -3.
#[must_use]
pub fn round(n: f64) -> f64 {
    let floor = n.floor();
    let rounded = if n - floor >= 0.5 { floor + 1.0 } else { floor };
    if rounded == 0.0 {
        rounded.copysign(n)
    } else {
        rounded
    }
}

/// `n.toFixed(digits)`. JavaScript throws above 100 digits; this stops at 100.
#[must_use]
pub fn to_fixed(n: f64, digits: u8) -> String {
    if !n.is_finite() || n.abs() >= 1e21 {
        return to_string(n);
    }
    let rounded = Decimal::exact(n).rounded(i32::from(digits.min(100)));
    let sign = if n < 0.0 { "-" } else { "" };
    format!("{sign}{}", rounded.plain(usize::from(digits.min(100))))
}

/// `n.toPrecision(digits)`. JavaScript throws outside 1..=100; this clamps.
#[must_use]
pub fn to_precision(n: f64, digits: u8) -> String {
    if !n.is_finite() {
        return to_string(n);
    }
    let precision = i32::from(digits.clamp(1, 100));
    let decimal = Decimal::exact(n);
    let rounded = decimal.rounded(precision - decimal.point);
    let point = if rounded.digits.is_empty() {
        1
    } else {
        rounded.point
    };
    let sign = if n < 0.0 { "-" } else { "" };
    let exponent = point - 1;
    if exponent < -6 || exponent >= precision {
        let mut all = rounded.text();
        all.extend(std::iter::repeat_n(
            '0',
            usize::try_from(precision)
                .unwrap_or(0)
                .saturating_sub(all.len()),
        ));
        let (first, rest) = all.split_at(1);
        let dot = if rest.is_empty() { "" } else { "." };
        let plus = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{first}{dot}{rest}e{plus}{}", exponent.abs());
    }
    format!(
        "{sign}{}",
        rounded.plain(usize::try_from(precision - point).unwrap_or(0))
    )
}

/// `n.toString(radix)` for a whole number, radix 2 to 36.
#[must_use]
pub fn integer_to_radix(n: u64, radix: u32) -> String {
    let base = u64::from(radix.clamp(2, 36));
    let mut left = n;
    let mut reversed = Vec::new();
    loop {
        let digit = u32::try_from(left % base).unwrap_or(0);
        reversed.push(char::from_digit(digit, 36).unwrap_or('0'));
        left /= base;
        if left == 0 {
            return reversed.iter().rev().collect();
        }
    }
}

/// `Number(s)` for text: empty is 0, anything that is not wholly a number is NaN.
#[must_use]
pub fn from_text(s: &str) -> f64 {
    let s = crate::text::trim(s);
    if s.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = s.strip_prefix(prefix) {
            return if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                f64::NAN
            } else {
                whole(digits, radix)
            };
        }
    }
    let length = decimal_prefix(s);
    if length == s.len() {
        decimal(s)
    } else {
        f64::NAN
    }
}

/// `parseFloat(s)`: the longest number the text starts with, else NaN.
#[must_use]
pub fn parse_float(s: &str) -> f64 {
    let s = trim_start(s);
    decimal(&s[..decimal_prefix(s)])
}

/// `parseInt(s, radix)`; `None` is `parseInt(s)`, which reads `0x` as hexadecimal and everything else as decimal.
/// Exact to 2^53 in any radix, and to the nearest double beyond it in radix 10.
#[must_use]
pub fn parse_int(s: &str, radix: Option<u32>) -> f64 {
    let radix = radix.filter(|r| *r != 0);
    let s = trim_start(s);
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let hex = if matches!(radix, None | Some(16)) {
        s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
    } else {
        None
    };
    let (digits, radix) = match hex {
        Some(rest) => (rest, 16),
        None => (s, radix.unwrap_or(10)),
    };
    if !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    let end = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    if end == 0 {
        return f64::NAN;
    }
    let value = whole(&digits[..end], radix);
    if negative { -value } else { value }
}

fn whole(digits: &str, radix: u32) -> f64 {
    if radix == 10 {
        return digits.parse().unwrap_or(f64::NAN);
    }
    digits
        .chars()
        .filter_map(|c| c.to_digit(radix))
        .fold(0.0, |sum, d| sum * f64::from(radix) + f64::from(d))
}

/// The length of the decimal literal `s` starts with (`Infinity` included), 0 for none. Rust's own parser also takes
/// "inf" and "nan", which JavaScript does not.
fn decimal_prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let digits_from = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let sign = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    if s[sign..].starts_with("Infinity") {
        return sign + "Infinity".len();
    }
    let before = digits_from(sign);
    let mut end = sign + before;
    let mut after = 0;
    if b.get(end) == Some(&b'.') {
        after = digits_from(end + 1);
        if before + after > 0 {
            end += 1 + after;
        }
    }
    if before + after == 0 {
        return 0;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let exponent_sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits_from((end + 1 + exponent_sign).min(b.len()));
        if exponent > 0 {
            end += 1 + exponent_sign + exponent;
        }
    }
    end
}

fn decimal(literal: &str) -> f64 {
    literal.parse().unwrap_or(f64::NAN)
}

/// A positive number as decimal digits: 0.d1d2d3… × 10^point, no trailing zeros; no digits at all is zero.
pub(crate) struct Decimal {
    digits: Vec<u8>,
    point: i32,
}

impl Decimal {
    /// Every digit of the double's exact value (`toFixed` and `toPrecision` round this).
    fn exact(n: f64) -> Self {
        // 767 significant digits is the most a double needs.
        Self::from_text(&format!("{:.766e}", n.abs()))
    }

    /// The shortest digits that read back as the same double (`Intl.NumberFormat` rounds these).
    pub(crate) fn shortest(n: f64) -> Self {
        // Not Rust's own shortest digits: where two are equally near, Rust prints 923560061828255.3 and JavaScript .2.
        Self::from_text(&to_string(n.abs()))
    }

    fn from_text(text: &str) -> Self {
        let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits: Vec<u8> = whole
            .bytes()
            .chain(fraction.bytes())
            .map(|b| b - b'0')
            .collect();
        let zeros = digits.iter().take_while(|d| **d == 0).count();
        let point = i32::try_from(whole.len()).unwrap_or(0) - i32::try_from(zeros).unwrap_or(0)
            + exponent.parse::<i32>().unwrap_or(0);
        Self {
            digits: digits[zeros..].to_vec(),
            point,
        }
        .trimmed()
    }

    fn trimmed(mut self) -> Self {
        while self.digits.last() == Some(&0) {
            self.digits.pop();
        }
        self
    }

    /// Rounded to `places` after the decimal point, halves away from zero.
    pub(crate) fn rounded(&self, places: i32) -> Self {
        let Ok(keep) = usize::try_from(self.point + places) else {
            return Self {
                digits: Vec::new(),
                point: 1,
            };
        };
        let Some(&next) = self.digits.get(keep) else {
            return Self {
                digits: self.digits.clone(),
                point: self.point,
            };
        };
        let mut digits = self.digits[..keep].to_vec();
        let mut point = self.point;
        if next >= 5 {
            let mut at = keep;
            loop {
                if at == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                at -= 1;
                if digits[at] < 9 {
                    digits[at] += 1;
                    break;
                }
                digits[at] = 0;
            }
        }
        Self { digits, point }.trimmed()
    }

    fn text(&self) -> String {
        self.digits.iter().map(|d| char::from(b'0' + d)).collect()
    }

    /// The digits before and after the decimal point, without padding: ("0", "05") for 0.05.
    pub(crate) fn split(&self) -> (String, String) {
        let all = self.text();
        if all.is_empty() {
            return ("0".to_owned(), String::new());
        }
        match usize::try_from(self.point) {
            Ok(0) | Err(_) => (
                "0".to_owned(),
                "0".repeat(usize::try_from(-self.point).unwrap_or(0)) + &all,
            ),
            Ok(point) if point >= all.len() => {
                (all.clone() + &"0".repeat(point - all.len()), String::new())
            }
            Ok(point) => (all[..point].to_owned(), all[point..].to_owned()),
        }
    }

    fn plain(&self, places: usize) -> String {
        let (whole, fraction) = self.split();
        if places == 0 {
            whole
        } else {
            format!("{whole}.{fraction:0<places$}")
        }
    }
}
