//! `src/lib/deep-link.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! The one check for a path that a link, a notification or `?next=` wants to open inside the app. The app shell trusts its own origin,
//! so a path must not leave it, and must not reach `/_…`, where Next and Capacitor answer instead of a page.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use url::Url;

/// `APP_ORIGIN`. A constant that always parses; were it not to, every path is refused.
static APP: LazyLock<Option<Url>> = LazyLock::new(|| Url::parse("https://eno.vn").ok());

/// How often a path may change under decoding before it counts as an attack.
const ROUNDS: usize = 5;

/// `new URL(raw, APP_ORIGIN)`, `None` also when it is on another origin.
fn on_our_origin(raw: &str) -> Option<Url> {
    let app = APP.as_ref()?;
    // The standard drops these, and takes any number of slashes before a host for two. The crate reads `///host` as an empty host.
    let mut text = raw.trim_start_matches(|c| c <= ' ').to_owned();
    text.retain(|c| !matches!(c, '\t' | '\n' | '\r'));
    let host = text.trim_start_matches(['/', '\\']);
    if text.len() - host.len() > 2 {
        text = format!("//{host}");
    }
    let url = app.join(&text).ok()?;
    (url.origin() == app.origin()).then_some(url)
}

/// `%`-decoding as a lenient decoder further down does it: a run of escapes is read as UTF-8, a run that is none still gives up its
/// ASCII bytes, and a broken escape stays as written and cannot hide the readable one beside it.
fn decode_leniently(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('%') {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let run: Vec<u8> = tail.as_bytes().chunks(3).map_while(escaped_byte).collect();
        if run.is_empty() {
            out.push('%');
            rest = tail.get(1..).unwrap_or_default();
            continue;
        }
        let (written, after) = tail.split_at(run.len() * 3);
        match std::str::from_utf8(&run) {
            Ok(text) => out.push_str(text),
            Err(_) => {
                for (byte, escape) in run.iter().zip(written.split('%').skip(1)) {
                    if byte.is_ascii() {
                        out.push(char::from(*byte));
                    } else {
                        out.push('%');
                        out.push_str(escape);
                    }
                }
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The byte of one `%XX`.
fn escaped_byte(three: &[u8]) -> Option<u8> {
    let [b'%', high, low] = three else {
        return None;
    };
    let digit = |c: &u8| char::from(*c).to_digit(16);
    u8::try_from(digit(high)? * 16 + digit(low)?).ok()
}

/// Every spelling of a pathname that a decoder further down could act on: as written, then after each round the decoded text and what
/// the URL parser makes of it. `None`: a round leaves the origin, or the path still changes after the last one.
fn path_spellings(pathname: &str) -> Option<Vec<String>> {
    let mut spellings = vec![pathname.to_owned()];
    let mut probe = pathname.to_owned();
    for _ in 0..ROUNDS {
        let decoded = decode_leniently(&probe);
        if decoded == probe {
            return Some(spellings);
        }
        let next = on_our_origin(&decoded)?.path().to_owned();
        spellings.push(decoded);
        spellings.push(next.clone());
        // The same path again: the escapes are characters (a Vietnamese slug, a space), not layers.
        if next == probe {
            return Some(spellings);
        }
        probe = next;
    }
    None
}

/// Whether any of them could land under `/_`.
fn touches_framework(spellings: &[String]) -> bool {
    spellings.iter().any(|path| path.starts_with("/_"))
}

/// `mayReachFrameworkPath`: true in any spelling, and true when the path has no stable spelling.
#[must_use]
pub fn may_reach_framework_path(pathname: &str) -> bool {
    path_spellings(pathname).is_none_or(|spellings| touches_framework(&spellings))
}

/// `canonicalAppPath`: the path, query and fragment to open, or `None` for a link that must not be followed. With `block_auth_paths` a
/// link may not start a sign-in either. The query and the fragment are not checked.
#[must_use]
pub fn canonical_app_path(raw: Option<&str>, block_auth_paths: bool) -> Option<String> {
    let url = on_our_origin(raw.filter(|raw| raw.starts_with('/'))?)?;
    let spellings = path_spellings(url.path())?;
    if touches_framework(&spellings) || spellings.iter().any(|path| path.contains('\\')) {
        return None;
    }
    let signs_in = |path: &String| {
        ["/auth", "/signin", "/google-favorites"]
            .iter()
            .any(|start| path.starts_with(start))
    };
    if block_auth_paths && spellings.iter().any(signs_in) {
        return None;
    }
    let mut path = url.path().to_owned();
    // JavaScript's `search` and `hash` are empty for a bare `?` and `#`.
    for (mark, part) in [('?', url.query()), ('#', url.fragment())] {
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            path.push(mark);
            path.push_str(part);
        }
    }
    Some(path)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Each line: the text, `mayReachFrameworkPath`, `canonicalAppPath` without and with `blockAuthPaths`.
    type Case = (String, bool, Option<String>, Option<String>);

    #[test]
    fn answers_as_the_typescript_does() {
        let cases = cases();
        assert!(cases.len() > 600, "{}", cases.len());
        let wrong: Vec<_> = cases
            .into_iter()
            .filter_map(|case| {
                let raw = case.0.as_str();
                let got = (
                    case.0.clone(),
                    may_reach_framework_path(raw),
                    canonical_app_path(Some(raw), false),
                    canonical_app_path(Some(raw), true),
                );
                (got != case).then_some((case, got))
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "{} {:?}",
            wrong.len(),
            wrong.iter().take(40).collect::<Vec<_>>()
        );
        assert_eq!(canonical_app_path(None, false), None);
    }

    fn cases() -> Vec<Case> {
        let full = std::env::var("ENO_LIB9_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/deep-link.jsonl")).unwrap());
        full.as_deref()
            .unwrap_or(include_str!(
                "../tests/fixtures/shared-lib-9-deep-link.jsonl"
            ))
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}
