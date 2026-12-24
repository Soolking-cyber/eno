//! `JSON.stringify` text. A field that is `undefined` in JavaScript is left out: use `skip_serializing_if`, not `null`.

use std::io;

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

/// `JSON.parse(text)`, as [`as_javascript`] holds it.
///
/// # Errors
/// When the text is not JSON. Also for a lone surrogate escape, a number beyond a double's range and nesting deeper than 128,
/// which JavaScript takes.
pub fn parse(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text).map(as_javascript)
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
