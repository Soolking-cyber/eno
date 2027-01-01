//! `src/lib/turnstile-verify.ts`; unit `area:auth#3`, note `area-auth-3.md`.
//!
//! Not here: `turnstileConfigured`, which nobody calls (decision 2), and `src/lib/zalo-zns.ts`, which stays in TypeScript with the
//! phone sign-in (decision 58).

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::consent_value::is_production_eno_host;
use eno_core::cx::Config;
use eno_fetch::{Bounds, Call, Fetch};
use js_compat::{
    json::stringify,
    text::{trim, utf16_len},
    url::stringify_query,
    value::{to_number, to_text, truthy},
};
use serde_json::Value;

const VERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
/// Cloudflare being slow must not become sign-in being broken.
const LIMIT: Duration = Duration::from_secs(5);
/// Chosen: a verdict has a few hundred bytes. TypeScript has no bound.
const MOST_BYTES: usize = 1 << 20;
/// In UTF-16 units: the most Cloudflare documents for a token.
const LONGEST_TOKEN: usize = 2048;
/// What Cloudflare says about our own request, never about the visitor's answer. ⛔ `bad-request` is not one of them: a malformed token
/// can provoke it.
const OUR_FAULT: [&str; 3] = [
    "missing-input-secret",
    "invalid-input-secret",
    "internal-error",
];

#[derive(Clone)]
pub struct TurnstileCfg {
    /// None: not configured, and then every visitor passes.
    secret: Option<String>,
    /// Cloudflare. The test of a whole route has a server of its own in its place.
    url: String,
}

impl TurnstileCfg {
    /// Reads `TURNSTILE_SECRET_KEY`.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let secret = config.get("TURNSTILE_SECRET_KEY").map(trim);
        let url = VERIFY_URL;
        #[cfg(test)]
        let url = config.get("TEST_TURNSTILE_URL").unwrap_or(url);
        Self {
            secret: secret.filter(|s| !s.is_empty()).map(str::to_owned),
            url: url.to_owned(),
        }
    }
}

/// It holds a secret, which must not reach a log.
impl std::fmt::Debug for TurnstileCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnstileCfg").finish_non_exhaustive()
    }
}

/// Whether the visitor may go on: the token is genuine, or no secret is configured. The widget makes no token then, and a route that
/// asked for one would lock everybody out.
///
/// With a secret, a missing or refused token is always `false`. Trouble on our side or Cloudflare's (wrong secret, no answer) lets the
/// visitor through and logs an error: nobody was checked then, and a refusal would add an outage to that.
///
/// `token` is the field of the request body as it came, of whatever type. `request_host` is the `Host` header: a request to a live eno
/// site needs a token made on a live eno site, because the widget also runs on `localhost`.
pub async fn verify_turnstile(
    cfg: &TurnstileCfg,
    fetch: &Fetch,
    token: Option<&Value>,
    ip: Option<&str>,
    request_host: Option<&str>,
) -> bool {
    live(&cfg.url)
        .verify(cfg, fetch, token, ip, request_host)
        .await
}

/// Cloudflare itself.
fn live(url: &str) -> Service<'_, fn(Option<&str>) -> bool> {
    Service {
        url,
        limit: LIMIT,
        is_live: is_production_eno_host,
    }
}

/// What a test replaces.
struct Service<'a, F> {
    url: &'a str,
    limit: Duration,
    is_live: F,
}

impl<F: Fn(Option<&str>) -> bool> Service<'_, F> {
    async fn verify(
        &self,
        cfg: &TurnstileCfg,
        fetch: &Fetch,
        token: Option<&Value>,
        ip: Option<&str>,
        request_host: Option<&str>,
    ) -> bool {
        let Some(secret) = &cfg.secret else {
            return true;
        };
        if !truthy(token) {
            return false;
        }
        // Checked before Cloudflare is asked: a genuine token is a text of bounded length.
        let token = token.and_then(Value::as_str);
        let Some(token) = token.filter(|t| utf16_len(t) <= LONGEST_TOKEN) else {
            tracing::warn!("[turnstile] rejected — token is not a well-formed string");
            return false;
        };
        let mut fields = vec![("secret", secret.as_str()), ("response", token)];
        // Advisory: a visitor whose address changes is not punished for it.
        fields.extend(ip.filter(|ip| !ip.is_empty()).map(|ip| ("remoteip", ip)));
        let call = Call::post(self.url).body(
            "application/x-www-form-urlencoded",
            stringify_query(&fields),
        );
        let answer = async {
            let reply = fetch
                .send(call, Bounds::new(self.limit, MOST_BYTES))
                .await?;
            // Whatever the status: only the JSON counts.
            reply.json().await
        };
        let verdict = match answer.await {
            Ok(data) => self.judge(&data, request_host),
            Err(failure) => Err(failure.to_string()),
        };
        // The rate limits behind this call are what is left when it fails.
        verdict.unwrap_or_else(|why| {
            tracing::error!("[turnstile] verify unreachable — allowing: {why}");
            true
        })
    }

    /// `Err` where TypeScript throws, for an answer Cloudflare does not document.
    fn judge(&self, data: &Value, request_host: Option<&str>) -> Result<bool, String> {
        if data.is_null() {
            return Err("the answer is null".to_owned());
        }
        if !truthy(data.get("success")) {
            let codes = data.get("error-codes").filter(|codes| !codes.is_null());
            let ours = match codes {
                Some(Value::Array(codes)) => {
                    let ours = |c: &Value| c.as_str().is_some_and(|c| OUR_FAULT.contains(&c));
                    !codes.is_empty() && codes.iter().all(ours)
                }
                // Something else with a length above zero has no `every`.
                Some(Value::String(codes)) if !codes.is_empty() => {
                    return Err("error-codes is a text".to_owned());
                }
                Some(Value::Object(codes)) if to_number(codes.get("length")) > 0.0 => {
                    return Err("error-codes is an object".to_owned());
                }
                _ => false,
            };
            let codes = codes.map_or_else(|| "[]".to_owned(), text);
            if ours {
                tracing::error!(
                    "[turnstile] MISCONFIGURED — allowing sign-in; captcha is not protecting anything {codes}"
                );
            } else {
                tracing::warn!("[turnstile] rejected {codes}");
            }
            return Ok(ours);
        }
        if (self.is_live)(request_host) {
            let hostname = data.get("hostname").filter(|name| truthy(Some(name)));
            let Some(hostname) = hostname else {
                // Cloudflare's side, not the visitor's.
                tracing::error!("[turnstile] success without a hostname — not checked");
                return Ok(true);
            };
            if !(self.is_live)(Some(&to_text(Some(hostname)))) {
                tracing::warn!(
                    "[turnstile] rejected — token minted on another site {}",
                    text(hostname)
                );
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// For the log: on one line, whatever is in it.
fn text(value: &Value) -> String {
    stringify(value).unwrap_or_default()
}

#[cfg(test)]
#[path = "turnstile_verify_tests.rs"]
mod tests;
