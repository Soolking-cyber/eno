//! `src/lib/auth-finish.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! The end of every sign-in, one for all ways in, so that nobody misses the first steps of a new account.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Display;

use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use eno_base::auth_policy::{OnboardingState, OnboardingStep, pending_onboarding_step};
use eno_core::onboarding_gate::resumes_in_place;
use js_compat::url::encode_component;
use url::{ParseError, Url};

use crate::auth_landing::{next_pathname, without_auth_error};

/// ⛔ Never cached: it carries the cookies of a session, which the next visitor would get.
///
/// # Errors
/// When `to` is not a whole address.
pub fn auth_redirect(to: &str) -> Result<Response, ParseError> {
    let to = Url::parse(to)?;
    // A parsed address is ASCII without control characters.
    let to = HeaderValue::from_str(to.as_str()).map_err(|_| ParseError::InvalidDomainCharacter)?;
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::TEMPORARY_REDIRECT;
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, to);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    Ok(response)
}

/// Where the person goes: `next`, or first `/onboard` when the new account still has a step open.
///
/// `profile` makes the account's profile if there is none and answers with it (`ensure_profile` of `eno_trust`); None when nobody signed
/// in. If it fails, the sign-in still works and the person goes to `next`. `next` has been through `safe_next_path`.
pub async fn finish_sign_in_path<E: Display>(
    profile: Option<impl Future<Output = Result<OnboardingState, E>>>,
    next: &str,
) -> String {
    path_after(profile, next, |path| resumes_in_place(Some(path))).await
}

async fn path_after<E: Display>(
    profile: Option<impl Future<Output = Result<OnboardingState, E>>>,
    next: &str,
    resumes_in_place: impl Fn(&str) -> bool,
) -> String {
    let next_clean = without_auth_error(next);
    let Some(profile) = profile else {
        return next_clean;
    };
    let mut profile = match profile.await {
        Ok(profile) => profile,
        Err(error) => {
            tracing::error!(%error, "[auth] ensureProfile");
            return next_clean;
        }
    };
    let Some(step) = pending_onboarding_step(Some(&profile)) else {
        return next_clean;
    };
    // ⛔ A page that keeps its place asks for the account type itself, when it publishes. Any other open step still comes first.
    if step == OnboardingStep::AccountType && resumes_in_place(&next_pathname(next)) {
        profile.account_type = Some("individual".to_owned());
        if pending_onboarding_step(Some(&profile)).is_none() {
            return next_clean;
        }
    }
    format!("/onboard?next={}", encode_component(&next_clean))
}

/// [`finish_sign_in_path`] as a redirect.
///
/// # Errors
/// When `origin` and the path are not an address.
pub async fn finish_sign_in<E: Display>(
    profile: Option<impl Future<Output = Result<OnboardingState, E>>>,
    origin: &str,
    next: &str,
) -> Result<Response, ParseError> {
    auth_redirect(&format!(
        "{origin}{}",
        finish_sign_in_path(profile, next).await
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::auth_landing::tests::recorded;
    use serde_json::{Value, json};

    fn shown(response: Result<Response, ParseError>) -> Value {
        let Ok(response) = response else {
            return Value::Null;
        };
        let headers = response.headers().iter();
        let mut headers: Vec<_> = headers
            .map(|(name, value)| [name.as_str(), value.to_str().unwrap()])
            .collect();
        headers.sort_unstable();
        json!([response.status().as_u16(), headers])
    }

    /// `"fails"` is a profile that cannot be made, null nobody signed in.
    fn profile(given: &Value) -> Option<std::future::Ready<Result<OnboardingState, &'static str>>> {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let answer = match given {
            Value::Null => return None,
            Value::Object(p) => Ok(OnboardingState {
                account_type: text(&p["accountType"]),
                phone: text(&p["phone"]),
            }),
            _ => Err("no database"),
        };
        Some(std::future::ready(answer))
    }

    #[test]
    fn a_redirect_is_typescripts() {
        let cases = recorded("redirect");
        assert!(cases.len() >= 20, "{}", cases.len());
        for (given, answer) in cases {
            assert_eq!(
                shown(auth_redirect(given.as_str().unwrap())),
                answer,
                "{given}"
            );
        }
    }

    #[tokio::test]
    async fn a_sign_in_ends_as_in_typescript() {
        let cases = recorded("finish");
        assert!(cases.len() >= 100, "{}", cases.len());
        for (given, answer) in cases {
            let keeps = answer[0].as_bool().unwrap();
            let path = path_after(profile(&given[0]), given[2].as_str().unwrap(), |_| keeps).await;
            assert_eq!(answer[1], json!(path), "{given}");
        }
    }

    #[tokio::test]
    async fn the_whole_answer_is_typescripts() {
        for (given, answer) in recorded("finish") {
            let [origin, next] = [1, 2].map(|i| given[i].as_str().unwrap());
            let response = finish_sign_in(profile(&given[0]), origin, next).await;
            assert_eq!(shown(response), answer[2], "{given}");
        }
    }
}
