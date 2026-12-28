//! `src/lib/log.ts`; unit `shared:lib#29`, note `shared-lib-29.md`.
//!
//! One JSON object per line, as the TypeScript writes it in production: errors to stderr, warnings and facts to stdout. The
//! development format (plain words) is not here, and no line is ever written unmasked (decision 13). An error's `digest` is Next's
//! own, so it is not here either.

#![warn(unused, clippy::all, clippy::todo)]

use std::io::Write;

use js_compat::json::{as_javascript, stringify};
use serde_json::Map;
use serde_json::Value;

/// Error Reporting's marker for an event with no stack of its own.
const REPORTED_ERROR: &str =
    "type.googleapis.com/google.devtools.clouderrorreporting.v1beta1.ReportedErrorEvent";

/// A key holding one of these (ASCII case ignored) never has its value printed.
const SECRET_KEYS: [&str; 21] = [
    "phone",
    "email",
    "token",
    "secret",
    "password",
    "passwd",
    "authorization",
    "cookie",
    "apikey",
    "api_key",
    "salt",
    "pepper",
    "otp",
    "jwt",
    "credential",
    "ssn",
    "idnumber",
    "id_number",
    "taxcode",
    "tax_code",
    "cccd",
];
const PASSPORT: &str = "passport";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

/// What a JavaScript `Error` carries. For anything else that was thrown, `name` and `stack` are `None` and `message` is its text.
#[derive(Clone, Debug)]
pub struct ErrorInfo {
    pub name: Option<String>,
    pub message: String,
    pub stack: Option<String>,
}

/// `logError`.
pub fn log_error(err: ErrorInfo, ctx: Map<String, Value>) {
    write(Severity::Error, &error_line(err, &ctx));
}

/// `logWarn`.
pub fn log_warn(msg: &str, ctx: Map<String, Value>) {
    write(
        Severity::Warning,
        &line(Severity::Warning, msg, &ctx, Map::new()),
    );
}

/// `logInfo`.
pub fn log_info(msg: &str, ctx: Map<String, Value>) {
    write(Severity::Info, &line(Severity::Info, msg, &ctx, Map::new()));
}

/// A logger must not fail: a stream that is closed loses the line.
fn write(severity: Severity, text: &str) {
    let _ = match severity {
        Severity::Error => writeln!(std::io::stderr().lock(), "{text}"),
        Severity::Warning | Severity::Info => writeln!(std::io::stdout().lock(), "{text}"),
    };
}

fn error_line(err: ErrorInfo, ctx: &Map<String, Value>) -> String {
    let ErrorInfo {
        name,
        message,
        stack,
    } = err;
    // `err.message || err.name`
    let message = match &name {
        Some(name) if message.is_empty() => name.as_str(),
        _ => message.as_str(),
    };
    let message = mask_string(message);
    let mut extra = Map::new();
    if let Some(stack) = stack.filter(|s| !s.is_empty()) {
        extra.insert("stack_trace".to_owned(), Value::String(mask_string(&stack)));
    }
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        extra.insert("errorName".to_owned(), Value::String(name));
    }
    extra.insert("@type".to_owned(), Value::String(REPORTED_ERROR.to_owned()));
    line(Severity::Error, &message, ctx, extra)
}

/// The context first, the logger's own fields over it: a context key of the same name keeps its place and loses its value.
fn line(
    severity: Severity,
    message: &str,
    ctx: &Map<String, Value>,
    extra: Map<String, Value>,
) -> String {
    let mut payload = redact_object(ctx, 0);
    payload.insert(
        "severity".to_owned(),
        Value::String(severity.as_str().to_owned()),
    );
    payload.insert("message".to_owned(), Value::String(mask_string(message)));
    payload.extend(extra);
    stringify(&as_javascript(Value::Object(payload))).unwrap_or_else(|_| {
        r#"{"severity":"ERROR","message":"[log serialisation failed]"}"#.to_owned()
    })
}

/// `redact`: secrets by key, addresses and phone numbers by shape; three levels deep and twenty items of a list.
pub fn redact(v: &Value) -> Value {
    redact_at(v, 0)
}

fn redact_at(v: &Value, depth: u8) -> Value {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => v.clone(),
        Value::String(s) => Value::String(mask_string(s)),
        Value::Array(_) | Value::Object(_) if depth >= 3 => Value::String("[depth]".to_owned()),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .take(20)
                .map(|x| redact_at(x, depth + 1))
                .collect(),
        ),
        Value::Object(map) => Value::Object(redact_object(map, depth)),
    }
}

fn redact_object(map: &Map<String, Value>, depth: u8) -> Map<String, Value> {
    map.iter()
        // `out['__proto__'] = …` sets the prototype in JavaScript: the key is never printed.
        .filter(|(key, _)| key.as_str() != "__proto__")
        .map(|(key, value)| {
            let value = if is_secret_key(key) {
                Value::String("[redacted]".to_owned())
            } else {
                redact_at(value, depth + 1)
            };
            (key.clone(), value)
        })
        .collect()
}

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_KEYS
        .iter()
        .chain([&PASSPORT])
        .any(|word| key.contains(word))
}

/// `maskString`: first every email address, then every Vietnamese phone number. Linear in the length of the text.
pub fn mask_string(s: &str) -> String {
    mask_phones(&mask_emails(s))
}

/// How many bytes from `from` on are `wanted`, counting no further than `most`.
fn run(bytes: &[u8], from: usize, most: usize, wanted: fn(u8) -> bool) -> usize {
    bytes
        .iter()
        .skip(from)
        .take(most)
        .take_while(|&&b| wanted(b))
        .count()
}

/// JavaScript's `\w` without the `u` flag.
fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn local_part(b: u8) -> bool {
    word(b) || matches!(b, b'.' | b'+' | b'-')
}

fn label(b: u8) -> bool {
    word(b) || b == b'-'
}

fn domain_rest(b: u8) -> bool {
    label(b) || b == b'.'
}

/// Where `[\w.+-]+@[\w-]+\.[\w.-]+` ends when its local part is `from..at`.
fn email_end(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'@') {
        return None;
    }
    let first = run(bytes, at + 1, usize::MAX, label);
    let dot = at + 1 + first;
    if first == 0 || bytes.get(dot) != Some(&b'.') {
        return None;
    }
    let rest = run(bytes, dot + 1, usize::MAX, domain_rest);
    (rest > 0).then_some(dot + 1 + rest)
}

fn mask_emails(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut copied, mut i) = (0, 0);
    while i < bytes.len() {
        let local = run(bytes, i, usize::MAX, local_part);
        if local == 0 {
            i += 1;
            continue;
        }
        // No start inside the run can match where its first byte does not: they all need the same `@` after it.
        let Some(end) = email_end(bytes, i + local) else {
            i += local;
            continue;
        };
        // Both ends are next to ASCII bytes, so they are character boundaries.
        out.push_str(s.get(copied..i).unwrap_or_default());
        out.push_str(s.get(i..i + 2).unwrap_or_default());
        out.push_str("***@***");
        copied = end;
        i = end;
    }
    out.push_str(s.get(copied..).unwrap_or_default());
    out
}

/// Where `(?:\+?84|0)\d{8,10}\b` ends when it starts at `from`.
fn phone_end(bytes: &[u8], from: usize) -> Option<usize> {
    let rest = bytes.get(from..)?;
    let prefix = if rest.starts_with(b"+84") {
        3
    } else if rest.starts_with(b"84") {
        2
    } else if rest.starts_with(b"0") {
        1
    } else {
        return None;
    };
    let digits = run(bytes, from + prefix, 11, |b| b.is_ascii_digit());
    let end = from + prefix + digits;
    let bounded = !bytes.get(end).is_some_and(|&b| word(b));
    ((8..=10).contains(&digits) && bounded).then_some(end)
}

fn mask_phones(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut copied, mut i) = (0, 0);
    while i < bytes.len() {
        let Some(end) = phone_end(bytes, i) else {
            i += 1;
            continue;
        };
        out.push_str(s.get(copied..i).unwrap_or_default());
        out.push_str(s.get(i..i + 4).unwrap_or_default());
        out.push_str("***");
        copied = end;
        i = end;
    }
    out.push_str(s.get(copied..).unwrap_or_default());
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Written by `w/shared-lib-29/oracle/log.ts` from the TypeScript, in production mode.
    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-29-log.jsonl");

    fn text(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    #[test]
    fn lines_and_masks_are_those_of_the_typescript() {
        let (mut masks, mut lines) = (0, 0);
        for row in RECORDED.lines() {
            let case: Value = serde_json::from_str(row).unwrap();
            if let Some(input) = case["mask"].as_str() {
                assert_eq!(
                    mask_string(input),
                    case["out"].as_str().unwrap(),
                    "{input:?}"
                );
                masks += 1;
                continue;
            }
            let ctx: Map<String, Value> =
                serde_json::from_str(case["ctx"].as_str().unwrap()).unwrap();
            let message = case["message"].as_str().unwrap();
            let (got, to_stderr) = match case["level"].as_str().unwrap() {
                "error" => {
                    let err = ErrorInfo {
                        name: text(&case["name"]),
                        message: message.to_owned(),
                        stack: text(&case["stack"]),
                    };
                    (error_line(err, &ctx), true)
                }
                "warn" => (line(Severity::Warning, message, &ctx, Map::new()), false),
                _ => (line(Severity::Info, message, &ctx, Map::new()), false),
            };
            assert_eq!(got, case["out"].as_str().unwrap(), "{row}");
            assert_eq!(to_stderr, case["err"].as_bool().unwrap(), "{row}");
            lines += 1;
        }
        assert!(masks > 300 && lines > 40, "{masks} {lines}");
    }

    #[test]
    fn redact_alone_is_the_context_of_a_line() {
        let got =
            redact(&json!({"sellerPhone": null, "a": [[["deep"], 1]], "b": {"c": {"d": {}}}}));
        assert_eq!(
            got,
            json!({"sellerPhone": "[redacted]", "a": [["[depth]", 1]], "b": {"c": {"d": "[depth]"}}})
        );
        for key in ["idNumber", "id_number", "sellerTaxCode", "tax_code", "CCCD"] {
            assert_eq!(redact(&json!({key: "1"})), json!({key: "[redacted]"}));
        }
        assert_eq!(redact(&json!("0901234567")), json!("0901***"));
        assert_eq!(redact(&Value::Null), Value::Null);
    }

    /// The report sink hands over up to 16 KB of hostile text; a quadratic scan would take minutes over a megabyte.
    #[test]
    fn hostile_text_takes_linear_time() {
        for unit in ["a", "0", "84", "a@", "a@a.", "+84", "@", "1@1.1+"] {
            let text = unit.repeat(1_000_000 / unit.len());
            let start = std::time::Instant::now();
            let _ = mask_string(&text);
            assert!(start.elapsed().as_secs() < 5, "{unit}");
        }
    }

    #[test]
    fn writing_does_not_fail() {
        log_info("shared-lib-29 test line", Map::new());
        log_warn("shared-lib-29 test line", Map::new());
        let err = ErrorInfo {
            name: None,
            message: "shared-lib-29 test line".to_owned(),
            stack: None,
        };
        log_error(err, Map::new());
    }
}
