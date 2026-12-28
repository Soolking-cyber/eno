//! `src/lib/publish-funnel.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! One counter per day and outcome of a Publish tap. It counts and nothing else, and a failed count never reaches the caller.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::sqlx;
use js_compat::text::{trim, utf16_truncate};
use serde_json::Value;

/// In UTF-16 units; `publish_log()` cuts at the same place.
const MAX_OUTCOME_LEN: usize = 40;

/// The counter's name for the answer a publish is about to give. `error_code` is the `error` of its JSON body.
#[must_use]
pub fn publish_outcome(status: u16, error_code: Option<&Value>) -> String {
    if (200..300).contains(&status) {
        return "published".to_owned();
    }
    let code = error_code.and_then(Value::as_str).map_or("", trim);
    if code.is_empty() {
        return format!("http_{status}");
    }
    utf16_truncate(code, MAX_OUTCOME_LEN)
}

/// Silent on failure, as TypeScript.
pub async fn record_publish_outcome(db: &Db, outcome: &str) {
    if outcome.is_empty() {
        return;
    }
    let _ = sqlx::query("select publish_log($1)")
        .bind(utf16_truncate(outcome, MAX_OUTCOME_LEN))
        .execute(db.one_write())
        .await;
}

/// Several counters in one statement.
pub async fn record_publish_outcomes(db: &Db, outcomes: &[String]) {
    let list: Vec<String> = outcomes
        .iter()
        .filter(|o| !o.is_empty())
        .map(|o| utf16_truncate(o, MAX_OUTCOME_LEN))
        .collect();
    if list.is_empty() {
        return;
    }
    let _ = sqlx::query("select publish_log(o) from unnest($1::text[]) as o")
        .bind(list)
        .execute(db.one_write())
        .await;
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_the_typescript() {
        let cases = include_str!("../tests/fixtures/area-listings-4-outcome.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            // A cut through an emoji is half a pair in the recording; Postgres gets U+FFFD from Prisma too.
            let case = js_compat::json::parse(line).unwrap();
            let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
            assert_eq!(
                publish_outcome(status, case.get("code")),
                case["out"],
                "{line}"
            );
            n += 1;
        }
        assert!(n > 40);
    }
}
