//! `src/lib/tiktok-consent.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! Whether an answer to the consent card covers TikTok: only one given after the card named it.

#![warn(unused, clippy::all, clippy::todo)]

use serde_json::Value;

/// The first version of the card that named TikTok.
pub const TIKTOK_COPY_VERSION: &str = "2026-10-12";

/// The first full day in Vietnam on which every card named it: 13 October 2026, 00:00. Seconds since 1970.
pub const TIKTOK_NAMED_FROM_S: i64 = 1_791_824_400;

/// Advertising on, in an answer given at `ts` (seconds) or later than the card named TikTok.
#[must_use]
pub fn consent_covers_tiktok(d: bool, ts: Option<u64>) -> bool {
    d && ts.is_some_and(|ts| ts >= TIKTOK_NAMED_FROM_S.unsigned_abs())
}

/// One `consent.recorded` row of the audit log.
#[derive(Clone, Debug)]
pub struct ConsentRecordRow {
    pub detail: Value,
    /// When our own server wrote it, in seconds.
    pub recorded_at_s: Option<i64>,
}

/// Whether the record shows that advertising was switched on under a card that named TikTok. `rows` are all of one consent id, the oldest
/// first; `answered_at` is the time in the visitor's cookie, which must be the newest row's. ⛔ Whatever cannot be read is a no.
#[must_use]
pub fn records_name_tiktok(rows: &[ConsentRecordRow], answered_at: u64, current: &str) -> bool {
    let Some(newest) = rows.last() else {
        return false;
    };
    // Saving the card again keeps the words under which it was switched on.
    let mut switched_on: Option<&ConsentRecordRow> = None;
    for row in rows {
        let Some(detail) = row.detail.as_object() else {
            return false;
        };
        if detail.get("d") == Some(&Value::Bool(true)) {
            switched_on = switched_on.or(Some(row));
        } else {
            switched_on = None;
        }
    }
    let answered = newest.detail.get("clientTs").and_then(Value::as_f64);
    // The cookie's time has at most twelve digits, so it is exact.
    if answered != Some(answered_at as f64) {
        return false;
    }
    let Some(on) = switched_on else {
        return false;
    };
    let version = on.detail.get("copyVersion").and_then(Value::as_str);
    version.is_some_and(|v| is_copy_version(v) && v >= TIKTOK_COPY_VERSION && v <= current)
        && on.recorded_at_s.is_some_and(|at| at >= TIKTOK_NAMED_FROM_S)
}

/// `^\d{4}-\d{2}-\d{2}[a-z]?$`
fn is_copy_version(v: &str) -> bool {
    let (day, letter) = v.as_bytes().split_at(v.len().min(10));
    day.len() == 10
        && day.iter().enumerate().all(|(at, b)| match at {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
        && matches!(letter, [] | [b'a'..=b'z'])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_base::consent_value::CONSENT_COPY_VERSION;

    use super::*;

    /// What `oracle/pure.ts` recorded: rows, the time in the cookie, the answer. `AREA_TEACHERS_3_FULL`: the folder with the whole
    /// recordings, unpacked.
    #[test]
    fn the_record_is_read_as_typescript_reads_it() {
        let recorded: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/area-teachers-3-consent.json"
        ))
        .unwrap();
        assert_eq!(
            recorded["constants"],
            serde_json::json!([
                TIKTOK_COPY_VERSION,
                TIKTOK_NAMED_FROM_S,
                CONSENT_COPY_VERSION
            ])
        );
        let covers = recorded["covers"].as_array().unwrap();
        for case in covers {
            let got = consent_covers_tiktok(case[0].as_bool().unwrap(), case[1].as_u64());
            assert_eq!(got, case[2], "{case}");
        }
        let mut records = recorded["records"].as_array().unwrap().clone();
        if let Ok(folder) = std::env::var("AREA_TEACHERS_3_FULL") {
            let whole = std::fs::read_to_string(format!("{folder}/consent.jsonl")).unwrap();
            records = whole
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        }
        let mut yes = 0;
        for case in &records {
            let row = |row: &Value| ConsentRecordRow {
                detail: row[0].clone(),
                recorded_at_s: row[1].as_i64(),
            };
            let rows: Vec<_> = case[0].as_array().unwrap().iter().map(row).collect();
            let current = case[2].as_str().unwrap();
            let got = records_name_tiktok(&rows, case[1].as_u64().unwrap(), current);
            assert_eq!(got, case[3], "{case}");
            yes += usize::from(got);
        }
        assert!(covers.len() > 5 && records.len() > 200 && yes > 30, "{yes}");
    }
}
