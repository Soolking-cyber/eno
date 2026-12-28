//! `src/lib/ai-retry.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! Which failures of an AI call are worth a second, paid attempt. An answer that is not the JSON it should be is a failure too:
//! [`unreadable_answer`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::claude_first::{AiError, GeminiError};
use js_compat::text;
use std::time::Duration;

/// Overloaded, too many, or gone for a moment.
const TRANSIENT_STATUSES: [u16; 6] = [408, 429, 500, 502, 503, 504];
const TIMEOUT_NAMES: [&str; 4] = [
    "AbortError",
    "TimeoutError",
    "ConnectTimeoutError",
    "HeadersTimeoutError",
];
const TIMEOUT_WORDS: [&str; 5] = ["timeout", "timed out", "aborted", "etimedout", "econnreset"];
/// What a body that is not the asked JSON is called in JavaScript.
const UNREADABLE: &str = "SyntaxError";

/// `new SyntaxError(code)`: the model's answer was not the JSON it should be. `code` is ours; the answer itself may hold what a person
/// wrote, so it is never part of an error.
#[must_use]
pub fn unreadable_answer(code: &'static str) -> AiError {
    AiError::Gemini(GeminiError {
        name: UNREADABLE.to_owned(),
        status: None,
        message: code.to_owned(),
    })
}

/// The HTTP status of a failure, if a server answered with one.
#[must_use]
pub fn ai_error_status(e: &AiError) -> Option<u16> {
    let status = match e {
        AiError::Claude(e) => e.status,
        AiError::Gemini(e) => e.status,
        _ => None,
    };
    status.filter(|status| (100..=599).contains(status))
}

/// A known status decides alone: the words of a permanent failure can name a time-out too.
#[must_use]
pub fn is_retryable_ai_error(e: &AiError) -> bool {
    if let Some(status) = ai_error_status(e) {
        return TRANSIENT_STATUSES.contains(&status);
    }
    let name = e.name();
    if name == UNREADABLE || TIMEOUT_NAMES.contains(&name) {
        return true;
    }
    let message = text::to_lower_case(&e.to_string());
    TIMEOUT_WORDS.iter().any(|word| message.contains(word))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiAttempt {
    pub model: String,
    /// Waited before the attempt.
    pub delay: Duration,
}

/// Exactly these attempts, in order, until one succeeds or fails for good. Without any attempt the answer is an error.
pub async fn with_ai_retry<T, F, Fut>(attempts: &[AiAttempt], mut run: F) -> Result<T, AiError>
where
    F: FnMut(&AiAttempt, usize) -> Fut,
    Fut: Future<Output = Result<T, AiError>>,
{
    let mut last = AiError::NotConfigured;
    for (index, attempt) in attempts.iter().enumerate() {
        if !attempt.delay.is_zero() {
            tokio::time::sleep(attempt.delay).await;
        }
        match run(attempt, index).await {
            Ok(value) => return Ok(value),
            Err(error) if is_retryable_ai_error(&error) => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::claude_first::ClaudeError;
    use serde::Deserialize;
    use std::cell::RefCell;
    use std::time::Instant;

    #[derive(Clone, Deserialize)]
    struct Failed {
        from: String,
        name: String,
        status: Option<u16>,
        message: String,
    }

    impl Failed {
        fn error(&self) -> AiError {
            match self.from.as_str() {
                "aborted" => AiError::Aborted,
                "no backup" => AiError::NoBackup {
                    why: self.message.clone(),
                },
                "claude" => AiError::Claude(ClaudeError {
                    name: Box::leak(self.name.clone().into_boxed_str()),
                    status: self.status,
                    message: self.message.clone(),
                }),
                _ => AiError::Gemini(GeminiError {
                    name: self.name.clone(),
                    status: self.status,
                    message: self.message.clone(),
                }),
            }
        }
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Case {
        One {
            error: Failed,
            status: Option<u16>,
            retryable: bool,
        },
        Run {
            delays: Vec<u64>,
            /// `None`: this attempt succeeds.
            script: Vec<Option<Failed>>,
            calls: Vec<(String, usize)>,
            paused: Vec<u64>,
            /// The index of the attempt whose value or error came out.
            ended: usize,
            ok: bool,
        },
    }

    /// Recorded by `w/shared-lib-5/oracle/pure.ts`.
    #[tokio::test]
    async fn as_the_typescript_decides_and_repeats() {
        let (mut ones, mut runs) = (0, 0);
        for line in include_str!("../tests/fixtures/ai-retry.jsonl").lines() {
            match serde_json::from_str::<Case>(line).unwrap() {
                Case::One {
                    error,
                    status,
                    retryable,
                } => {
                    let error = error.error();
                    assert_eq!(ai_error_status(&error), status, "{line}");
                    assert_eq!(is_retryable_ai_error(&error), retryable, "{line}");
                    ones += 1;
                }
                Case::Run {
                    delays,
                    script,
                    calls,
                    paused,
                    ended,
                    ok,
                } => {
                    let attempts: Vec<AiAttempt> = delays
                        .iter()
                        .enumerate()
                        .map(|(i, ms)| AiAttempt {
                            model: format!("m{i}"),
                            delay: Duration::from_millis(*ms),
                        })
                        .collect();
                    let seen = RefCell::new(Vec::new());
                    let started = Instant::now();
                    let got = with_ai_retry(&attempts, |attempt, index| {
                        seen.borrow_mut().push((attempt.model.clone(), index));
                        let answer = match &script[index] {
                            Some(failed) => Err(failed.error()),
                            None => Ok(index),
                        };
                        async move { answer }
                    })
                    .await;
                    assert!(started.elapsed() >= Duration::from_millis(paused.iter().sum()));
                    assert_eq!(seen.into_inner(), calls, "{line}");
                    match got {
                        Ok(index) => assert!(ok && index == ended, "{line}"),
                        Err(error) => {
                            assert!(!ok, "{line}");
                            let want = script[ended].as_ref().unwrap().error();
                            assert_eq!(error.to_string(), want.to_string(), "{line}");
                        }
                    }
                    runs += 1;
                }
            }
        }
        assert!(ones > 100 && runs > 100, "{ones} {runs}");
    }

    #[tokio::test]
    async fn an_unreadable_answer_is_worth_another_model() {
        let error = unreadable_answer("bio_unreadable_answer");
        assert!(is_retryable_ai_error(&error));
        assert_eq!(ai_error_status(&error), None);
        assert_eq!(error.to_string(), "bio_unreadable_answer");
        let none = with_ai_retry(&[], |_, _| async { Ok(()) }).await;
        assert!(none.is_err());
    }
}
