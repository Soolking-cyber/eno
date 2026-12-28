//! `src/lib/api/errors.ts`; unit `gap-lib#6`, note `gap-lib-6.md`.
//!
//! The list itself (`ALL`) is `rust/contract/errors.json`, and [`code!`] refuses any other text while compiling: that takes the place of
//! `ApiErrorCode` and of the subset checks at the end of the TypeScript file. A code never decides the status, so there is no table for it.
//! `apiErrorCode()` reads answers in the browser and has no caller on the server; it is not here.

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

pub use eno_guard::{ErrorCode, code};

/// An `error` text the vocabulary does not hold, such as `Invalid body`: the wire has it today, so it stays letter by letter. Each use is a
/// line of 1.5 in the note.
pub fn unlisted_error(status: StatusCode, error: &'static str) -> Response {
    eno_guard::error_text(status, error)
}

/// `{ error: 'notice_changed', notice }`: the page showed an older notice than the one in force. The routes answer it with 409.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct NoticeChanged<'a> {
    error: &'static str,
    pub notice: &'a str,
}

impl<'a> NoticeChanged<'a> {
    #[must_use]
    pub const fn new(notice: &'a str) -> Self {
        const ERROR: &str = "notice_changed";
        // The text is checked against the list while compiling, as `code!` does.
        const _: ErrorCode = ErrorCode::known(ERROR);
        Self {
            error: ERROR,
            notice,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::panic::catch_unwind;

    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use eno_guard::{ApiError, Json};
    use serde_json::Value;

    use super::*;

    /// Recorded from the TypeScript by the unit's `oracle/cases.ts`.
    const CASES: &str = include_str!("../tests/fixtures/errors.jsonl");

    fn cases(kind: &str) -> Vec<Vec<Value>> {
        let all = CASES
            .lines()
            .map(|line| serde_json::from_str::<Vec<Value>>(line).unwrap());
        let found: Vec<_> = all.filter(|case| case[0] == kind).collect();
        assert!(!found.is_empty(), "no {kind} case");
        found
    }

    async fn assert_answer(answer: Response, case: &[Value]) {
        assert_eq!(u64::from(answer.status().as_u16()), case[2], "{case:?}");
        let headers: Vec<_> = answer
            .headers()
            .iter()
            .map(|(name, value)| serde_json::json!([name.as_str(), value.to_str().unwrap()]))
            .collect();
        assert_eq!(Value::from(headers), case[4], "{case:?}");
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(std::str::from_utf8(&body).unwrap(), case[3], "{case:?}");
    }

    fn is_known(text: &str) -> bool {
        let text: &'static str = text.to_owned().leak();
        catch_unwind(|| ErrorCode::known(text)).is_ok()
    }

    #[test]
    fn a_text_is_a_code_only_when_the_typescript_says_so() {
        for case in cases("code") {
            let text = case[1].as_str().unwrap();
            assert_eq!(Value::from(is_known(text)), case[2], "{text:?}");
        }
    }

    /// eno.vn builds with an empty services list, so `apiErrorCode()` knows none of those codes there either.
    #[test]
    fn every_code_of_the_marketplace_is_known_and_none_of_the_services() {
        let contract: Value =
            serde_json::from_str(include_str!("../../../contract/errors.json")).unwrap();
        for (list, expected) in [("codes", true), ("servicesOnlyCodes", false)] {
            let codes = contract[list].as_array().unwrap();
            assert!(!codes.is_empty(), "{list}");
            for code in codes {
                assert_eq!(is_known(code.as_str().unwrap()), expected, "{code}");
            }
        }
    }

    #[tokio::test]
    async fn an_unlisted_text_is_answered_as_next_answers_it() {
        for case in cases("text") {
            let text: &'static str = case[1].as_str().unwrap().to_owned().leak();
            let status = u16::try_from(case[2].as_u64().unwrap()).unwrap();
            let status = StatusCode::from_u16(status).unwrap();
            assert_answer(unlisted_error(status, text), &case).await;
        }
    }

    #[tokio::test]
    async fn a_changed_notice_is_named_after_the_error() {
        for case in cases("notice") {
            let body = Json(NoticeChanged::new(case[1].as_str().unwrap()));
            assert_answer((StatusCode::CONFLICT, body).into_response(), &case).await;
        }
    }

    #[tokio::test]
    async fn neither_case_nor_status_is_part_of_a_code() {
        assert_ne!(code!("Forbidden"), code!("forbidden"));
        assert_ne!(code!("Unauthorized"), code!("unauthorized"));
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let answer = ApiError::new(code!("forbidden"), status).into_response();
            assert_eq!(answer.status(), status);
            let body = to_bytes(answer.into_body(), 99).await.unwrap();
            assert_eq!(body, r#"{"error":"forbidden"}"#);
        }
    }
}
