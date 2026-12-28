//! `src/lib/site-stats-shared.ts`; unit `shared:lib#54`, note `shared-lib-54.md`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::to_lower_case;

/// How often the client pings again, in milliseconds.
pub const HEARTBEAT_MS: i64 = 45_000;

/// `visits` are daily visitors summed, not people.
#[derive(Clone, Debug)]
pub struct SiteStats {
    pub visits: i64,
    pub now: i64,
    pub members: i64,
    pub sellers: i64,
}

/// Whether an answer is worth showing: all zeros means "no answer".
#[must_use]
pub fn has_any_stat(s: Option<&SiteStats>) -> bool {
    s.is_some_and(|s| s.visits > 0 || s.now > 0 || s.members > 0 || s.sellers > 0)
}

/// Each family with the words that name it. The order counts: every Chromium browser also says "chrome".
const FAMILIES: [(&[&str], &str); 5] = [
    (&["edg/"], "edge"),
    (&["opr/"], "opera"),
    (&["crios/", "chrome/"], "chrome"),
    (&["fxios/", "firefox/"], "firefox"),
    (&["safari/"], "safari"),
];

const PLATFORMS: [(&[&str], &str); 6] = [
    (&["ipad"], "ipados"),
    (&["iphone", "ipod"], "ios"),
    (&["android"], "android"),
    (&["mac os"], "mac"),
    (&["windows"], "windows"),
    (&["linux"], "linux"),
];

/// `\b` before the word, as JavaScript without the `u` flag reads it: no ASCII letter, digit or `_` before it.
fn starts_a_word(ua: &str, word: &str) -> bool {
    ua.match_indices(word).any(|(at, _)| {
        !ua[..at]
            .bytes()
            .next_back()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

fn first_of(ua: &str, table: &[(&[&str], &'static str)]) -> &'static str {
    table
        .iter()
        .find(|(words, _)| words.iter().any(|word| starts_a_word(ua, word)))
        .map_or("other", |&(_, name)| name)
}

/// `{family}|{platform}`, no version: the visitor digest is made of it, so it is byte for byte the TypeScript's.
#[must_use]
pub fn coarse_user_agent(ua: &str) -> String {
    let ua = to_lower_case(ua);
    format!("{}|{}", first_of(&ua, &FAMILIES), first_of(&ua, &PLATFORMS))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn agents_are_shaped_as_the_typescript_shapes_them() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-54-ua.jsonl").lines() {
            let (input, out): (String, String) = serde_json::from_str(line).unwrap();
            assert_eq!(coarse_user_agent(&input), out, "{input:?}");
            n += 1;
        }
        assert!(n > 500, "{n}");
    }

    #[test]
    fn one_figure_above_zero_is_an_answer() {
        let zero = SiteStats {
            visits: 0,
            now: 0,
            members: 0,
            sellers: 0,
        };
        assert!(!has_any_stat(None));
        assert!(!has_any_stat(Some(&zero)));
        assert!(has_any_stat(Some(&SiteStats { sellers: 1, ..zero })));
    }
}
