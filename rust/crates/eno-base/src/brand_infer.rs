//! `src/lib/brand-infer.ts`; unit `area:cron-haga-sync#1`, note `area-cron-haga-sync-1.md`.
//!
//! Which brand a merchant product belongs to, from its title. A brand name written in the title wins; a product line
//! ("iphone") names its maker only where the product is the device and not an accessory for it.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{to_lower_case, utf16_len};

/// Subcategories where the product is an accessory for something else.
const ACCESSORY_SUBCATS: [&str; 6] = [
    "phone-cases",
    "screen-protectors",
    "bags-sleeves",
    "cables-chargers",
    "accessories",
    "power-banks",
];

/// Product line and maker, in the order they are tried. All are case-insensitive.
const LINES: [(&str, &str); 17] = [
    (
        r"\b(iphone|ipad|macbook|imac|mac mini|mac studio|airpods|airtag|apple watch|applecare)\b",
        "apple",
    ),
    (r"\b(galaxy|samsung care)\b", "samsung"),
    (r"\b(redmi|poco|mi band|mi pad)\b", "xiaomi"),
    (r"\b(thinkpad|ideapad|yoga slim|legion|loq)\b", "lenovo"),
    (
        r"\b(vivobook|zenbook|expertbook|proart|tuf gaming|rog )\b",
        "asus",
    ),
    (r"\b(pavilion|victus|elitebook|probook)\b", "hp"),
    (r"\b(inspiron|vostro|alienware)\b", "dell"),
    (r"\b(aspire|travelmate)\b", "acer"),
    (r"\b(katana|cyborg)\b", "msi"),
    (
        r"\b(xbox|surface pro|surface laptop|surface go)\b",
        "microsoft",
    ),
    (
        r"\b(playstation|dualsense|ps5|bravia|walkman|wh-\d|wf-\d)\b",
        "sony",
    ),
    (r"\b(nintendo|switch oled)\b", "nintendo"),
    (r"\b(meta quest|quest \d)\b", "meta"),
    (r"\b(google pixel|pixel \d|nest hub|chromecast)\b", "google"),
    (r"\b(reno\d|find x)\b", "oppo"),
    (r"\bnord \d\b", "oneplus"),
    (r"\b(matebook|matepad|freebuds)\b", "huawei"),
];

/// Makers whose name also appears on other people's accessories.
const DEVICE_MAKERS: [&str; 25] = [
    "apple",
    "samsung",
    "xiaomi",
    "lenovo",
    "asus",
    "hp",
    "dell",
    "acer",
    "msi",
    "microsoft",
    "sony",
    "nintendo",
    "meta",
    "google",
    "oppo",
    "oneplus",
    "huawei",
    "lg",
    "vivo",
    "realme",
    "honor",
    "nokia",
    "nothing",
    "tecno",
    "infinix",
];

/// Every pattern here is a constant or an escaped slug, so none fails to compile.
fn regex(pattern: &str, flags: &str) -> Option<regress::Regex> {
    regress::Regex::with_flags(pattern, flags).ok()
}

fn test(re: &Option<regress::Regex>, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(text).is_some())
}

static PLATFORM: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regex(r"\b(google|android|smart|coocaa)\s+(tivi|tv)\b", ""));
static BEFORE_FOR: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regex(r"\b(?:for|cho|dành cho|danh cho)\b", "i"));
static LINE_PATTERNS: LazyLock<Vec<(Option<regress::Regex>, &'static str)>> = LazyLock::new(|| {
    LINES
        .iter()
        .map(|(pattern, slug)| (regex(pattern, "i"), *slug))
        .collect()
});

/// A slug as a pattern: special characters escaped, a hyphen also a space or nothing.
fn slug_pattern(slug: &str) -> String {
    let mut out = String::with_capacity(slug.len());
    for c in slug.chars() {
        if c == '-' {
            out.push_str(r"[\s-]?");
            continue;
        }
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The title and the Vietnamese one, lower-cased, without the platform phrases ("Google Tivi" names no maker).
fn haystack(title: &str, title_vi: Option<&str>) -> String {
    let text = to_lower_case(&format!(" {title} {} ", title_vi.unwrap_or("")));
    let Some(platform) = PLATFORM.as_ref() else {
        return text;
    };
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for found in platform.find_iter(&text) {
        out.push_str(&text[from..found.start()]);
        out.push(' ');
        from = found.end();
    }
    out.push_str(&text[from..]);
    out
}

/// `inferBrand`: a brand slug, or `None` when nothing is certain. `known`: every brand slug of the catalogue.
#[must_use]
pub fn infer_brand(
    title: &str,
    title_vi: Option<&str>,
    subcategory: Option<&str>,
    known: &[String],
) -> Option<String> {
    let hay = haystack(title, title_vi);
    // Longest first; equal lengths keep the caller's order.
    let mut names: Vec<&String> = known.iter().filter(|b| utf16_len(b) >= 2).collect();
    names.sort_by_key(|b| std::cmp::Reverse(utf16_len(b)));
    let mut matches = names
        .into_iter()
        .filter(|slug| test(&regex(&format!(r"\b{}\b", slug_pattern(slug)), "i"), &hay));
    let is_accessory = subcategory.is_some_and(|s| ACCESSORY_SUBCATS.contains(&s));
    if let Some(first) = matches.next() {
        if !is_accessory {
            return Some(first.clone());
        }
        // On an accessory a maker of no devices wins.
        let device = |m: &&String| DEVICE_MAKERS.contains(&m.as_str());
        let third_party = std::iter::once(first).chain(matches).find(|m| !device(m));
        if let Some(third) = third_party {
            return Some(third.clone());
        }
        // A device maker named only after "for" is compatibility.
        let pattern = slug_pattern(first);
        let anywhere = regex(&format!(r"\b{pattern}\b"), "i");
        let after_for = regex(
            &format!(r"\b(for|cho|dành cho|danh cho)\s+(?:\S+\s+){{0,3}}{pattern}\b"),
            "i",
        );
        let before_for = BEFORE_FOR
            .as_ref()
            .and_then(|re| re.find(&hay))
            .map_or(hay.as_str(), |found| &hay[..found.start()]);
        if test(&after_for, &hay) && !test(&anywhere, before_for) {
            return None;
        }
        return Some(first.clone());
    }
    if is_accessory {
        return None;
    }
    LINE_PATTERNS
        .iter()
        .find(|(re, _)| test(re, &hay))
        .map(|(_, slug)| (*slug).to_owned())
}

/// The brand slugs [`infer_brand`] can produce from a product line.
#[must_use]
pub fn line_brand_slugs() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for (_, slug) in LINES {
        if !out.contains(&slug) {
            out.push(slug);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Recorded from the TypeScript (oracle/brand.ts).
    #[test]
    fn as_the_typescript_infers() {
        let cases = include_str!("../tests/fixtures/brand_infer.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let known: Vec<String> = serde_json::from_value(case["k"].clone()).unwrap();
            let got = infer_brand(
                case["t"].as_str().unwrap(),
                case["v"].as_str(),
                case["s"].as_str(),
                &known,
            );
            assert_eq!(got.as_deref(), case["r"].as_str(), "{line}");
            n += 1;
        }
        assert!(n > 300);
    }

    #[test]
    fn line_slugs_as_the_typescript() {
        let want: Vec<String> =
            serde_json::from_str(include_str!("../tests/fixtures/brand_infer_lines.json")).unwrap();
        assert_eq!(line_brand_slugs(), want);
        assert!(LINE_PATTERNS.iter().all(|(re, _)| re.is_some()));
        assert!(PLATFORM.is_some() && BEFORE_FOR.is_some());
    }
}
