//! `src/lib/classroom/costs.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! What a session costs at the vendors: an estimate in millionths of a dollar, kept on the row and never billed. List prices of
//! 2026-10-27; the TypeScript names the source of each.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::number::round;

/// Spatius, for each 6 seconds connected.
const SPATIUS_PER_CREDIT: f64 = 900.0;
/// Soniox listening: the open stream, silence included, and the speech in it.
const SONIOX_STREAM_PER_HOUR: f64 = 60_000.0;
const SONIOX_SPEECH_PER_HOUR: f64 = 60_000.0;
/// Soniox' voice: the speech made, and its text.
const SONIOX_VOICE_PER_HOUR: f64 = 700_000.0;
const SONIOX_VOICE_PER_CHAR: f64 = 1.2;
const VOICE_CHARS_PER_SECOND: f64 = 15.0;
/// Azure's pronunciation score.
const ASSESS_PER_HOUR: f64 = 1_300_000.0;
const TUTOR_PER_CALL: f64 = 560.0;
const WARM_UP_PER_SESSION: f64 = 250.0;
const REPORT_PER_CALL: f64 = 18_750.0;

#[derive(Clone, Debug)]
pub struct CostInput {
    /// Only `avatar` has a face to pay for.
    pub mode: String,
    pub used_seconds: i64,
    /// The learner's sound sent to be scored, failed calls included: they may be billed.
    pub assessed_ms: i64,
    /// The tutor's calls.
    pub ai_calls: i64,
    pub report_calls: i64,
    pub learner_speech_ms: i64,
    /// In UTF-16 units.
    pub avatar_chars: i64,
}

/// The steps of the sum are in the order of the TypeScript, so that the last digit is the same.
#[must_use]
pub fn estimate_cost_micro_usd(s: &CostInput) -> i64 {
    let used_seconds = s.used_seconds as f64;
    let avatar_chars = s.avatar_chars as f64;
    let face = if s.mode == "avatar" {
        (used_seconds / 6.0).ceil() * SPATIUS_PER_CREDIT
    } else {
        0.0
    };
    let listening = (used_seconds / 3600.0) * SONIOX_STREAM_PER_HOUR
        + (s.learner_speech_ms as f64 / 3_600_000.0) * SONIOX_SPEECH_PER_HOUR;
    let voice = (avatar_chars / VOICE_CHARS_PER_SECOND / 3600.0) * SONIOX_VOICE_PER_HOUR
        + avatar_chars * SONIOX_VOICE_PER_CHAR;
    let assess = (s.assessed_ms as f64 / 3_600_000.0) * ASSESS_PER_HOUR;
    let brain = s.ai_calls as f64 * TUTOR_PER_CALL
        + WARM_UP_PER_SESSION
        + s.report_calls as f64 * REPORT_PER_CALL;
    round(face + listening + voice + assess + brain) as i64
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_prices_are_those_of_the_typescript() {
        let recorded = include_str!("../../../contract/classroom-constants.json");
        let theirs: Value = serde_json::from_str(recorded).unwrap();
        let ours = [
            ("spatiusPerCredit", SPATIUS_PER_CREDIT),
            ("sonioxStreamPerHour", SONIOX_STREAM_PER_HOUR),
            ("sonioxSpeechPerHour", SONIOX_SPEECH_PER_HOUR),
            ("sonioxVoicePerHour", SONIOX_VOICE_PER_HOUR),
            ("sonioxVoicePerChar", SONIOX_VOICE_PER_CHAR),
            ("voiceCharsPerSecond", VOICE_CHARS_PER_SECOND),
            ("assessPerHour", ASSESS_PER_HOUR),
            ("tutorPerCall", TUTOR_PER_CALL),
            ("warmUpPerSession", WARM_UP_PER_SESSION),
            ("reportPerCall", REPORT_PER_CALL),
        ];
        let theirs = theirs["PRICE"].as_object().unwrap();
        assert_eq!(theirs.len(), ours.len());
        for (name, price) in ours {
            assert_eq!(theirs[name].as_f64(), Some(price), "{name}");
        }
    }

    #[test]
    fn as_the_typescript_counts() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-1-costs.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let n = |at: usize| case[at].as_i64().unwrap();
            let ours = estimate_cost_micro_usd(&CostInput {
                mode: case[0].as_str().unwrap().to_owned(),
                used_seconds: n(1),
                assessed_ms: n(2),
                ai_calls: n(3),
                report_calls: n(4),
                learner_speech_ms: n(5),
                avatar_chars: n(6),
            });
            assert_eq!(ours, n(7), "{line}");
            seen += 1;
        }
        assert!(seen > 1000, "{seen}");
    }
}
