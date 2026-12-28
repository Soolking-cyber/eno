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

#[cfg(test)]
mod tests {
    use super::provider_avatar_url;
    use serde_json::{Value, json};

    /// `[value, kept]`, from the TypeScript.
    #[test]
    fn as_typescript() -> serde_json::Result<()> {
        let lines = include_str!("../tests/fixtures/shared-lib-42-avatar.jsonl").lines();
        let mut kept_ones = 0;
        for line in lines {
            let (value, kept): (Value, bool) = serde_json::from_str(line)?;
            let want = value.as_str().filter(|_| kept);
            assert_eq!(provider_avatar_url(&value), want, "{line}");
            kept_ones += usize::from(kept);
        }
        assert!(kept_ones > 8, "{kept_ones}");
        assert!(
            provider_avatar_url(&json!({ "url": "https://lh3.googleusercontent.com/a" })).is_none()
        );
        Ok(())
    }
}
