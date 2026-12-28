//! `src/lib/adsense.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
//!
//! Everything a browser does with the ads stays in TypeScript (decision 9). Here is what the consent record says about them.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::trim;

/// The first version of the consent text that names the ads.
pub const ADSENSE_COPY_VERSION: &str = "2026-11-29e";
/// When the ads went live, in seconds.
pub const ADSENSE_LIVE_S: f64 = 1_795_971_600.0;

/// The answer predates the ads, and was not given to a text that named them: ask again.
#[must_use]
pub fn ads_reask_due(
    answer_ts: Option<f64>,
    record: Option<&str>,
    current_copy_version: &str,
) -> bool {
    !copy_record_names_ads(record, answer_ts, current_copy_version)
        && answer_ts.is_none_or(|ts| ts < ADSENSE_LIVE_S)
}

/// The record `<seconds>.<copy version>` belongs to this answer, and that version named the ads.
#[must_use]
pub fn copy_record_names_ads(
    raw: Option<&str>,
    answer_ts: Option<f64>,
    current_copy_version: &str,
) -> bool {
    let (Some(raw), Some(answer_ts)) = (raw, answer_ts) else {
        return false;
    };
    let Some((seconds, version)) = trim(raw).split_once('.') else {
        return false;
    };
    let digits = (1..=12).contains(&seconds.len()) && seconds.bytes().all(|b| b.is_ascii_digit());
    digits
        && is_version(version)
        && seconds.parse() == Ok(answer_ts)
        && version >= ADSENSE_COPY_VERSION
        && js_compat::order::compare_utf16(version, current_copy_version).is_le()
}

/// `\d{4}-\d{2}-\d{2}[a-z]?`
fn is_version(version: &str) -> bool {
    let bytes = version.as_bytes();
    matches!(bytes.len(), 10 | 11)
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => b.is_ascii_lowercase(),
            _ => b.is_ascii_digit(),
        })
}
