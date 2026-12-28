//! `src/lib/provider-licence.ts`; unit `shared:lib#42`, note `shared-lib-42.md`.
//!
//! The registered name and the licence number that a visa or permit service must state, in the listing's attributes. ⛔ The post form runs the
//! TypeScript: both must refuse the same.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::{
    json::{as_javascript, stringify},
    text::{is_space, nfc, nfkc, trim, utf16_len, utf16_truncate},
};
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fold::fold;
use crate::phone::contains_phone_number;
use crate::publish_guard::{contains_contact_info, find_banned_word};
use crate::taxonomy::{VISA_SUBCATEGORY_SLUG, attribute_bag, is_licence_check_slot};

pub const PROVIDER_LEGAL_NAME: &str = "providerLegalName";
pub const PROVIDER_LICENCE_NO: &str = "providerLicenceNo";
pub const PROVIDER_LICENCE_KEYS: [&str; 2] = [PROVIDER_LEGAL_NAME, PROVIDER_LICENCE_NO];
/// The most of each, in UTF-16 units.
pub const LEGAL_NAME_LIMIT: usize = 160;
pub const LICENCE_NO_LIMIT: usize = 60;

/// `PROVIDER_LICENCE_REFUSAL`, for an app that has no field for the two.
pub const PROVIDER_LICENCE_REFUSAL_EN: &str = "e-Visa and Legal & permits listings need the provider’s registered business name and licence number. Post from the website to add them.";
pub const PROVIDER_LICENCE_REFUSAL_VI: &str = "Tin e-Visa và Giấy tờ & pháp lý cần tên doanh nghiệp đã đăng ký và số giấy phép của nhà cung cấp. Hãy đăng trên website để nhập thông tin này.";

const LEGAL_PERMITS: &str = "legal-permits";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderLicenceReason {
    Missing,
    TooLong,
    NoLetter,
    NoDigit,
    Format,
    PersonalId,
    Contact,
    Banned,
}

/// What was stated; empty where nothing was.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLicence {
    pub legal_name: String,
    pub licence_no: String,
}

impl ProviderLicence {
    /// `None` when nothing is left of it.
    fn normalised(&self) -> Option<Self> {
        let out = Self {
            legal_name: legal_name(&self.legal_name),
            licence_no: licence_no(&self.licence_no),
        };
        (!out.legal_name.is_empty() || !out.licence_no.is_empty()).then_some(out)
    }

    fn of(bag: &IndexMap<String, Value>) -> Self {
        let own = |key: &str| bag.get(key).and_then(Value::as_str).unwrap_or("");
        Self {
            legal_name: legal_name(own(PROVIDER_LEGAL_NAME)),
            licence_no: licence_no(own(PROVIDER_LICENCE_NO)),
        }
    }
}

fn legal_name(text: &str) -> String {
    let text = nfc(&utf16_truncate(text, 1000));
    let words: Vec<&str> = text.split(is_space).filter(|w| !w.is_empty()).collect();
    trim(&words.join(" ")).to_owned()
}

fn licence_no(text: &str) -> String {
    let text = legal_name(text);
    // "Số: 123" as it is copied from the paper.
    match rules().and_then(|rules| rules.copied_label.find(&text)) {
        Some(label) => text[label.end()..].to_owned(),
        None => text,
    }
}

/// Anything but a text is empty.
#[must_use]
pub fn normalize_legal_name(value: &Value) -> String {
    legal_name(value.as_str().unwrap_or(""))
}

/// Anything but a text is empty.
#[must_use]
pub fn normalize_licence_no(value: &Value) -> String {
    licence_no(value.as_str().unwrap_or(""))
}

/// The two attributes in the aisles that need them, else none.
#[must_use]
pub fn provider_licence_keys_for(cat: &str, sub: Option<&str>) -> &'static [&'static str] {
    if is_licence_check_slot(cat, sub) {
        &PROVIDER_LICENCE_KEYS
    } else {
        &[]
    }
}

/// What a request states. `None` when it is no object.
#[must_use]
pub fn provider_licence_from_input(value: &Value) -> Option<ProviderLicence> {
    let bag = value.as_object()?;
    let own = |key: &str| bag.get(key).and_then(Value::as_str).unwrap_or("");
    Some(ProviderLicence {
        legal_name: legal_name(own(PROVIDER_LEGAL_NAME)),
        licence_no: licence_no(own(PROVIDER_LICENCE_NO)),
    })
}

/// What a listing's attributes state; `None` unless both are there.
#[must_use]
pub fn provider_licence_of(value: &Value) -> Option<ProviderLicence> {
    let stated = ProviderLicence::of(&attribute_bag(value)?);
    (!stated.legal_name.is_empty() && !stated.licence_no.is_empty()).then_some(stated)
}

#[must_use]
pub fn same_provider_licence(a: Option<&ProviderLicence>, b: Option<&ProviderLicence>) -> bool {
    a.and_then(ProviderLicence::normalised) == b.and_then(ProviderLicence::normalised)
}

/// The attributes as they are stored, with these two in them; `None` takes them out. A text that changes nothing comes back as it was.
#[must_use]
pub fn with_provider_licence(json: &Value, v: Option<&ProviderLicence>) -> Option<String> {
    let mut bag = attribute_bag(json).unwrap_or_default();
    let want = v.and_then(ProviderLicence::normalised).unwrap_or_default();
    let mut changed = false;
    for (key, value) in PROVIDER_LICENCE_KEYS
        .into_iter()
        .zip([want.legal_name, want.licence_no])
    {
        let value = (!value.is_empty()).then_some(Value::String(value));
        if bag.get(key) == value.as_ref() {
            continue;
        }
        changed = true;
        match value {
            Some(value) => bag.insert(key.to_owned(), value),
            None => bag.shift_remove(key),
        };
    }
    if !changed {
        return match json {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => stringify(&as_javascript(other.clone())).ok(),
        };
    }
    if bag.is_empty() {
        None
    } else {
        stringify(&bag).ok()
    }
}

/// `withoutProviderLicence`
#[must_use]
pub fn without_provider_licence(json: &Value) -> Option<String> {
    with_provider_licence(json, None)
}

struct Rules {
    copied_label: Regex,
    enterprise_code: Regex,
    letter: Regex,
    name_digit_run: Regex,
    number_chars: Regex,
    bare: Regex,
    phone_in_digits: Regex,
    travel_licence_form: Regex,
}

/// `None` only if one does not compile; a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let rule = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    Some(Rules {
        copied_label: rule(r"^(?:(?:số|so|no|number)\s*[.:]\s*)+", "iu")?,
        enterprise_code: rule(r"^\d{10}(?:-\d{3})?$", "")?,
        letter: rule(r"\p{L}", "u")?,
        name_digit_run: rule(r"\d(?:[ .-]?\d){8,}", "")?,
        number_chars: rule(r"^[\p{L}\p{N} ./-]+$", "u")?,
        bare: rule(r"^[\d .-]+$", "")?,
        phone_in_digits: rule(r"(?:0|84)(?:(?:[3579]\d|8[1-9])\d{7}|2\d{9})", "")?,
        travel_licence_form: rule(r"^\d{2}-\d{3,5}\/(?:19|20)\d{2}\/TCDL-GP ?LHQT$", "i")?,
    })
});

fn rules() -> Option<&'static Rules> {
    RULES.as_ref()
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The form of an enterprise code, with or without that of a branch.
#[must_use]
pub fn is_enterprise_code_form(value: &Value) -> bool {
    is_enterprise_code(&normalize_licence_no(value))
}

fn is_enterprise_code(number: &str) -> bool {
    rules().is_some_and(|r| r.enterprise_code.find(number).is_some())
}

/// One of [`PROVIDER_LICENCE_KEYS`] and what is wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub field: &'static str,
    pub reason: ProviderLicenceReason,
}

/// What is wrong, the name first. `checkProviderLicence` is the first of them.
#[must_use]
pub fn provider_licence_problems(v: Option<&ProviderLicence>, sub: Option<&str>) -> Vec<Problem> {
    problems(v, sub, &GUARD)
}

/// The rules for every public text; a test puts recorded answers in their place.
struct Guard<'a> {
    contact: &'a dyn Fn(&str) -> bool,
    banned: &'a dyn Fn(&str) -> bool,
}

const GUARD: Guard<'static> = Guard {
    contact: &|text| contains_phone_number(text) || contains_contact_info(text),
    banned: &|text| find_banned_word(text).is_some(),
};

fn problems(v: Option<&ProviderLicence>, sub: Option<&str>, guard: &Guard<'_>) -> Vec<Problem> {
    let stated = v.and_then(ProviderLicence::normalised).unwrap_or_default();
    // Without the rules nothing can be let through.
    let Some(rules) = rules() else {
        let reason = ProviderLicenceReason::Format;
        return PROVIDER_LICENCE_KEYS
            .map(|field| Problem { field, reason })
            .into();
    };
    let name = name_problem(rules, &stated.legal_name, guard);
    let number = number_problem(rules, &stated.licence_no, sub, guard);
    [(PROVIDER_LEGAL_NAME, name), (PROVIDER_LICENCE_NO, number)]
        .into_iter()
        .filter_map(|(field, reason)| {
            Some(Problem {
                field,
                reason: reason?,
            })
        })
        .collect()
}

fn name_problem(rules: &Rules, name: &str, guard: &Guard<'_>) -> Option<ProviderLicenceReason> {
    use ProviderLicenceReason as Reason;
    if name.is_empty() {
        Some(Reason::Missing)
    } else if utf16_len(name) > LEGAL_NAME_LIMIT {
        Some(Reason::TooLong)
    } else if rules.letter.find(name).is_none() {
        Some(Reason::NoLetter)
    } else if rules.name_digit_run.find(name).is_some() {
        Some(Reason::PersonalId)
    } else if (guard.contact)(name) || phone_in_digits(rules, name) {
        Some(Reason::Contact)
    } else {
        (guard.banned)(name).then_some(Reason::Banned)
    }
}

fn number_problem(
    rules: &Rules,
    number: &str,
    sub: Option<&str>,
    guard: &Guard<'_>,
) -> Option<ProviderLicenceReason> {
    use ProviderLicenceReason as Reason;
    let length = utf16_len(number);
    if number.is_empty() {
        return Some(Reason::Missing);
    }
    if length > LICENCE_NO_LIMIT {
        return Some(Reason::TooLong);
    }
    if length < 3 || rules.number_chars.find(number).is_none() {
        return Some(Reason::Format);
    }
    let plain = digits(number);
    if plain.is_empty() {
        return Some(Reason::NoDigit);
    }
    if names_an_id_card(number) {
        return Some(Reason::PersonalId);
    }
    if rules.bare.find(number).is_some() {
        return match plain.len() {
            9 | 12 => Some(Reason::PersonalId),
            _ if sub == Some(LEGAL_PERMITS) && is_enterprise_code(number) => None,
            _ => Some(Reason::Format),
        };
    }
    let long_run = number
        .split(|c: char| !c.is_ascii_digit())
        .any(|run| run.len() >= 11);
    if long_run || is_spaced_citizen_id(number) {
        return Some(Reason::PersonalId);
    }
    if sub == Some(VISA_SUBCATEGORY_SLUG) && rules.letter.find(number).is_none() {
        return Some(Reason::Format);
    }
    let travel = || rules.travel_licence_form.find(number).is_some();
    if (guard.contact)(number) || (phone_in_digits(rules, number) && !travel()) {
        return Some(Reason::Contact);
    }
    (guard.banned)(number).then_some(Reason::Banned)
}

fn names_an_id_card(number: &str) -> bool {
    let separated = |c: char| is_space(c) || matches!(c, '.' | '/' | '-');
    let folded = fold(number);
    // Each run of separators is one space; one at either end makes no word.
    let words: Vec<&str> = folded.split(separated).filter(|w| !w.is_empty()).collect();
    let words = words.join(" ");
    ["cccd", "cmnd", "can cuoc", "chung minh"]
        .iter()
        .any(|card| words.contains(card))
}

fn is_spaced_citizen_id(number: &str) -> bool {
    let plain = digits(&nfkc(number));
    plain.len() == 12 && plain.starts_with('0')
}

/// Digits in other forms count, and what stands between them does not.
fn phone_in_digits(rules: &Rules, text: &str) -> bool {
    rules.phone_in_digits.find(&digits(&nfkc(text))).is_some()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `SHARED_LIB_42_FULL`: the folder of the whole recording, unpacked.
    fn cases() -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_42_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/licence.jsonl")).unwrap());
        let kept = include_str!("../tests/fixtures/shared-lib-42-licence.jsonl");
        let lines = full.as_deref().unwrap_or(kept).lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn check(real_guard: bool) {
        let pair = |name: &str, number: &str| ProviderLicence {
            legal_name: name.to_owned(),
            licence_no: number.to_owned(),
        };
        let others = [
            None,
            Some(pair(" Cty  C ", "Số: 12/GP")),
            Some(pair("", "12/GP")),
            Some(pair(" ", "số:")),
        ];
        let mut stated_cases = 0;
        for case in cases() {
            let sub = case["sub"].as_str();
            match case["f"].as_str().unwrap() {
                "keys" => {
                    let got =
                        provider_licence_keys_for(case["c"].as_str().unwrap(), case["s"].as_str());
                    assert_eq!(json!(got), case["out"], "{case}");
                    continue;
                }
                "texts" => {
                    let got = json!([
                        LEGAL_NAME_LIMIT,
                        LICENCE_NO_LIMIT,
                        PROVIDER_LICENCE_REFUSAL_EN,
                        PROVIDER_LICENCE_REFUSAL_VI
                    ]);
                    assert_eq!(got, case["out"]);
                    continue;
                }
                _ => {}
            }
            let value = js_compat::json::parse(case["text"].as_str().unwrap()).unwrap();
            let stated = provider_licence_from_input(&value);
            assert_eq!(json!(stated), case["input"], "{case}");
            assert_eq!(json!(provider_licence_of(&value)), case["of"], "{case}");
            let own = json!([
                normalize_legal_name(&value),
                normalize_licence_no(&value),
                is_enterprise_code_form(&value)
            ]);
            assert_eq!(own, case["own"], "{case}");
            let number = value.get(PROVIDER_LICENCE_NO).unwrap_or(&Value::Null);
            assert_eq!(
                json!(is_enterprise_code_form(number)),
                case["code"],
                "{case}"
            );
            let with = others
                .each_ref()
                .map(|o| with_provider_licence(&value, o.as_ref()));
            assert_eq!(json!(with), case["with"], "{case}");
            assert_eq!(without_provider_licence(&value), with[0], "{case}");
            let same = others
                .each_ref()
                .map(|o| same_provider_licence(stated.as_ref(), o.as_ref()));
            assert_eq!(json!(same), case["same"], "{case}");
            let recorded = |key: &str, text: &str| {
                let texts = case[key].as_array().unwrap();
                texts.iter().any(|t| t.as_str() == Some(text))
            };
            let got = if real_guard {
                provider_licence_problems(stated.as_ref(), sub)
            } else {
                let guard = Guard {
                    contact: &|text| recorded("contact", text),
                    banned: &|text| recorded("banned", text),
                };
                problems(stated.as_ref(), sub, &guard)
            };
            let got: Vec<_> = got.iter().map(|p| json!([p.field, p.reason])).collect();
            assert_eq!(json!(got), case["problems"], "{case}");
            stated_cases += 1;
        }
        assert!(stated_cases > 100, "{stated_cases}");
    }

    /// With what TypeScript's rules for public texts answered.
    #[test]
    fn as_typescript_with_its_recorded_guard() {
        check(false);
    }

    #[test]
    fn as_typescript() {
        check(true);
    }

    #[test]
    fn the_rules_compile() {
        assert!(rules().is_some());
    }
}
