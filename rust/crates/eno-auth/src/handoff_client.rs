//! `src/lib/auth/handoff-client.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Only what the server uses; the rest runs in the browser.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::in_app_browser::{InAppHost, parse_in_app_host};

/// Where the visitor started the hand-off, so that the real browser can say "go back to Zalo".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffVia {
    /// The app on the home screen.
    Pwa,
    /// The app whose built-in browser it was.
    InApp(InAppHost),
}

/// ⛔ A word from a list, never text: an address made by hand cannot put words on the page.
#[must_use]
pub fn parse_handoff_via(v: Option<&str>) -> Option<HandoffVia> {
    match v? {
        "pwa" => Some(HandoffVia::Pwa),
        host => parse_in_app_host(host).map(HandoffVia::InApp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_screen_app_and_nothing() {
        assert_eq!(parse_handoff_via(Some("pwa")), Some(HandoffVia::Pwa));
        assert_eq!(parse_handoff_via(None), None);
    }

    #[test]
    fn the_same_words_as_typescript() {
        let cases = include_str!("../tests/fixtures/auth-2-pure.jsonl");
        let mut seen = 0;
        for line in cases.lines().filter(|line| line.starts_with(r#"["via""#)) {
            let case: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            let via = parse_handoff_via(case[2][0].as_str());
            assert_eq!(via.is_some(), case[3].is_string(), "{line}");
            seen += 1;
        }
        assert!(seen > 15);
        let zalo = Some(HandoffVia::InApp(InAppHost::Zalo));
        assert_eq!(parse_handoff_via(Some("zalo")), zalo);
    }
}
