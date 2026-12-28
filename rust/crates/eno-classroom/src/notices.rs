//! `src/lib/classroom/notices.ts`; unit `shared:lib/classroom#3`, note `shared-lib_classroom-3.md`.
//!
//! The words every consent is given to, exactly as the page shows them: their hash goes into the consent record. The texts come from
//! `rust/contract/classroom-texts.json`; the labels and paragraphs one by one are the page's and stay in TypeScript.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

pub const PERSONA_AI_NOTICE_VERSION: &str = "2026-10-25";
pub const PHOTO_NOTICE_VERSION: &str = "2026-10-25";
pub const VOICE_NOTICE_VERSION: &str = "2026-11-09";
pub const PRACTICE_NOTICE_VERSION: &str = "2026-10-27c";
pub const TEACHER_VIEW_NOTICE_VERSION: &str = "2026-10-25";
pub const ADULT_NOTICE_VERSION: &str = "2026-10-25";
pub const GUARDIAN_NOTICE_VERSION: &str = "2026-10-25";
pub const ASSENT_VERSION: &str = "2026-10-25";

#[derive(Default, Deserialize)]
struct Notice {
    /// Only for the test: the constants above must be these.
    #[cfg(test)]
    version: String,
    body: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notices {
    persona_ai: Notice,
    photo: Notice,
    voice: Notice,
    practice: Notice,
    teacher_view: Notice,
    adult: Notice,
    guardian: Notice,
    assent: Notice,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texts {
    notices: Notices,
    /// Earlier practice notices whose agreements still hold.
    practice_still_covered: Vec<String>,
}

fn read_texts() -> serde_json::Result<Texts> {
    serde_json::from_str(include_str!("../../../contract/classroom-texts.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never served.
static TEXTS: LazyLock<Texts> = LazyLock::new(|| {
    read_texts().unwrap_or_else(|error| {
        tracing::error!(%error, "classroom-texts.json");
        Texts::default()
    })
});

/// Teacher: Write with AI.
pub fn persona_ai_notice_body() -> &'static str {
    &TEXTS.notices.persona_ai.body
}

/// Teacher: Use my photo.
pub fn photo_notice_body() -> &'static str {
    &TEXTS.notices.photo.body
}

/// Teacher: Make my voice. The lead-ins of the page are no part of it.
pub fn voice_notice_body() -> &'static str {
    &TEXTS.notices.voice.body
}

/// Learner: voice practice.
pub fn practice_notice_body() -> &'static str {
    &TEXTS.notices.practice.body
}

/// Learner: the teacher sees the reports.
pub fn teacher_view_notice_body() -> &'static str {
    &TEXTS.notices.teacher_view.body
}

pub fn adult_notice_body() -> &'static str {
    &TEXTS.notices.adult.body
}

pub fn guardian_notice_body() -> &'static str {
    &TEXTS.notices.guardian.body
}

/// The child's own yes.
pub fn assent_body() -> &'static str {
    &TEXTS.notices.assent.body
}

/// Whether a learner's practice agreement, by its recorded version, covers the notice in force.
#[must_use]
pub fn practice_consent_current(v: Option<&str>) -> bool {
    v.is_some_and(|v| {
        v == PRACTICE_NOTICE_VERSION || TEXTS.practice_still_covered.iter().any(|old| old == v)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::own_voice_script::tests::recorded;
    use serde_json::json;

    #[test]
    fn every_notice_is_the_one_of_the_typescript() {
        let read = read_texts().unwrap().notices;
        let ours = [
            (
                "personaAi",
                PERSONA_AI_NOTICE_VERSION,
                read.persona_ai,
                persona_ai_notice_body(),
            ),
            (
                "photo",
                PHOTO_NOTICE_VERSION,
                read.photo,
                photo_notice_body(),
            ),
            (
                "voice",
                VOICE_NOTICE_VERSION,
                read.voice,
                voice_notice_body(),
            ),
            (
                "practice",
                PRACTICE_NOTICE_VERSION,
                read.practice,
                practice_notice_body(),
            ),
            (
                "teacherView",
                TEACHER_VIEW_NOTICE_VERSION,
                read.teacher_view,
                teacher_view_notice_body(),
            ),
            (
                "adult",
                ADULT_NOTICE_VERSION,
                read.adult,
                adult_notice_body(),
            ),
            (
                "guardian",
                GUARDIAN_NOTICE_VERSION,
                read.guardian,
                guardian_notice_body(),
            ),
            ("assent", ASSENT_VERSION, read.assent, assent_body()),
        ];
        let rows = recorded("notice");
        assert_eq!(rows.len(), ours.len());
        for (row, (name, version, file, body)) in rows.iter().zip(ours) {
            // The file moves with the TypeScript; a constant that did not move with it fails here.
            assert_eq!(version, file.version, "{name}");
            assert_eq!(body, file.body, "{name}");
            assert_eq!(row[1..3], [json!(name), json!(version)]);
            assert_eq!(row[3], json!(body), "{name}");
        }
    }

    #[test]
    fn only_the_practice_notice_in_force_is_current() {
        for row in recorded("current") {
            assert_eq!(practice_consent_current(row[1].as_str()), row[2], "{row:?}");
        }
    }
}
