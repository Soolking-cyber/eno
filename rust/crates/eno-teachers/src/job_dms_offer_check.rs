//! `src/lib/teachers/job-dms/offer-check.ts`; unit `shared:lib/teachers/job-dms#3`, note `shared-lib_teachers_job-dms-3.md`.
//!
//! The one question put to Jev about a post that is about to go to teachers: is its author really offering teaching work? A clear "no"
//! holds it.
//!
//! ⛔ The model is pinned and the wording is the measured one: another model or wording needs a new measurement. Without
//! an answer the rules decide alone. ⛔ Digits, addresses and links are taken out first, and nothing about a teacher is ever sent.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;
use std::time::Duration;

use eno_base::log::{ErrorInfo, log_error, log_info};
use eno_core::cx::Config;
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use js_compat::text::{is_space, trim, utf16_truncate};
use regress::Regex;
use serde_json::{Map, Value, json};

pub const OFFER_MODEL: &str = "jev-1.14.0";
/// Below this the post is held.
pub const OFFER_MIN: f64 = 0.25;
const OFFER_CHARS: usize = 1200;
const OFFER_DEADLINE: Duration = Duration::from_millis(2500);
/// Chosen: an answer has a few hundred bytes. TypeScript has no bound.
const MOST_BYTES: usize = 1 << 20;
const QUESTION: &str = "The author of this post offers paid work teaching or tutoring in Vietnam or online (a job, a private pupil, or a class that needs a cover teacher), and wants teachers to apply.";
const JEV_URL: &str = "https://api.typesafe.ai/v1/systemone";

/// The service that is asked.
#[derive(Clone)]
pub struct Jev {
    fetch: Fetch,
    /// None: not configured, and then nothing is asked.
    key: Option<String>,
    url: String,
    limit: Duration,
}

/// It holds a key, which must not reach a log.
impl std::fmt::Debug for Jev {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jev").finish_non_exhaustive()
    }
}

impl Jev {
    /// Reads `TYPESAFE_API_KEY`. `fetch` is the client for the internet.
    #[must_use]
    pub fn new(config: &Config, fetch: Fetch) -> Self {
        let key = config.get("TYPESAFE_API_KEY").map(trim);
        Self {
            fetch,
            key: key.filter(|key| !key.is_empty()).map(str::to_owned),
            url: JEV_URL.to_owned(),
            limit: OFFER_DEADLINE,
        }
    }
}

/// `[\p{L}\p{N}-]\.\p{L}{2,}` (a dot inside a word that could be an address) and `\p{Nd}`. `None` only if one does not compile, and a
/// test says they do; nothing is then sent.
static PATTERNS: LazyLock<Option<(Regex, Regex)>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some((u(r"[\p{L}\p{N}-]\.\p{L}{2}")?, u(r"\p{Nd}")?))
});

/// The words of a post without its contacts: every word with an `@`, a `://` or a dot that could be an address goes, and every digit
/// becomes `#`. "450.000 VND/hour" still reads as pay.
///
/// ⛔ Never a pattern for phone numbers instead: they also match salaries.
#[must_use]
pub fn offer_text(s: &str) -> String {
    let Some((address, digit)) = PATTERNS.as_ref() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for word in s.split(is_space).filter(|word| !word.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        if word.contains('@') || word.contains("://") || address.find(word).is_some() {
            out.push_str("[link]");
        } else {
            out.push_str(&digit.replace_all(word, "#"));
        }
    }
    utf16_truncate(&out, OFFER_CHARS)
}

/// Why there is no answer.
#[derive(Debug, PartialEq, Eq)]
enum Trouble {
    Status(u16),
    Timeout,
    Failed(String),
}

impl Trouble {
    fn log(self) {
        let field = |name: &str, value: Value| Map::from_iter([(name.to_owned(), value)]);
        match self {
            Self::Status(status) => {
                log_info("job_offer_check_http", field("status", status.into()));
            }
            Self::Timeout => {
                let ms = u64::try_from(OFFER_DEADLINE.as_millis()).unwrap_or(u64::MAX);
                log_info("job_offer_check_timeout", field("ms", ms.into()));
            }
            Self::Failed(message) => {
                let error = ErrorInfo {
                    name: Some("Error".to_owned()),
                    message,
                    stack: None,
                };
                log_error(error, field("op", "job_offer_check".into()));
            }
        }
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Timeout => Self::Timeout,
            other => Self::Failed(other.to_string()),
        }
    }
}

/// The probability that the post offers teaching work, or None when that was not checked.
pub async fn offer_probability(jev: &Jev, post: &str) -> Option<f64> {
    let key = jev.key.as_deref()?;
    ask(jev, key, post).await.unwrap_or_else(|trouble| {
        trouble.log();
        None
    })
}

async fn ask(jev: &Jev, key: &str, post: &str) -> Result<Option<f64>, Trouble> {
    let body = json!({
        "model": OFFER_MODEL,
        "state": format!("Post in a teaching-jobs group: {}", offer_text(post)),
        "questions": { "offer": { "type": "noul", "instructions": QUESTION } },
    });
    // The words go to this address and no other.
    let call = Call::post(jev.url.as_str())
        .bearer(key)
        .json(&body)
        .redirects(Redirects::Fail);
    let reply = jev
        .fetch
        .send(call, Bounds::new(jev.limit, MOST_BYTES))
        .await?;
    if !reply.ok() {
        return Err(Trouble::Status(reply.status()));
    }
    let answer = reply.json().await?;
    if answer.is_null() {
        return Err(Trouble::Failed("the answer is null".to_owned()));
    }
    let p = answer
        .pointer("/answers/offer/noul")
        .and_then(Value::as_f64);
    Ok(p.filter(|p| (0.0..=1.0).contains(p)))
}

#[cfg(test)]
#[path = "job_dms_offer_check_tests.rs"]
mod tests;
