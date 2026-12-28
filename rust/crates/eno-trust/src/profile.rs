//! `src/lib/profile.ts`; unit `shared:lib#42`, note `shared-lib-42.md`.
//!
//! `ensureProfile` stays in Next until sign-in moves (decision 44): `eno_session::admin::Caller::profile` has Next make a missing row. What is
//! here is the rule for the picture a sign-in service hands over.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text;
use serde_json::Value;
use url::{Host, Url};

/// `providerAvatarUrl`: only a picture of a Google account, by its plain address. Any other could point anywhere.
#[must_use]
pub fn provider_avatar_url(v: &Value) -> Option<&str> {
    let raw = v.as_str().filter(|raw| text::utf16_len(raw) <= 2048)?;
    let url = Url::parse(raw).ok()?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().unwrap_or_default().is_empty()
        && url.port().is_none();
    let Some(Host::Domain(host)) = url.host() else {
        return None;
    };
    let google = host
        .strip_suffix("googleusercontent.com")
        .is_some_and(|before| before.is_empty() || before.ends_with('.'));
    (plain && google).then_some(raw)
}
