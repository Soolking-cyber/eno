//! `src/lib/business-intake.ts`; unit `area:business-intake#1`, note `area-business-intake-1.md`.
//!
//! The rules of the form on ucp.eno.vn. The form in the browser keeps the TypeScript, so both must accept the same.

use std::fmt;

use js_compat::text::{is_space, to_lower_case, trim, utf16_len, utf16_truncate};
use serde_json::Value;
use url::Url;

pub const INTAKE_MIN_FILL_MS: f64 = 2500.0;
/// `INTAKE_LIMITS`, in UTF-16 units.
const MAX_WEBSITE: usize = 300;
const MAX_NAME: usize = 120;
const MAX_CONTACT: usize = 200;

/// A shop's address, a page or a shop link on another site included. `shop.vn` gets `https://` in front.
pub fn normalise_website(raw: &str) -> Option<String> {
    let v = trim(raw);
    if v.is_empty() || utf16_len(v) > MAX_WEBSITE || v.contains(is_space) {
        return None;
    }
    let starts = |scheme: &str| {
        let start = v.as_bytes().get(..scheme.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(scheme.as_bytes()))
    };
    let url = if starts("https://") || starts("http://") {
        Url::parse(v)
    } else {
        Url::parse(&format!("https://{}", v.trim_start_matches('/')))
    };
    let url = url.ok()?;
    if !url.username().is_empty() || url.password().is_some_and(|word| !word.is_empty()) {
        return None;
    }
    is_public_name(url.host_str()?).then(|| url.into())
}

/// A dot at least and a top level of letters: never an address or `localhost`. The parser made `host` ASCII and lower case.
fn is_public_name(host: &str) -> bool {
    let (name, top) = host.rsplit_once('.').unwrap_or(("", host));
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-');
    let latin = !name.is_empty()
        && name.bytes().all(plain)
        && top.len() >= 2
        && top.bytes().all(|b| b.is_ascii_lowercase());
    // As in TypeScript, such a name needs no dot.
    latin || top.starts_with("xn--")
}

/// Mobile and landline numbers of Vietnam, written any common way, as `+84…`.
pub fn normalise_vn_phone(raw: &str) -> Option<String> {
    let skipped = |c: char| is_space(c) || matches!(c, '.' | '-' | '(' | ')');
    let digits: String = raw.chars().filter(|&c| !skipped(c)).collect();
    let international = digits.strip_prefix('+').unwrap_or(&digits);
    let rest = international
        .strip_prefix("84")
        .or_else(|| digits.strip_prefix('0'))?;
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Mobile: 9 digits. Landline: 10 digits, an area code 2xx.
    let known = match rest.len() {
        9 => rest.starts_with(['3', '5', '7', '8', '9']),
        10 => rest.starts_with('2'),
        _ => false,
    };
    known.then(|| format!("+84{rest}"))
}

#[derive(Clone, PartialEq, Eq)]
pub enum Contact {
    Email(String),
    Phone(String),
}

/// Personal data: only the kind is shown.
impl fmt::Debug for Contact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Email(_) => "Email",
            Self::Phone(_) => "Phone",
        })
    }
}

/// An email address or a phone number of Vietnam (Zalo uses the same number).
pub fn parse_contact(raw: &str) -> Option<Contact> {
    let v = trim(raw);
    if v.is_empty() || utf16_len(v) > MAX_CONTACT {
        return None;
    }
    if v.contains('@') {
        return is_email(v).then(|| Contact::Email(to_lower_case(v)));
    }
    normalise_vn_phone(v).map(Contact::Phone)
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/`, which counts UTF-16 units.
fn is_email(v: &str) -> bool {
    let Some((local, domain)) = v.split_once('@') else {
        return false;
    };
    let dotted = domain
        .match_indices('.')
        .any(|(at, dot)| at > 0 && utf16_len(&domain[at + dot.len()..]) >= 2);
    !local.is_empty() && dotted && !domain.contains('@') && !v.contains(is_space)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntakeError {
    Website,
    Contact,
    Consent,
    TooFast,
}

impl IntakeError {
    /// What the form reads in the answer.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Website => "website",
            Self::Contact => "contact",
            Self::Consent => "consent",
            Self::TooFast => "too_fast",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Lead {
    pub website: String,
    pub name: Option<String>,
    pub contact: Contact,
    pub lang: String,
}

/// Personal data.
impl fmt::Debug for Lead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Lead")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intake {
    /// The hidden field was filled: a bot. It is answered as a success and saved nowhere.
    Drop,
    Invalid(IntakeError),
    Lead(Lead),
}

/// A field of the wrong type counts as absent.
pub fn validate_intake(body: &Value) -> Intake {
    let text = |name: &str| body.get(name).and_then(Value::as_str);
    if text("hp").is_some_and(|hp| !trim(hp).is_empty()) {
        return Intake::Drop;
    }
    // Asked again and never dropped: a person who pastes and autofills can beat the timer, and the second try passes.
    let ms = body.get("ms").and_then(Value::as_f64);
    if ms.is_some_and(|ms| ms < INTAKE_MIN_FILL_MS) {
        return Intake::Invalid(IntakeError::TooFast);
    }
    let Some(website) = text("website").and_then(normalise_website) else {
        return Intake::Invalid(IntakeError::Website);
    };
    let Some(contact) = text("contact").and_then(parse_contact) else {
        return Intake::Invalid(IntakeError::Contact);
    };
    if body.get("consent") != Some(&Value::Bool(true)) {
        return Intake::Invalid(IntakeError::Consent);
    }
    let name = text("name").map(one_line).filter(|name| !name.is_empty());
    let lang = text("lang").filter(|lang| is_lang(lang)).unwrap_or("en");
    Intake::Lead(Lead {
        website,
        name: name.map(|name| utf16_truncate(&name, MAX_NAME)),
        contact,
        lang: lang.to_owned(),
    })
}

/// `s.trim().replace(/\s+/g, ' ')`
fn one_line(s: &str) -> String {
    let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// `/^[a-zA-Z-]{2,8}$/`
fn is_lang(lang: &str) -> bool {
    (2..=8).contains(&lang.len()) && lang.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
}

/// The message of the Feedback row. Admin › Partners reads the fields back out of it by these labels (`src/lib/partner-leads.ts`).
pub fn intake_message(lead: &Lead) -> String {
    let mut lines = vec![
        "Business sign-up from ucp.eno.vn: import this shop's products".to_owned(),
        format!("Website: {}", lead.website),
    ];
    if let Some(name) = &lead.name {
        lines.push(format!("Business: {name}"));
    }
    lines.push(match &lead.contact {
        Contact::Email(address) => format!("Email: {address}"),
        Contact::Phone(number) => format!("Phone/Zalo: {number}"),
    });
    lines.push(format!("Page language: {}", lead.lang));
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;

    fn contact(contact: &Contact) -> Value {
        let (kind, value) = match contact {
            Contact::Email(address) => ("email", address),
            Contact::Phone(number) => ("phone", number),
        };
        json!({ "kind": kind, "value": value })
    }

    fn answer(kind: &str, given: &Value) -> Value {
        let text = || given.as_str().unwrap();
        match kind {
            "site" => json!(normalise_website(text())),
            "phone" => json!(normalise_vn_phone(text())),
            "contact" => parse_contact(text()).as_ref().map_or(Value::Null, contact),
            "body" => match validate_intake(given) {
                Intake::Drop => json!({ "ok": "drop" }),
                Intake::Invalid(error) => json!({ "ok": false, "error": error.as_str() }),
                Intake::Lead(lead) => json!({
                    "ok": true, "website": lead.website, "name": lead.name, "contact": contact(&lead.contact), "lang": lead.lang,
                    "message": intake_message(&lead),
                }),
            },
            other => panic!("{other}"),
        }
    }

    /// Recorded with `oracle/lib.ts` by the Bun of the live image on Linux: `[kind, given, answer]` on each line.
    #[test]
    fn the_answers_are_those_of_the_typescript() {
        let cases = include_str!("../tests/fixtures/area-business-intake-1.jsonl");
        let mut wrong = Vec::new();
        let mut count = 0;
        for line in cases.lines() {
            let (kind, given, expected): (String, Value, Value) =
                serde_json::from_str(line).unwrap();
            count += 1;
            let got = answer(&kind, &given);
            if got != expected {
                wrong.push(format!("{line} but {got}"));
            }
        }
        assert!(count > 600, "{count}");
        assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn a_lead_prints_no_personal_data() {
        let Intake::Lead(lead) = validate_intake(&json!({
            "website": "shop.vn", "contact": "owner@shop.vn", "consent": true, "name": "Lan",
        })) else {
            panic!("refused");
        };
        assert_eq!(
            format!(
                "{lead:?} {:?} {:?}",
                lead.contact,
                Intake::Lead(lead.clone())
            ),
            "Lead Email Lead(Lead)"
        );
    }
}
