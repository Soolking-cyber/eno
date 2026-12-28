//! `src/lib/outcome-channel.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! Channel, landing family, language and market of one landing. Pure. Only these four labels are ever stored: never a URL, a query or
//! a click id. Hosts are matched at label boundaries, never by `contains`. The patterns are JavaScript's own, run by `regress`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::{i18n_langs::Language, languages::language_of_code};
use js_compat::text::{to_lower_case, trim};
use serde::{Deserialize, Serialize};

pub const CHANNELS: [&str; 8] = [
    "google_organic",
    "bing_organic",
    "other_search",
    "ai_referral",
    "publisher_referral",
    "outreach",
    "paid",
    "unknown",
];
pub const FAMILIES: [&str; 10] = [
    "home",
    "listing",
    "category",
    "search",
    "seller_page",
    "guide",
    "tool",
    "teachers",
    "help_legal",
    "other",
];
pub const MARKETS: [&str; 4] = ["hcmc", "hanoi", "danang", "national"];

/// AI assistants that send a referrer. Asked before the search engines, so Gemini is not Google Search.
const AI_HOSTS: [&str; 19] = [
    "gemini.google.com",
    "bard.google.com",
    "notebooklm.google.com",
    "aistudio.google.com",
    "chatgpt.com",
    "chat.openai.com",
    "perplexity.ai",
    "copilot.microsoft.com",
    "copilot.cloud.microsoft",
    "claude.ai",
    "chat.mistral.ai",
    "grok.com",
    "meta.ai",
    "chat.deepseek.com",
    "kimi.com",
    "poe.com",
    "you.com",
    "phind.com",
    "duck.ai",
];
const AI_UTM_SOURCES: [&str; 9] = [
    "chatgpt.com",
    "chatgpt",
    "openai",
    "perplexity",
    "perplexity.ai",
    "copilot",
    "gemini",
    "claude",
    "claude.ai",
];
const OTHER_SEARCH: [&str; 12] = [
    "duckduckgo.com",
    "yahoo.com",
    "ecosia.org",
    "search.brave.com",
    "baidu.com",
    "yandex.com",
    "yandex.ru",
    "naver.com",
    "coccoc.com",
    "seznam.cz",
    "startpage.com",
    "qwant.com",
];
const SELF_HOSTS: [&str; 2] = ["eno.vn", "localhost"];
/// Our own outbound channels: a click from them is outreach, not an unknown site.
const OWNED_OUTREACH_HOSTS: [&str; 1] = ["eno.forum"];
const PAID_MEDIA: [&str; 17] = [
    "cpc",
    "ppc",
    "paid",
    "paidsearch",
    "paid-search",
    "paid_search",
    "paidsocial",
    "paid-social",
    "paid_social",
    "display",
    "cpm",
    "cpv",
    "cpa",
    "ads",
    "ad",
    "retargeting",
    "sem",
];

/// A pattern of the TypeScript file, with JavaScript's meaning. One that did not compile would match nothing; the tests use each.
type Pattern = LazyLock<Option<regress::Regex>>;

fn compile(source: &str) -> Option<regress::Regex> {
    regress::Regex::new(source)
        .inspect_err(|error| tracing::error!(%error, source, "outcome-channel pattern"))
        .ok()
}

static SCHEME: Pattern = LazyLock::new(|| compile(r"^https?:\/\/"));
static REST: Pattern = LazyLock::new(|| compile(r"[/?#].*$"));
static PORT: Pattern = LazyLock::new(|| compile(r":\d+$"));
static GOOGLE_HOST: Pattern = LazyLock::new(|| {
    compile(r"^(?:[a-z0-9-]+\.)*google\.(?:com|co\.[a-z]{2}|com\.[a-z]{2}|[a-z]{2})$")
});
static BING_HOST: Pattern = LazyLock::new(|| compile(r"^(?:[a-z0-9-]+\.)*bing\.com$"));
static GUIDE_WORDS: Pattern = LazyLock::new(|| {
    compile(
        r"(^|-)(guide|guides|vietnam|how-to|review|best|vs|price|hcmc-rent|first-month|housing|esim|visa|tax|warranty)(-|$)",
    )
});
static HCMC: Pattern = LazyLock::new(|| {
    compile(
        r"(^|[^a-z])(hcmc|ho-chi-minh|saigon|sai-gon|tphcm|district-\d+|quan-\d+|thu-duc|binh-thanh)([^a-z]|$)",
    )
});
static HANOI: Pattern =
    LazyLock::new(|| compile(r"(^|[^a-z])(hanoi|ha-noi|hn)([^a-z]|$)|tay-ho|cau-giay|ba-dinh"));
static DANANG: Pattern = LazyLock::new(|| compile(r"(^|[^a-z])(da-nang|danang)([^a-z]|$)"));

fn find(pattern: &Pattern, text: &str) -> Option<std::ops::Range<usize>> {
    Some(pattern.as_ref()?.find(text)?.range())
}

fn test(pattern: &Pattern, text: &str) -> bool {
    find(pattern, text).is_some()
}

/// `text.replace(pattern, '')` for a pattern that ends where the text ends.
fn cut<'a>(pattern: &Pattern, text: &'a str) -> &'a str {
    find(pattern, text).map_or(text, |found| &text[..found.start])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LandingLabels {
    pub channel: &'static str,
    pub family: &'static str,
    pub lang: Language,
    pub market: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LandingSignals {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ref_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utm_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utm_medium: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ad_click_id: Option<bool>,
}

fn clean(value: Option<&str>) -> String {
    to_lower_case(trim(value.unwrap_or_default()))
}

fn host_is(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|front| front.is_empty() || front.ends_with('.'))
}

fn host_in(host: &str, domains: &[&str]) -> bool {
    domains.iter().any(|domain| host_is(host, domain))
}

#[must_use]
pub fn normalize_ref_host(raw: Option<&str>) -> String {
    let host = clean(raw);
    if let Some(app) = host.strip_prefix("android-app://") {
        let package = app.split(['/', '?', '#']).next().unwrap_or_default();
        return format!("android-app://{package}");
    }
    let host = find(&SCHEME, &host).map_or(host.as_str(), |found| &host[found.end..]);
    let host = cut(&PORT, cut(&REST, host));
    host.strip_suffix('.').unwrap_or(host).to_owned()
}

/// One channel for a landing; the first rule that matches wins.
#[must_use]
pub fn classify_channel(s: &LandingSignals) -> &'static str {
    let medium = clean(s.utm_medium.as_deref());
    let source = clean(s.utm_source.as_deref());
    let host = normalize_ref_host(s.ref_host.as_deref());
    let host = host.as_str();

    if s.ad_click_id == Some(true) || PAID_MEDIA.contains(&medium.as_str()) {
        return "paid";
    }
    if !host.is_empty() && host_in(host, &AI_HOSTS) {
        return "ai_referral";
    }
    if AI_UTM_SOURCES.contains(&source.as_str()) {
        return "ai_referral";
    }
    if !host.is_empty() {
        if host == "android-app://com.google.android.googlequicksearchbox"
            || test(&GOOGLE_HOST, host)
        {
            return "google_organic";
        }
        if test(&BING_HOST, host) {
            return "bing_organic";
        }
        if host_in(host, &OTHER_SEARCH) {
            return "other_search";
        }
    }
    if !source.is_empty() || !medium.is_empty() {
        return "outreach";
    }
    if !host.is_empty() && host_in(host, &OWNED_OUTREACH_HOSTS) {
        return "outreach";
    }
    if !host.is_empty() && !host_in(host, &SELF_HOSTS) && !host.starts_with("android-app") {
        return "publisher_referral";
    }
    "unknown"
}

/// The path in lower case without query, hash and language folder: at most six segments, the language counted.
fn clean_path(raw: Option<&str>) -> (Option<Language>, Vec<String>) {
    let path = raw.unwrap_or_default();
    let path = to_lower_case(path.split(['?', '#']).next().unwrap_or_default());
    let mut segments: Vec<String> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .take(6)
        .map(str::to_owned)
        .collect();
    let lang = segments.first().and_then(|first| {
        language_of_code(match first.as_str() {
            "zh-hans" => "zh-Hans",
            "zh-hant" => "zh-Hant",
            other => other,
        })
    });
    if lang.is_some() {
        segments.remove(0);
    }
    (lang, segments)
}

#[must_use]
pub fn landing_family(path: Option<&str>) -> &'static str {
    let (_, segments) = clean_path(path);
    let Some(first) = segments.first() else {
        return "home";
    };
    match first.as_str() {
        "listings" => "listing",
        "c" => "category",
        "all-listings" | "search" | "gia" => "search",
        "s" | "sellers" | "brands" => "seller_page",
        a if a == "tools" || a.ends_with("-index") || a == "hcmc-rent-check" => "tool",
        "teachers" | "classroom" | "schools" => "teachers",
        "help" | "legal" | "terms" | "privacy" | "safety" | "about" | "contact" | "regulations"
        | "returns" | "prohibited" => "help_legal",
        a if a == "guide" || a == "guides" || test(&GUIDE_WORDS, a) => "guide",
        _ => "other",
    }
}

/// The URL's folder wins, then the page's `<html lang>`, then English.
#[must_use]
pub fn resolve_language(path: Option<&str>, html_lang: Option<&str>) -> Language {
    if let Some(lang) = clean_path(path).0 {
        return lang;
    }
    let raw = trim(html_lang.unwrap_or_default());
    if raw.is_empty() {
        return Language::En;
    }
    language_of_code(raw)
        .or_else(|| {
            let base = raw.split('-').next().unwrap_or_default();
            language_of_code(&to_lower_case(base))
        })
        .unwrap_or(Language::En)
}

/// The city a landing page is about, from its path only.
#[must_use]
pub fn landing_market(path: Option<&str>) -> &'static str {
    let text = clean_path(path).1.join("/");
    if test(&HCMC, &text) {
        "hcmc"
    } else if test(&HANOI, &text) {
        "hanoi"
    } else if test(&DANANG, &text) {
        "danang"
    } else {
        "national"
    }
}

#[must_use]
pub fn label_landing(
    signals: &LandingSignals,
    path: Option<&str>,
    html_lang: Option<&str>,
) -> LandingLabels {
    LandingLabels {
        channel: classify_channel(signals),
        family: landing_family(path),
        lang: resolve_language(path, html_lang),
        market: landing_market(path),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// What `oracle/channel.ts` recorded: the input and what each TypeScript function answered.
    const RECORDED: &str = include_str!("../tests/fixtures/area-track-1-channel.jsonl");

    #[test]
    fn the_labels_are_the_ones_typescript_gives() {
        let mut cases = 0;
        let mut wrong = Vec::new();
        for line in RECORDED.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let signals: LandingSignals = serde_json::from_value(case["s"].clone()).unwrap();
            let path = case["p"].as_str();
            let html = case["l"].as_str();
            let labels = label_landing(&signals, path, html);
            let got = json!([
                normalize_ref_host(signals.ref_host.as_deref()),
                labels.channel,
                labels.family,
                language_code(labels.lang),
                labels.market
            ]);
            if got != case["o"] {
                wrong.push(format!("{line} => {got}"));
            }
            assert!(CHANNELS.contains(&labels.channel), "{line}");
            assert!(FAMILIES.contains(&labels.family), "{line}");
            assert!(MARKETS.contains(&labels.market), "{line}");
            cases += 1;
        }
        assert!(cases > 500, "{cases}");
        assert!(
            wrong.is_empty(),
            "{} of {cases}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    use eno_base::languages::language_code;
}
