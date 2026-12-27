//! `JSON.stringify` text. A field that is `undefined` in JavaScript is left out: use `skip_serializing_if`, not `null`.

use std::{borrow::Cow, io};

use serde::Serialize;
use serde_json::ser::{Formatter, PrettyFormatter};
use serde_json::{Map, Value};

/// `JSON.stringify(value)`: a price of 12000000.0 prints as 12000000, NaN as null.
///
/// # Errors
/// When the value itself refuses to serialise, for example a map whose keys are not text.
pub fn stringify<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    write(value, Compact)
}

/// `JSON.stringify(value, null, 2)`.
///
/// # Errors
/// As [`stringify`].
pub fn stringify_pretty<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    write(value, Pretty(PrettyFormatter::new()))
}

/// `JSON.parse(text)`, as [`as_javascript`] holds it: the one reader for request bodies, stored JSON and answers of other services.
///
/// Half of an emoji written as an escape (`"\ud83d"`, what a text cut in JavaScript ends in) becomes U+FFFD, which is what JavaScript's
/// lone surrogate turns into when it is sent or stored.
///
/// # Errors
/// When the text is not JSON. Also for a number beyond a double's range and nesting deeper than 128, which JavaScript takes.
pub fn parse(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(&mend_surrogates(text)).map(as_javascript)
}

/// The same reading of bytes as `response.json()`: a byte-order mark is dropped, a broken byte becomes U+FFFD.
///
/// # Errors
/// As [`parse`].
pub fn parse_bytes(bytes: &[u8]) -> serde_json::Result<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    parse(&String::from_utf8_lossy(bytes))
}

/// Whether JavaScript may have read the text that [`parse`] refused: it has a number beyond a double's range, or more than 128 levels. What
/// comes after that place was not looked at. A route that takes a default for broken JSON must not do so here, because today it uses what
/// the visitor sent.
#[must_use]
pub fn only_javascript_reads(error: &serde_json::Error) -> bool {
    // serde_json has no kinds for these; the test below fails if a new version words them differently.
    let error = error.to_string();
    error.starts_with("number out of range") || error.starts_with("recursion limit exceeded")
}

/// The text with every escape that is half of a surrogate pair written as `\ufffd`. For a caller that needs [`serde`]'s own reading
/// into a type; everybody else calls [`parse`].
#[must_use]
pub fn mend_surrogates(text: &str) -> Cow<'_, str> {
    // Almost no text has one, and this look is one pass over the bytes.
    if !text.contains("\\u") {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let half = |at: usize| {
        let hex = text
            .get(at..at + 6)
            .and_then(|escape| escape.strip_prefix("\\u"))
            .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()));
        hex.and_then(|hex| u16::from_str_radix(hex, 16).ok())
    };
    let mut out = String::new();
    let (mut copied, mut at) = (0, 0);
    while let Some(next) = bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|b| *b == b'\\'))
    {
        at += next;
        match half(at) {
            Some(0xd800..=0xdbff) if matches!(half(at + 6), Some(0xdc00..=0xdfff)) => at += 12,
            Some(0xd800..=0xdfff) => {
                out.push_str(&text[copied..at]);
                out.push_str("\\ufffd");
                at += 6;
                copied = at;
            }
            // Past the backslash and what it escapes, so that `\\ud83d` stays the text it is.
            _ => at += 2,
        }
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// The value as JavaScript holds it: whole numbers beyond 2^53 become the nearest double, and an object's keys list whole numbers
/// first, ascending, then the rest as they came. Needed before [`stringify`] whenever keys are data (ids, years) rather than field names.
#[must_use]
pub fn as_javascript(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(as_javascript).collect()),
        Value::Object(map) => {
            let (mut indexes, names): (Vec<_>, Vec<_>) = map
                .into_iter()
                .map(|(key, value)| (key, as_javascript(value)))
                .partition(|(key, _)| array_index(key).is_some());
            indexes.sort_by_key(|(key, _)| array_index(key));
            Value::Object(indexes.into_iter().chain(names).collect::<Map<_, _>>())
        }
        Value::Number(n) => match n.as_f64() {
            Some(double)
                if n.as_i64()
                    .is_none_or(|whole| whole.unsigned_abs() > 1 << 53) =>
            {
                Value::from(double)
            }
            _ => Value::Number(n),
        },
        other => other,
    }
}

/// A key JavaScript treats as an array index: a whole number below 2^32 - 1, written without a leading zero.
fn array_index(key: &str) -> Option<u32> {
    let index = key.parse::<u32>().ok().filter(|n| *n != u32::MAX)?;
    (key.bytes().all(|b| b.is_ascii_digit()) && (key == "0" || !key.starts_with('0')))
        .then_some(index)
}

fn write<T: Serialize + ?Sized>(value: &T, format: impl Formatter) -> serde_json::Result<String> {
    let mut out = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut out, format,
    ))?;
    String::from_utf8(out).map_err(|e| serde_json::Error::io(io::Error::other(e)))
}

fn write_number<W: ?Sized + io::Write>(writer: &mut W, n: impl ryu_js::Float) -> io::Result<()> {
    writer.write_all(ryu_js::Buffer::new().format(n).as_bytes())
}

struct Compact;

impl Formatter for Compact {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, n: f64) -> io::Result<()> {
        write_number(writer, n)
    }
    fn write_f32<W: ?Sized + io::Write>(&mut self, writer: &mut W, n: f32) -> io::Result<()> {
        write_number(writer, n)
    }
}

struct Pretty(PrettyFormatter<'static>);

impl Formatter for Pretty {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, n: f64) -> io::Result<()> {
        write_number(writer, n)
    }
    fn write_f32<W: ?Sized + io::Write>(&mut self, writer: &mut W, n: f32) -> io::Result<()> {
        write_number(writer, n)
    }
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_array(writer)
    }
    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array(writer)
    }
    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_array_value(writer, first)
    }
    fn end_array_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array_value(writer)
    }
    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object(writer)
    }
    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object(writer)
    }
    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_object_key(writer, first)
    }
    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object_value(writer)
    }
    fn end_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object_value(writer)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The right side is what Bun sends for `JSON.stringify(JSON.parse(left).a)` once it is UTF-8.
    #[test]
    fn half_an_emoji_becomes_the_replacement_character() {
        for (text, a) in [
            (r#"{"a":"\ud83d"}"#, "\u{fffd}"),
            (r#"{"a":"\uDE00x"}"#, "\u{fffd}x"),
            (r#"{"a":"\ud83d\ude00"}"#, "😀"),
            (r#"{"a":"\ud83d\ud83d\ude00"}"#, "\u{fffd}😀"),
            (r#"{"a":"\ud83d\u0041"}"#, "\u{fffd}A"),
            (r#"{"a":"\ud83d\n"}"#, "\u{fffd}\n"),
            (r#"{"a":"\\ud83d"}"#, "\\ud83d"),
            (r#"{"a":"\\\ud83d"}"#, "\\\u{fffd}"),
            (r#"{"a":"é\ud83dế"}"#, "é\u{fffd}ế"),
            (r#"{"a":"\u00e9"}"#, "é"),
        ] {
            assert_eq!(parse(text).unwrap()["a"], a, "{text}");
            assert_eq!(parse_bytes(text.as_bytes()).unwrap()["a"], a, "{text}");
        }
        assert_eq!(parse(r#"{"\ud83d":1}"#).unwrap()["\u{fffd}"], 1);
    }

    #[test]
    fn broken_json_stays_broken() {
        for text in [
            "",
            "\\",
            "\\u",
            "\\ud83d",
            r#"{"a":"\ud83"}"#,
            r#"{"a":"\ud83d}"#,
            r#"{"a":"\u+123"}"#,
            r#"{"a":"\ud8é"}"#,
            "1e999",
            "\u{feff}{}",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        let refused = |text: &str| only_javascript_reads(&parse(text).unwrap_err());
        assert!(refused("[1e999]") && refused(&"[".repeat(200)));
        assert!(!refused("[1") && !refused(""));
        assert_eq!(parse_bytes(b"\xef\xbb\xbf[1]").unwrap()[0], 1);
        assert_eq!(parse_bytes(b"\"\xff\"").unwrap(), "\u{fffd}");
    }

    #[test]
    fn a_text_without_a_fault_is_not_copied() {
        for text in ["{}", r#""\u00e9\ud83d\ude00""#] {
            assert!(matches!(mend_surrogates(text), Cow::Borrowed(_)), "{text}");
        }
    }
}
