//! `src/lib/url.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use url::Url;

use crate::deep_link::may_reach_framework_path;

/// Where to go after signing in: a path of this site, or `/`. Never another host, the sign-in pages themselves or the framework's own
/// paths. `origin` is `scheme://host[:port]`.
#[must_use]
pub fn safe_next_path(raw: Option<&str>, origin: &str) -> String {
    next_path(raw, origin, may_reach_framework_path).unwrap_or_else(|| "/".to_owned())
}

fn next_path(raw: Option<&str>, origin: &str, framework: impl Fn(&str) -> bool) -> Option<String> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    let url = Url::parse(origin).ok()?.join(&two_slashes(raw)).ok()?;
    if url.origin().ascii_serialization() != origin {
        return None;
    }
    let path = url.path();
    let mut out = path.to_owned();
    // A bare `?` or `#` is no part of what `search` and `hash` say.
    for (mark, part) in [('?', url.query()), ('#', url.fragment())] {
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            out.push(mark);
            out.push_str(part);
        }
    }
    let rest = out.strip_prefix('/')?;
    if rest.starts_with(['/', '\\']) || is_sign_in(path) || framework(path) {
        return None;
    }
    Some(out)
}

/// An address that starts with three or more slashes, with two. `new URL` skips those beyond the second, the `url` crate refuses them.
fn two_slashes(raw: &str) -> Cow<'_, str> {
    // Both leave these out before they read the address.
    let bare = raw.trim_start_matches(|c: char| c <= ' ');
    let bare: String = bare
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let rest = bare.trim_start_matches(['/', '\\']);
    if bare.len() - rest.len() > 2 {
        Cow::Owned(format!("//{rest}"))
    } else {
        Cow::Borrowed(raw)
    }
}

/// `/^\/(signin|auth|onboard)(\/|$)/`
fn is_sign_in(path: &str) -> bool {
    let first = path.strip_prefix('/').and_then(|p| p.split('/').next());
    matches!(first, Some("signin" | "auth" | "onboard"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Case {
        raw: Option<String>,
        origin: String,
        out: String,
        /// The paths that TypeScript called the framework's own.
        framework: Vec<String>,
    }

    fn cases() -> impl Iterator<Item = Case> {
        let kept = include_str!("../tests/fixtures/shared-lib-3-next-path.jsonl");
        let slashes = include_str!("../tests/fixtures/shared-lib-3-slashes.jsonl");
        crate::affiliate_commission::tests::cases("next-path", kept)
            .into_iter()
            .chain(crate::affiliate_commission::tests::cases(
                "slashes", slashes,
            ))
            .map(|case| serde_json::from_value(case).unwrap())
    }

    #[test]
    fn as_typescript_with_its_framework_paths() {
        let mut n = 0;
        for case in cases() {
            let framework = |path: &str| case.framework.iter().any(|p| p == path);
            let got = next_path(case.raw.as_deref(), &case.origin, framework);
            let got = got.unwrap_or_else(|| "/".to_owned());
            assert_eq!(got, case.out, "{:?} {}", case.raw, case.origin);
            n += 1;
        }
        assert!(n > 300, "{n}");
    }

    #[test]
    fn as_typescript() {
        for case in cases() {
            assert_eq!(
                safe_next_path(case.raw.as_deref(), &case.origin),
                case.out,
                "{:?}",
                case.raw
            );
        }
    }

    /// `[address, origin, answer, whether TypeScript called the path the framework's own]`.
    #[test]
    fn as_typescript_once_more() {
        let kept = include_str!("../tests/fixtures/shared-lib-63-next-path.jsonl");
        let mut n = 0;
        for line in kept.lines() {
            let (raw, origin, want, framework): (Option<String>, String, String, bool) =
                serde_json::from_str(line).unwrap();
            let got = next_path(raw.as_deref(), &origin, |_| framework);
            assert_eq!(got.as_deref().unwrap_or("/"), want, "{line}");
            assert_eq!(safe_next_path(raw.as_deref(), &origin), want, "{line}");
            n += 1;
        }
        assert!(n > 500, "{n}");
    }
}
