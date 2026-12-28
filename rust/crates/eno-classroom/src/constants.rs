//! `src/lib/classroom/constants.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Each list of words is also a CHECK of the database (`scripts/classroom-ddl.mjs`). The lists that no server code reads
//! (`SEAT_STATUSES`, `SESSION_STATUSES` and the like) are not here.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

/// A closed list of words, in the order of the TypeScript.
macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $(#[serde(rename = $word)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word),+
                }
            }

            /// Exactly this word.
            #[must_use]
            pub fn of(word: &str) -> Option<Self> {
                match word {
                    $($word => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use words;

/// `classroom.<base>`, which redirects to [`CLASSROOM_PATH`] on the app's own address.
pub const CLASSROOM_SUBDOMAIN: &str = "classroom";
pub const CLASSROOM_PATH: &str = "/classroom";

words! {
    /// `LEVELS`
    Level { A1 = "A1", A2 = "A2", B1 = "B1", B2 = "B2", C1 = "C1", C2 = "C2" }
}

/// Minutes per session a teacher may set for a seat.
pub const SESSION_MINUTES: [i32; 4] = [5, 10, 15, 20];

words! {
    /// `STRICTNESS`: soft corrects only what blocks meaning, strict every error it hears.
    Strictness { Soft = "soft", Balanced = "balanced", Strict = "strict" }
}

words! {
    /// `AVATAR_LOOKS`: the profile photo (voice only), a ready-made 3D avatar, or a 3D likeness of the teacher.
    AvatarLook { Photo = "photo", Library = "library", Custom = "custom" }
}

/// Closed for new requests (owner, 2026-10-26). Withdrawing one stays open always.
pub const LIKENESS_REQUESTS_OPEN: bool = false;
pub const BACKGROUND_UPLOADS_OPEN: bool = true;
/// Who may make their own voice: `staff`, or `all` once the legal amendment for voice is live. Deleting one is always open.
pub const OWN_VOICE_OPEN: &str = "staff";
/// The recording of an own voice: PCM16 mono at this rate.
pub const VOICE_RATE: i64 = 24_000;

/// The numbers the server holds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// One learner turn and the avatar's reply count as one.
    pub turns_per_session: i64,
    pub turn_seconds: i64,
    /// Longest drill clip that is scored. A longer one is not scored; its words count all the same.
    pub clip_seconds: i64,
    /// `turn_seconds` of 16 kHz mono PCM16, the header and a margin.
    pub turn_bytes: i64,
    /// A turn may still land this long after the session's end.
    pub deadline_grace_seconds: i64,
    /// The tutor starts to close with this much time left.
    pub wrap_up_seconds: i64,
    /// Only a session the learner spoke in counts.
    pub sessions_per_day: i64,
    /// Spoken in or not.
    pub starts_per_day: i64,
    pub sessions_per_week_max: i64,
    /// Never longer for a child under 13, whatever the seat says.
    #[serde(rename = "childUnder13Minutes")]
    pub child_under_13_minutes: i64,
    pub teacher_tests_per_day: i64,
    pub teacher_test_minutes: i64,
    pub invite_days: i64,
    /// New Spatius tokens while the session is live, after the first.
    pub token_mints_per_session: i64,
    /// How long a Spatius token outlives the session's end.
    pub token_grace_seconds: i64,
    /// The sessions of a removed seat are erased after this.
    pub removed_retention_days: i64,
    pub seats_per_teacher: i64,
    /// Without speaking for this long a student shows as inactive.
    pub inactive_days: i64,
    pub backgrounds_per_teacher: i64,
    pub tutors_per_teacher: i64,
    /// Of all teachers. Soniox allows 20; two stay spare.
    pub own_voices_total: i64,
    pub own_voice_attempts_per_day: i64,
    /// The sentences to read are good for this long, and once.
    pub voice_script_minutes: i64,
    pub voice_min_seconds: i64,
    pub voice_max_seconds: i64,
}

pub const LIMITS: Limits = Limits {
    turns_per_session: 80,
    turn_seconds: 45,
    clip_seconds: 46,
    turn_bytes: 1_500_000,
    deadline_grace_seconds: 30,
    wrap_up_seconds: 60,
    sessions_per_day: 1,
    starts_per_day: 3,
    sessions_per_week_max: 7,
    child_under_13_minutes: 10,
    teacher_tests_per_day: 3,
    teacher_test_minutes: 3,
    invite_days: 14,
    token_mints_per_session: 3,
    token_grace_seconds: 120,
    removed_retention_days: 90,
    seats_per_teacher: 30,
    inactive_days: 14,
    backgrounds_per_teacher: 12,
    tutors_per_teacher: 5,
    own_voices_total: 18,
    own_voice_attempts_per_day: 5,
    voice_script_minutes: 15,
    voice_min_seconds: 20,
    voice_max_seconds: 120,
};

/// From this age a child agrees in their own words too (Vietnam's data protection law).
pub const CHILD_ASSENT_AGE: i64 = 7;
/// Spatius' terms, section 11: below it no animated avatar until Spatius agrees in writing.
pub const SPATIUS_CHILD_AGE: i64 = 13;
/// From here on a person practises as themselves.
pub const ADULT_AGE: i64 = 18;

words! {
    /// `VOICE_STATUSES`: a teacher's own voice.
    VoiceStatus { Script = "script", Checking = "checking", Making = "making", Ready = "ready", Failed = "failed" }
}

words! {
    /// `VOICE_FAIL_REASONS`
    VoiceFailReason {
        NotScript = "not_script",
        TooQuiet = "too_quiet",
        Soniox = "soniox",
        Unusable = "unusable",
        Gone = "gone",
        Timeout = "timeout",
        SlotsFull = "slots_full",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The prices are read in `costs.rs`.
    #[test]
    fn as_the_typescript_has_them() {
        let recorded = include_str!("../../../contract/classroom-constants.json");
        let theirs: Value = serde_json::from_str(recorded).unwrap();
        let ours = json!({
            "note": theirs["note"],
            "PRICE": theirs["PRICE"],
            "CLASSROOM_SUBDOMAIN": CLASSROOM_SUBDOMAIN,
            "CLASSROOM_PATH": CLASSROOM_PATH,
            "LEVELS": Level::ALL,
            "SESSION_MINUTES": SESSION_MINUTES,
            "STRICTNESS": Strictness::ALL,
            "AVATAR_LOOKS": AvatarLook::ALL,
            "LIKENESS_REQUESTS_OPEN": LIKENESS_REQUESTS_OPEN,
            "BACKGROUND_UPLOADS_OPEN": BACKGROUND_UPLOADS_OPEN,
            "OWN_VOICE_OPEN": OWN_VOICE_OPEN,
            "VOICE_RATE": VOICE_RATE,
            "LIMITS": LIMITS,
            "CHILD_ASSENT_AGE": CHILD_ASSENT_AGE,
            "SPATIUS_CHILD_AGE": SPATIUS_CHILD_AGE,
            "ADULT_AGE": ADULT_AGE,
            "VOICE_STATUSES": VoiceStatus::ALL,
            "VOICE_FAIL_REASONS": VoiceFailReason::ALL,
        });
        assert_eq!(ours, theirs);
        for reason in VoiceFailReason::ALL {
            assert_eq!(json!(reason), reason.as_str());
            assert_eq!(VoiceFailReason::of(reason.as_str()), Some(*reason));
        }
        assert_eq!(Level::of("a1"), None);
    }
}
