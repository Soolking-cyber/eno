//! `src/lib/apply-by.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! The last day to apply for a job: `attributes.applyBy`, a calendar day in Vietnam. The post form must send one, every other client may.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{date, json, text::is_space};
use serde_json::Value;

pub const APPLY_BY_KEY: &str = "applyBy";

/// ⚠️ The form's error names this number in words.
pub const APPLY_BY_MAX_DAYS: i64 = 180;

const DAY_MS: i64 = 86_400_000;
/// Vietnam has had one offset and no summer time since 1975.
const VIETNAM_MS: i64 = 7 * 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyByCode {
    Required,
    Invalid,
}

impl ApplyByCode {
    /// The error code of the refusal.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Required => "apply_by_required",
            Self::Invalid => "apply_by_invalid",
        }
    }
}

/// `YYYY-MM-DD` in Vietnam, so many days after `now_ms`. Empty beyond the end of JavaScript's time.
#[allow(clippy::cast_precision_loss)] // a time in milliseconds is far below 2^53
fn vn_day_after(now_ms: i64, days: i64) -> String {
    let at = now_ms.saturating_add(VIETNAM_MS + days * DAY_MS);
    let mut day = date::to_iso_string(at as f64).unwrap_or_default();
    day.truncate(10);
    day
}

/// The calendar day in Vietnam, `YYYY-MM-DD`.
#[must_use]
pub fn vn_day(now_ms: i64) -> String {
    vn_day_after(now_ms, 0)
}

/// A real day written `YYYY-MM-DD`; 31 February is none.
#[must_use]
pub fn is_iso_day(s: &str) -> bool {
    let shape = s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    let midnight = || date::parse(&format!("{s}T00:00:00Z")).ok();
    shape
        && midnight()
            .and_then(date::to_iso_string)
            .is_some_and(|day| day.starts_with(s))
}

fn iso_day(v: Option<&Value>) -> Option<&str> {
    v?.as_str().filter(|day| is_iso_day(day))
}

/// The first and the last day a poster may choose: tomorrow, and [`APPLY_BY_MAX_DAYS`] ahead.
#[must_use]
pub fn apply_by_window(now_ms: i64) -> (String, String) {
    (
        vn_day_after(now_ms, 1),
        vn_day_after(now_ms, APPLY_BY_MAX_DAYS),
    )
}

/// What is wrong with a day. Missing, null and an empty text are wrong only where one is `required`. The day the listing already has
/// (`stored`) may come back although it is past: it was judged when it was written.
#[must_use]
pub fn apply_by_problem(
    value: Option<&Value>,
    now_ms: i64,
    required: bool,
    stored: Option<&Value>,
) -> Option<ApplyByCode> {
    if value.is_none_or(|v| v.is_null() || v == "") {
        return required.then_some(ApplyByCode::Required);
    }
    let Some(day) = iso_day(value) else {
        return Some(ApplyByCode::Invalid);
    };
    if value == stored {
        return None;
    }
    let (min, max) = apply_by_window(now_ms);
    (day < min.as_str() || day > max.as_str()).then_some(ApplyByCode::Invalid)
}

/// For a refusal: the days it had to be in, `<min>..<max>`.
#[must_use]
pub fn apply_by_detail(now_ms: i64) -> String {
    let (min, max) = apply_by_window(now_ms);
    format!("{min}..{max}")
}

/// As sent, of whatever type.
#[must_use]
pub fn apply_by_of(attributes: Option<&Value>) -> Option<&Value> {
    attributes?.as_object()?.get(APPLY_BY_KEY)
}

/// From the `attributes` column. None too when the text cannot be read.
#[must_use]
pub fn stored_apply_by(attributes: Option<&str>) -> Option<Value> {
    let attributes = json::parse(attributes?).ok()?;
    apply_by_of(Some(&attributes)).cloned()
}

/// `validThrough` of the job's structured data: the end of the day in Vietnam.
#[must_use]
pub fn valid_through_of(v: Option<&Value>) -> Option<String> {
    iso_day(v).map(|day| format!("{day}T23:59:59+07:00"))
}

/// `/\bEnoNativeApp\/\d+\s+(?:ios|android)-native\b/`: the native apps' own post forms, which do not ask for a day yet. Not the older
/// app, which shows the site's form and ends in a bare `EnoNativeApp/1`.
#[must_use]
pub fn native_form_client(user_agent: Option<&str>) -> bool {
    const NAME: &str = "EnoNativeApp/";
    let user_agent = user_agent.unwrap_or_default();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    user_agent.match_indices(NAME).any(|(at, _)| {
        let version = &user_agent[at + NAME.len()..];
        let after = version.trim_start_matches(|c: char| c.is_ascii_digit());
        let platform = after.trim_start_matches(is_space);
        let rest = platform
            .strip_prefix("ios")
            .or_else(|| platform.strip_prefix("android"))
            .and_then(|rest| rest.strip_prefix("-native"));
        !user_agent[..at].ends_with(is_word)
            && after.len() < version.len()
            && platform.len() < after.len()
            && rest.is_some_and(|rest| !rest.starts_with(is_word))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `{"v": …}` is a value, `{}` is undefined.
    fn maybe(v: &Value) -> Option<&Value> {
        v.get("v")
    }

    /// `[function, input, answer]` from `oracle/pure.ts`. `SHARED_LIB_6_FULL=<folder>` takes the unpacked full recording.
    #[test]
    fn answers_as_typescript() {
        let small = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let folder = std::env::var("SHARED_LIB_6_FULL").unwrap_or_else(|_| small.to_owned());
        let text =
            std::fs::read_to_string(format!("{folder}/shared-lib-6-apply-by.jsonl")).unwrap();
        for line in text.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let given = &case[1];
            let wrap = |v: Option<Value>| v.map_or(json!({}), |v| json!({ "v": v }));
            let answer = match case[0].as_str().unwrap() {
                "now" => {
                    let now = given.as_i64().unwrap();
                    let (min, max) = apply_by_window(now);
                    json!([vn_day(now), min, max, apply_by_detail(now)])
                }
                "problem" => {
                    let now = given[1].as_i64().unwrap();
                    let required = given[2].as_bool().unwrap();
                    let problem =
                        apply_by_problem(maybe(&given[0]), now, required, maybe(&given[3]));
                    json!(problem.map(ApplyByCode::as_str))
                }
                "through" => json!([
                    given.as_str().is_some_and(is_iso_day),
                    valid_through_of(Some(given))
                ]),
                "of" => wrap(apply_by_of(maybe(given)).cloned()),
                "stored" => wrap(stored_apply_by(given.as_str())),
                "native" => json!(native_form_client(given.as_str())),
                _ => Value::Null,
            };
            assert_eq!(answer, case[2], "{} of {given}", case[0]);
        }
        assert!(text.lines().count() >= 400);
    }
}
