//! An outline as Postgres writes it, read without building a tree: a page needs dozens of them, each some hundred corners long.

use js_compat::number;

use crate::outline::{Area, area_of, circle};

/// A row of "GeoBoundary".
#[derive(Clone, Debug)]
pub struct Stored {
    pub key: String,
    /// `geojson::text`; none for an area OpenStreetMap has no outline of.
    pub text: Option<String>,
    pub found: bool,
}

impl Stored {
    /// The outline as `JSON.stringify` writes it.
    #[must_use]
    pub fn json(&self) -> String {
        self.text.as_deref().map_or("null".to_owned(), compact)
    }

    /// The circle on a map, if there is an outline and it can be drawn.
    #[must_use]
    pub fn area(&self) -> Option<Area> {
        let text = self.text.as_deref().filter(|_| self.found)?;
        plain_area(text).unwrap_or_else(|| area_of(&js_compat::json::parse(text).ok()?))
    }
}

/// What nearly every outline is: rings of pairs of ordinary numbers. None if this one is something else.
fn plain_area(text: &str) -> Option<Option<Area>> {
    // The keys of a `jsonb` object are kept shortest first.
    let text = text.strip_prefix(r#"{"type": ""#)?;
    let (kind, text) = text.split_once(r#"", "coordinates": "#)?;
    let mut rest = Scan(text.strip_suffix('}')?.as_bytes());
    let polygons = match kind {
        "Polygon" => vec![rest.list(Scan::ring)?],
        "MultiPolygon" => rest.list(|rest| rest.list(Scan::ring))?,
        _ => return None,
    };
    if !rest.0.is_empty() {
        return None;
    }
    let outer = polygons
        .into_iter()
        .filter_map(|polygon| polygon.into_iter().next());
    Some(circle(outer.filter(|ring| ring.len() >= 4).collect()))
}

type Ring = Vec<(f64, f64)>;

/// What is left to read. Every step gives None at anything it does not expect.
struct Scan<'a>(&'a [u8]);

impl Scan<'_> {
    fn take(&mut self, text: &[u8]) -> Option<()> {
        self.0 = self.0.strip_prefix(text)?;
        Some(())
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        self.take(b"[")?;
        if self.take(b"]").is_some() {
            return Some(Vec::new());
        }
        let mut out = Vec::new();
        loop {
            out.push(item(self)?);
            if self.take(b", ").is_none() {
                self.take(b"]")?;
                return Some(out);
            }
        }
    }

    fn ring(&mut self) -> Option<Ring> {
        self.list(|pair| {
            pair.take(b"[")?;
            let x = pair.number()?;
            pair.take(b", ")?;
            let y = pair.number()?;
            pair.take(b"]")?;
            Some((x, y))
        })
    }

    fn number(&mut self) -> Option<f64> {
        let number = Number::at(self.0);
        let (text, rest) = self.0.split_at(number.length);
        self.0 = rest;
        if let Some(value) = number.exact() {
            return Some(value);
        }
        std::str::from_utf8(text).ok()?.parse().ok()
    }
}

/// A number's text, looked at once.
struct Number {
    length: usize,
    /// All digits as one whole number, and how many of them come after the point.
    digits: u64,
    count: usize,
    decimals: usize,
    point: bool,
    /// A sign or an exponent.
    other: bool,
    last: u8,
}

impl Number {
    fn at(text: &[u8]) -> Self {
        let mut n = Self {
            length: 0,
            digits: 0,
            count: 0,
            decimals: 0,
            point: false,
            other: false,
            last: 0,
        };
        for &byte in text {
            match byte {
                b'0'..=b'9' => {
                    n.digits = n
                        .digits
                        .wrapping_mul(10)
                        .wrapping_add(u64::from(byte - b'0'));
                    n.count += 1;
                    n.decimals += usize::from(n.point);
                }
                b'.' => n.point = true,
                b'-' | b'+' | b'e' | b'E' => n.other = true,
                _ => break,
            }
            n.last = byte;
            n.length += 1;
        }
        n
    }

    /// Up to 15 digits fit a double, and so does the power of ten: one division gives the nearest double, as any parser does.
    #[allow(clippy::cast_precision_loss)]
    fn exact(&self) -> Option<f64> {
        const POWERS: [f64; 16] = [
            1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
        ];
        let plain = !self.other && (1..=15).contains(&self.count);
        plain.then(|| self.digits as f64 / POWERS[self.decimals])
    }

    /// Whether JavaScript would write it with the same characters: not with a zero at the end, and not when it is so small that
    /// it gets an exponent.
    fn shortest(&self) -> bool {
        !self.other
            && (1..=15).contains(&self.count)
            && (!self.point || (self.last != b'0' && self.decimals <= 6 + self.magnitude()))
    }

    /// One less than the digits without leading zeros: tells `0.0000001` from `106.6900001`.
    fn magnitude(&self) -> usize {
        self.digits.checked_ilog10().map_or(0, |n| n as usize)
    }
}

/// The text of a `jsonb` value as JavaScript would write it again: no spaces, and numbers in their shortest form.
fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    // What lies between `from` and `at` is copied as it is.
    let (mut from, mut at) = (0, 0);
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'"' => at += string_length(&bytes[at..]),
            b' ' => {
                out.push_str(&text[from..at]);
                at += 1;
                from = at;
            }
            b'-' | b'0'..=b'9' => {
                let number = Number::at(&bytes[at..]);
                let end = at + number.length;
                if !number.shortest() {
                    out.push_str(&text[from..at]);
                    let value = text[at..end].parse().unwrap_or(f64::NAN);
                    out.push_str(&number::to_string(value));
                    from = end;
                }
                at = end;
            }
            // Punctuation and the letters of true, false and null.
            _ => at += 1,
        }
    }
    out.push_str(&text[from..]);
    out
}

/// A string from its first quote to its last. Postgres escapes the same characters as JavaScript.
fn string_length(text: &[u8]) -> usize {
    let mut escaped = false;
    for (at, byte) in text.iter().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_value_is_written_as_javascript_writes_it() {
        let random = (0..20_000_u64).map(|i| {
            let digits = i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (i % 60);
            let (whole, decimals) = (digits >> 40, i % 14);
            format!(
                "[{whole}.{:0width$}, 0.{digits}, {digits}]",
                digits % 10_u64.pow(12),
                width = decimals as usize
            )
        });
        for text in random {
            let value = js_compat::json::parse(&text).unwrap();
            assert_eq!(
                compact(&text),
                js_compat::json::stringify(&value).unwrap(),
                "{text}"
            );
            for number in text.trim_matches(['[', ']']).split(", ") {
                let parsed = Scan(number.as_bytes()).number().unwrap();
                assert_eq!(
                    parsed.to_bits(),
                    number.parse::<f64>().unwrap().to_bits(),
                    "{number}"
                );
            }
        }
        for text in [
            "null",
            r#"{"type": "Polygon", "coordinates": [[[106.69, 10.7700000], [106.74300000000001, 10.802999999999999], [0, -0.0]]]}"#,
            r#"{"a b": "x, y: \"z\" \\", "ü": [true, false, null, {}, [], " "], "\n\u001f": "Quận 1"}"#,
            "[1, 10, 100.50, -10, -0.5, 0.5, 0.000001, 0.0000001, 0.00000012, 123456789012345678901234567890, 1000000000000000000000]",
            "[105.94999999999999, 105.949999999999990001, 999999999999999, 9999999999999999, -106.123456789012345, 0.1234567890123456789]",
            "[-0.000001, -0.00000123, 1e5, 1E-7, 12.0]",
        ] {
            let value = js_compat::json::parse(text).unwrap();
            assert_eq!(compact(text), js_compat::json::stringify(&value).unwrap());
        }
    }

    #[test]
    fn the_quick_reading_of_an_outline_gives_the_same_circle() {
        let ring = "[[106.69, 10.77], [106.74300000000001, 10.77], [106.7, 10.802999999999999], [106.69, 10.77]]";
        let small = "[[106.69, 10.77], [106.74, 10.77]]";
        let mut plain = 0;
        for text in [
            format!(r#"{{"type": "Polygon", "coordinates": [{ring}]}}"#),
            format!(r#"{{"type": "Polygon", "coordinates": [{ring}, {small}]}}"#),
            format!(r#"{{"type": "Polygon", "coordinates": [{small}, {ring}]}}"#),
            format!(r#"{{"type": "MultiPolygon", "coordinates": [[{ring}], [{small}], [], [{ring}, {ring}]]}}"#),
            r#"{"type": "Polygon", "coordinates": []}"#.to_owned(),
            r#"{"type": "Polygon", "coordinates": [[[106.69, 10.77, 3], [106.7, 10.7], [106.8, 10.9], [106.69, 10.77]]]}"#.to_owned(),
            format!(r#"{{"type": "Polygon", "coordinates": [{ring}, null]}}"#),
            r#"{"type": "Point", "coordinates": [106.69, 10.77]}"#.to_owned(),
            r#"{"id": 1, "type": "Polygon", "coordinates": []}"#.to_owned(),
        ] {
            let slow = area_of(&js_compat::json::parse(&text).unwrap());
            let quick = plain_area(&text);
            assert!(quick.is_none_or(|quick| quick == slow), "{text}");
            plain += usize::from(quick.is_some());
        }
        assert_eq!(plain, 5);
    }
}
