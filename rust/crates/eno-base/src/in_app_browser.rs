//! `src/lib/in-app-browser.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.
//!
//! Only the server half: `inAppHost` as it answers with no `window` (the eno app is not set apart there). The browser-only
//! functions (`googleOauthBlocked`, `isNativeTabs`, the escape helpers) stay TypeScript.

use std::sync::LazyLock;

use regress::Regex;

/// `IN_APP_UA_RE.source`: the pre-paint head script embeds this text as it is.
pub const IN_APP_UA_SOURCE: &str = r"\b(FBAN|FBAV|FB_IAB|FBIOS|Instagram|Line\/|MicroMessenger|Zalo|TikTok|musical_ly|Snapchat|Pinterest|LinkedInApp|GSA|KAKAOTALK)\b";

/// `IN_APP_UA_RE.flags`.
pub const IN_APP_UA_FLAGS: &str = "i";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InAppHost {
    Messenger,
    Facebook,
    Instagram,
    Zalo,
    Tiktok,
    Line,
    Google,
    Other,
}

impl InAppHost {
    const ALL: [Self; 8] = [
        Self::Messenger,
        Self::Facebook,
        Self::Instagram,
        Self::Zalo,
        Self::Tiktok,
        Self::Line,
        Self::Google,
        Self::Other,
    ];

    /// The TypeScript's string for this host.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Messenger => "messenger",
            Self::Facebook => "facebook",
            Self::Instagram => "instagram",
            Self::Zalo => "zalo",
            Self::Tiktok => "tiktok",
            Self::Line => "line",
            Self::Google => "google",
            Self::Other => "other",
        }
    }
}

/// In the order of precedence: (host, source, flags).
const PATTERNS: [(InAppHost, &str, &str); 8] = [
    (
        InAppHost::Messenger,
        r"\bFBAN\/Messenger|\bFB_IAB\/Orca|\bMessengerForiOS\b|\bMessengerLite",
        "",
    ),
    (
        InAppHost::Facebook,
        r"\b(FBAN|FBAV|FB_IAB|FBIOS|FB4A)\b",
        "",
    ),
    (InAppHost::Instagram, r"\bInstagram\b", ""),
    (InAppHost::Zalo, r"\bZalo", "i"),
    (
        InAppHost::Tiktok,
        r"\b(TikTok|musical_ly|BytedanceWebview)\b",
        "i",
    ),
    (InAppHost::Line, r"\bLine\/", ""),
    (InAppHost::Google, r"\bGSA\/", ""),
    (
        InAppHost::Other,
        r"\b(MicroMessenger|Snapchat|Pinterest|LinkedInApp|KAKAOTALK)\b",
        "i",
    ),
];

/// The sources are constants and the tests compile every one, so none is ever left out.
static HOSTS: LazyLock<Vec<(InAppHost, Regex)>> = LazyLock::new(|| {
    let compile = |&(host, source, flags): &(InAppHost, &str, &str)| {
        Regex::with_flags(source, flags).ok().map(|re| (host, re))
    };
    PATTERNS.iter().filter_map(compile).collect()
});

static WV: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\bwv\b").ok());

/// The patterns are ASCII, and without `u` JavaScript lets no other character match an ASCII one. `regress` folds more
/// (a dotless `ı` matches `i`), so every other character is hidden from it behind one that is no letter.
fn ascii_only(ua: &str) -> String {
    ua.chars()
        .map(|c| if c.is_ascii() { c } else { '\u{1}' })
        .collect()
}

/// Which app's built-in browser this user agent is, or `None`.
pub fn in_app_host(ua: &str) -> Option<InAppHost> {
    let ua = &ascii_only(ua);
    if let Some(&(host, _)) = HOSTS.iter().find(|(_, re)| re.find(ua).is_some()) {
        return Some(host);
    }
    // An Android System WebView embedded by some other app.
    let webview = ua.contains("Android") && WV.as_ref().is_some_and(|re| re.find(ua).is_some());
    webview.then_some(InAppHost::Other)
}

/// `isInAppHost`: one of the eight lowercase names.
pub fn parse_in_app_host(s: &str) -> Option<InAppHost> {
    InAppHost::ALL.into_iter().find(|h| h.as_str() == s)
}

/// `META_IN_APP_HOSTS`.
pub fn is_meta_in_app(h: InAppHost) -> bool {
    matches!(
        h,
        InAppHost::Facebook | InAppHost::Messenger | InAppHost::Instagram
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UaOs {
    Android,
    Ios,
    Other,
}

pub fn ua_os(ua: &str) -> UaOs {
    if ua.contains("Android") {
        UaOs::Android
    } else if ["iPhone", "iPod", "iPad"].iter().any(|d| ua.contains(d)) {
        UaOs::Ios
    } else {
        UaOs::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(HOSTS.len(), PATTERNS.len());
        assert!(WV.is_some());
        assert!(Regex::with_flags(IN_APP_UA_SOURCE, IN_APP_UA_FLAGS).is_ok());
    }

    /// Recorded by `w/shared-lib-22/oracle/pure.ts`: the user agent, `inAppHost`, `uaOs`, `IN_APP_UA_RE.test`.
    #[test]
    fn user_agents_answer_as_the_type_script() {
        let ua_re = Regex::with_flags(IN_APP_UA_SOURCE, IN_APP_UA_FLAGS);
        let Ok(ua_re) = ua_re else {
            unreachable!("IN_APP_UA_SOURCE")
        };
        let cases = include_str!("../tests/fixtures/in-app-ua.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            type Rec = (String, Option<String>, String, bool);
            let Ok((ua, host, os, head)) = serde_json::from_str::<Rec>(line) else {
                unreachable!("bad case: {line}")
            };
            assert_eq!(
                in_app_host(&ua).map(InAppHost::as_str),
                host.as_deref(),
                "{ua:?}"
            );
            let got = match ua_os(&ua) {
                UaOs::Android => "android",
                UaOs::Ios => "ios",
                UaOs::Other => "other",
            };
            assert_eq!(got, os, "{ua:?}");
            assert_eq!(ua_re.find(&ascii_only(&ua)).is_some(), head, "{ua:?}");
            n += 1;
        }
        assert!(n > 400);
    }

    /// The source, the flags, then each name asked with `isInAppHost` and whether Meta's set holds it.
    #[test]
    fn names_answer_as_the_type_script() {
        type Rec = (String, String, Vec<(String, bool, bool)>);
        let text = include_str!("../tests/fixtures/in-app-names.json");
        let Ok((source, flags, names)) = serde_json::from_str::<Rec>(text) else {
            unreachable!("bad fixture")
        };
        assert_eq!(source, IN_APP_UA_SOURCE);
        assert_eq!(flags, IN_APP_UA_FLAGS);
        for (name, is_host, meta) in names {
            let got = parse_in_app_host(&name);
            assert_eq!(got.is_some(), is_host, "{name:?}");
            assert_eq!(got.is_some_and(is_meta_in_app), meta, "{name:?}");
        }
    }
}
