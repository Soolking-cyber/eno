//! `src/lib/auth/facebook.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Is "Continue with Facebook" switched on in GoTrue? Its settings are the one source of truth: every button follows them without a deploy.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use eno_core::cx::Config;
use eno_fetch::{Bounds, Call, Failure, Fetch};
use serde_json::Value;
use tokio::{sync::watch, time::Instant};

const KEEP: Duration = Duration::from_secs(10 * 60);
/// Off, but only briefly: a broken probe must not pass for "Facebook is off" for long.
const KEEP_FAILED: Duration = Duration::from_secs(60);
/// TypeScript has no bound for the size.
const BOUNDS: Bounds = Bounds::new(Duration::from_millis(1500), 1 << 20);

/// One for the service: it keeps the answer, and callers that come together share one question.
#[derive(Clone)]
pub struct FacebookProbe(Arc<Probe>);

struct Probe {
    /// Address and key. None: not configured, so Facebook is off.
    settings: Option<(String, String)>,
    fetch: Fetch,
    bounds: Bounds,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    answer: Option<Answer>,
    running: Option<watch::Receiver<Option<bool>>>,
}

#[derive(Clone, Copy)]
struct Answer {
    on: bool,
    until: Instant,
}

impl fmt::Debug for FacebookProbe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FacebookProbe").finish_non_exhaustive()
    }
}

/// `value.replace(/^"|"$/g, '')`: a stored value can carry its quotes.
pub(crate) fn unquoted(value: &str) -> &str {
    let value = value.strip_prefix('"').unwrap_or(value);
    value.strip_suffix('"').unwrap_or(value)
}

impl FacebookProbe {
    /// Reads `NEXT_PUBLIC_SUPABASE_URL` and `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`. `fetch`: the client for the internet; the public
    /// address is asked on purpose.
    #[must_use]
    pub fn new(config: &Config, fetch: Fetch) -> Self {
        let base = config
            .get("NEXT_PUBLIC_SUPABASE_URL")
            .map(unquoted)
            .map(|base| base.strip_suffix('/').unwrap_or(base))
            .filter(|base| !base.is_empty());
        let key = config.get("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY");
        Self(Arc::new(Probe {
            settings: base
                .zip(key)
                .map(|(base, key)| (format!("{base}/auth/v1/settings"), key.to_owned())),
            fetch,
            bounds: BOUNDS,
            known: Mutex::default(),
        }))
    }

    pub async fn enabled(&self) -> bool {
        let mut running = match self.look() {
            Ok(on) => return on,
            Err(running) => running,
        };
        let answer = running.wait_for(Option::is_some).await;
        answer.is_ok_and(|on| *on == Some(true))
    }

    /// The kept answer, without waiting; None when there is none, and then a question is on its way. For a page, which must never wait for
    /// GoTrue.
    ///
    /// Must be called in a Tokio runtime.
    #[must_use]
    pub fn cached(&self) -> Option<bool> {
        self.look().ok()
    }

    /// The kept answer, or the question that is running now.
    fn look(&self) -> Result<bool, watch::Receiver<Option<bool>>> {
        let mut known = self.0.known();
        if let Some(answer) = known.answer.filter(|answer| answer.until > Instant::now()) {
            return Ok(answer.on);
        }
        // Closed: its task is gone without an answer.
        let running = known.running.clone();
        if let Some(running) = running.filter(|running| running.has_changed().is_ok()) {
            return Err(running);
        }
        let (tell, running) = watch::channel(None);
        if self.0.settings.is_none() {
            known.answer = Some(Answer {
                on: false,
                until: Instant::now() + KEEP,
            });
            tell.send_replace(Some(false));
            return Err(running);
        }
        known.running = Some(running.clone());
        let probe = Arc::clone(&self.0);
        // In a task of its own, so that a caller who leaves does not stop it for the others. It only reads: the service need not wait for
        // it at its end.
        tokio::spawn(async move {
            let (on, keep) = probe.ask().await;
            let until = Instant::now() + keep;
            let mut known = probe.known();
            known.answer = Some(Answer { on, until });
            known.running = None;
            tell.send_replace(Some(on));
        });
        Err(running)
    }
}

impl Probe {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answer, and how long it holds.
    async fn ask(&self) -> (bool, Duration) {
        match self.settings().await {
            Ok(Ok(on)) => (on, KEEP),
            Ok(Err(status)) => {
                tracing::warn!(status, "[facebook] settings probe refused");
                (false, KEEP_FAILED)
            }
            Err(name) => {
                tracing::warn!(name, "[facebook] settings probe failed");
                (false, KEEP_FAILED)
            }
        }
    }

    /// The inner error is the status of a refusal, the outer one the name of what JavaScript throws.
    async fn settings(&self) -> Result<Result<bool, u16>, &'static str> {
        let Some((url, key)) = &self.settings else {
            return Ok(Ok(false));
        };
        let name = |failure: Failure| match failure {
            Failure::Timeout => "TimeoutError",
            Failure::NotJson => "SyntaxError",
            _ => "TypeError",
        };
        let call = Call::get(url).secret("apikey", key);
        let reply = self.fetch.send(call, self.bounds).await.map_err(name)?;
        if !reply.ok() {
            return Ok(Err(reply.status()));
        }
        let body = reply.json().await.map_err(name)?;
        if body.is_null() {
            return Err("TypeError");
        }
        let on = body.get("external").and_then(|on| on.get("facebook"));
        Ok(Ok(on == Some(&Value::Bool(true))))
    }
}

#[cfg(test)]
#[path = "facebook_tests.rs"]
mod tests;
