//! `src/lib/api/publish-blocked-message.ts`; unit `shared:lib/api#3`, note `shared-lib_api-3.md`.
//!
//! The sentences are exported from the TypeScript to `contract/publish-refusals.json`, one for each code; `{window}` stands where the
//! first and last day of "Apply by" go. The two sentences about a provider's licence depend on more and are made in `eno-trust`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, sync::LazyLock};

use eno_base::publish_guard::PublishBlockCode;
use eno_trust::licence_check_copy::provider_licence_api_message;
use indexmap::IndexMap;

fn read_sentences() -> serde_json::Result<IndexMap<PublishBlockCode, Box<str>>> {
    serde_json::from_str(include_str!("../../../contract/publish-refusals.json"))
}

/// The file is compiled in and a test reads it, so the empty table is never used.
static SENTENCES: LazyLock<IndexMap<PublishBlockCode, Box<str>>> = LazyLock::new(|| {
    read_sentences().unwrap_or_else(|error| {
        tracing::error!(%error, "publish-refusals.json");
        IndexMap::new()
    })
});

/// The English sentence a partner gets for a refused listing, the same over `/api/v1` and MCP. `detail` is the refusal's own: the
/// window `<first day>..<last day>` for "Apply by", `<field>:<reason>` for a licence; the other sentences do not depend on it.
#[must_use]
pub fn publish_blocked_api_message(
    code: PublishBlockCode,
    detail: Option<&str>,
) -> Cow<'static, str> {
    use PublishBlockCode as Code;
    let sentence = SENTENCES.get(&code).map_or(code.as_str(), AsRef::as_ref);
    match code {
        Code::ProviderLicenceRequired => provider_licence_api_message(true, detail).into(),
        Code::ProviderLicenceInvalid => provider_licence_api_message(false, detail).into(),
        Code::ApplyByRequired | Code::ApplyByInvalid => {
            let window = detail.and_then(window).unwrap_or_default();
            sentence.replace("{window}", &window).into()
        }
        _ => sentence.into(),
    }
}

/// ` (2026-12-26 to 2027-06-23)`. Whether the days exist is not asked.
fn window(detail: &str) -> Option<String> {
    let day = |text: &str| {
        text.len() == 10
            && text.bytes().enumerate().all(|(at, b)| match at {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
    };
    let (first, last) = detail.split_once("..")?;
    (day(first) && day(last)).then(|| format!(" ({first} to {last})"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize as _;
    use serde_json::Value;

    use super::*;
    use crate::sandbox::tests::recorded;

    /// Lines of `[code, detail, sentence]`.
    fn compare(about_licence: bool) {
        let mut compared = 0;
        for line in recorded(
            "publish-refusals",
            include_str!("../tests/fixtures/publish-refusals.jsonl"),
        ) {
            let code = PublishBlockCode::deserialize(&line[0]).unwrap();
            assert_eq!(code.as_str(), line[0]);
            if code.as_str().starts_with("provider_licence_") == about_licence {
                let got = publish_blocked_api_message(code, line[1].as_str());
                assert_eq!(Value::from(got), line[2], "{line}");
                compared += 1;
            }
        }
        assert!(compared > 40);
    }

    #[test]
    fn every_refusal_reads_as_in_typescript() {
        compare(false);
    }

    #[test]
    fn licence_refusals_read_as_in_typescript() {
        compare(true);
    }

    #[test]
    fn only_the_two_with_a_window_have_a_mark() {
        let sentences = read_sentences().unwrap();
        assert_eq!(sentences.len(), 28);
        for (code, sentence) in sentences {
            let has_window = matches!(
                code,
                PublishBlockCode::ApplyByRequired | PublishBlockCode::ApplyByInvalid
            );
            assert_eq!(
                sentence.matches("{window}").count(),
                usize::from(has_window)
            );
            assert_eq!(
                sentence.matches(['{', '}']).count(),
                2 * usize::from(has_window)
            );
        }
    }
}
