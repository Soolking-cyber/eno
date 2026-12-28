//! `src/lib/teachers/text-screen.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! `teacherRefusedWords` only runs in the browser.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::publish_guard::{PublishBlockCode, assert_clean_contact_name, assert_clean_texts};

use crate::visa_mention::teacher_visa_mention;

/// Why a text of the profile may not be saved. `field` is its name in the form: only `fullName` has a screen of its own.
#[must_use]
pub fn teacher_text_refusal(field: &str, text: Option<&str>) -> Option<PublishBlockCode> {
    let text = text.filter(|text| !text.is_empty())?;
    let clean = if field == "fullName" {
        assert_clean_contact_name(Some(text))
    } else {
        assert_clean_texts(&[Some(text)])
    };
    match clean {
        Err(refusal) => Some(refusal.code),
        Ok(()) => teacher_visa_mention(text).then_some(PublishBlockCode::BannedWords),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `oracle/pure.ts` recorded them.
    #[test]
    fn refusals_as_the_typescript() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-texts.json"
        ))
        .unwrap();
        let texts = cases["refusals"].as_array().unwrap();
        assert!(texts.len() > 100);
        for case in texts {
            let got = teacher_text_refusal(case[0].as_str().unwrap(), case[1].as_str());
            assert_eq!(json!(got), case[2], "{case}");
        }
    }
}
