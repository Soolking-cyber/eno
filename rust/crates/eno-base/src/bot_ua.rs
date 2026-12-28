//! `src/lib/bot-ua.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! Is this user agent a crawler, not a person? A counter that a crawler can reach asks here before it writes; the crawler still gets the
//! ordinary answer.

#![warn(unused, clippy::all, clippy::todo)]

use axum::http::{HeaderMap, header::USER_AGENT};
use js_compat::text::trim;

/// ⛔ Names of crawlers, never a bare `bot`: Cubot is a phone sold in Vietnam (`CUBOT_NOTE_40`). Never `facebook`, `bytedance` or
/// `whatsapp` either: people read shared listings in the browsers of those apps. A name missing here is a crawler that is still counted;
/// a name too many is a reader who never is, and nobody notices.
///
/// `contract/small-lists.json` has the list of the TypeScript, and a test compares them. Lower case.
const BOT_TOKENS: [&str; 80] = [
    "meta-externalagent",
    "meta-externalfetcher",
    "meta-webindexer",
    "facebookexternalhit",
    "facebookcatalog",
    "facebookbot",
    "googlebot",
    "google-inspectiontool",
    "googleother",
    "storebot-google",
    "adsbot-google",
    "mediapartners-google",
    "bingbot",
    "bingpreview",
    "msnbot",
    "adidxbot",
    "yandexbot",
    "duckduckbot",
    "baiduspider",
    "coccocbot",
    "applebot",
    "petalbot",
    "seznambot",
    "ahrefsbot",
    "ahrefssiteaudit",
    "semrushbot",
    "siteauditbot",
    "mj12bot",
    "dotbot",
    "dataforseobot",
    "blexbot",
    "barkrowler",
    "serpstatbot",
    "gptbot",
    "oai-searchbot",
    "chatgpt-user",
    "claudebot",
    "claude-web",
    "claude-user",
    "claude-searchbot",
    "anthropic-ai",
    "perplexitybot",
    "perplexity-user",
    "duckassistbot",
    "amazonbot",
    "bytespider",
    "ccbot",
    "google-extended",
    "diffbot",
    "youbot",
    "timpibot",
    "imagesiftbot",
    "twitterbot",
    "slackbot",
    "discordbot",
    "telegrambot",
    "linkedinbot",
    "pinterestbot",
    "skypeuripreview",
    "embedly",
    "iframely",
    "headlesschrome",
    "phantomjs",
    "puppeteer",
    "playwright",
    "lighthouse",
    "chrome-lighthouse",
    "google page speed",
    "pingdom",
    "uptimerobot",
    "statuscake",
    "python-requests",
    "curl",
    "wget",
    "go-http-client",
    "scrapy",
    "crawler",
    "crawling",
    "spider",
    "slurp",
];

#[must_use]
pub fn is_bot_user_agent(ua: &str) -> bool {
    let ua = ua.to_ascii_lowercase();
    BOT_TOKENS.iter().any(|token| ua.contains(token))
}

/// The guard of a counter. True as well for a request without a user agent, which no browser sends.
#[must_use]
pub fn is_bot_request(headers: &HeaderMap) -> bool {
    // As JavaScript reads headers: several of one name are joined, and each byte is a character.
    let values = headers.get_all(USER_AGENT).iter();
    let values: Vec<String> = values
        .map(|value| value.as_bytes().iter().map(|&b| char::from(b)).collect())
        .collect();
    let ua = values.join(", ");
    trim(&ua).is_empty() || is_bot_user_agent(&ua)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use serde_json::{Value, json};

    #[test]
    fn answers_as_typescript() {
        let n = crate::attr_match::tests::recorded("shared-lib-6-bots.jsonl", |name, given| {
            if name == "ua" {
                return json!(is_bot_user_agent(given.as_str().unwrap()));
            }
            let mut headers = HeaderMap::new();
            for value in given.as_array().unwrap() {
                let bytes: Vec<u8> = value.as_str().unwrap().chars().map(|c| c as u8).collect();
                headers.append(USER_AGENT, HeaderValue::from_bytes(&bytes).unwrap());
            }
            json!(is_bot_request(&headers))
        });
        assert!(n >= 300, "{n}");
    }

    #[test]
    fn the_names_are_typescripts() {
        let lists: Value =
            serde_json::from_str(include_str!("../../../contract/small-lists.json")).unwrap();
        assert_eq!(lists["botTokens"], json!(BOT_TOKENS.as_slice()));
    }
}
