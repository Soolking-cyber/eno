//! `src/lib/i18n/placeholders.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//! `{placeholder}` safety for machine translation.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regress::{Match, Regex};

struct Patterns {
    placeholder: Regex,
    numbered: Regex,
    braces: Regex,
    own_number: Regex,
    filled: Regex,
}

/// `None` only if a pattern does not compile, which a test rules out.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let re = |p: &str| Regex::with_flags(p, "u").ok();
    Some(Patterns {
        placeholder: re(r"\{([A-Za-z_][A-Za-z0-9_]*)\}")?,
        numbered: re(r"[{｛]\s*([0-9]+)\s*[}｝]")?,
        braces: re(r"\{[^{}]*\}")?,
        own_number: re(r"\{\s*[0-9]+\s*\}")?,
        filled: re(r"\{([^{}]+)\}")?,
    })
});

/// `text.replace(/…/g, f)`.
fn replace_all(re: &Regex, text: &str, mut with: impl FnMut(&Match) -> String) -> String {
    let mut out = String::new();
    let mut last = 0;
    for m in re.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        out.push_str(&with(&m));
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

fn first_group<'a>(m: &Match, text: &'a str) -> &'a str {
    m.group(1).map_or("", |r| &text[r])
}

fn matches<'a>(re: &Regex, text: &'a str) -> Vec<&'a str> {
    re.find_iter(text).map(|m| &text[m.range()]).collect()
}

/// `"Offer {price}"` to `("Offer {0}", ["price"])`. A text with a `{0}` of its own is sent as is.
#[must_use]
pub fn number_placeholders(t: &str) -> (String, Vec<String>) {
    let mut names = Vec::new();
    let Some(p) = PATTERNS.as_ref() else {
        return (t.to_owned(), names);
    };
    if !t.contains('{') || p.own_number.find(t).is_some() {
        return (t.to_owned(), names);
    }
    let out = replace_all(&p.placeholder, t, |m| {
        names.push(first_group(m, t).to_owned());
        format!("{{{}}}", names.len() - 1)
    });
    (out, names)
}

/// The inverse of [`number_placeholders`], tolerant of spacing and full-width braces.
#[must_use]
pub fn restore_placeholders(t: &str, names: &[String]) -> String {
    let Some(p) = PATTERNS.as_ref().filter(|_| !names.is_empty()) else {
        return t.to_owned();
    };
    replace_all(&p.numbered, t, |m| {
        first_group(m, t)
            .parse::<usize>()
            .ok()
            .and_then(|i| names.get(i))
            .map_or_else(|| t[m.range()].to_owned(), |name| format!("{{{name}}}"))
    })
}

/// Does the translation still carry exactly its source's placeholders? `None` is a cache that handed back nothing.
#[must_use]
pub fn template_intact(translated: Option<&str>, src: &str) -> bool {
    let Some(p) = PATTERNS.as_ref().filter(|_| src.contains('{')) else {
        return true;
    };
    let mut want = matches(&p.placeholder, src);
    if want.is_empty() || matches(&p.braces, src).len() != want.len() {
        return true;
    }
    translated.is_some_and(|translated| {
        let mut got = matches(&p.braces, translated);
        // Any one order: an element is one `{…}` with no brace inside, so equal joins mean equal lists.
        got.sort_unstable();
        want.sort_unstable();
        got == want
    })
}

/// A translated template the caller can fill safely, or the English.
#[must_use]
pub fn safe_template(translated: Option<&str>, en: &str) -> String {
    let Some(translated) = translated else {
        return en.to_owned();
    };
    if template_intact(Some(translated), en) {
        return translated.to_owned();
    }
    let Some(p) = PATTERNS.as_ref() else {
        return en.to_owned();
    };
    let want = matches(&p.placeholder, en);
    let got = matches(&p.braces, translated);
    let names: HashSet<&str> = want.iter().copied().collect();
    match want.first() {
        Some(&only) if names.len() == 1 && got.len() == want.len() => {
            replace_all(&p.braces, translated, |_| only.to_owned())
        }
        _ => en.to_owned(),
    }
}

/// Fill a `{key}` template in one pass; a key with no value stays as is.
#[must_use]
pub fn fill_template(translated: Option<&str>, en: &str, v: &HashMap<&str, String>) -> String {
    let template = safe_template(translated, en);
    let Some(p) = PATTERNS.as_ref() else {
        return template;
    };
    replace_all(&p.filled, &template, |m| {
        v.get(first_group(m, &template))
            .map_or_else(|| template[m.range()].to_owned(), Clone::clone)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_i18n-1-placeholders.jsonl");

    #[test]
    fn answers_as_typescript() {
        assert!(PATTERNS.is_some());
        let mut seen = 0;
        for line in RECORDED.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            let a = c["a"].as_str();
            let b = c["b"].as_str().unwrap_or_default();
            let names: Vec<String> = serde_json::from_value(c["names"].clone()).unwrap_or_default();
            let values: HashMap<&str, String> = c["values"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.as_str(), v.as_str().unwrap().to_owned()))
                .collect();
            let got = match c["f"].as_str().unwrap() {
                "number" => {
                    let (text, names) = number_placeholders(a.unwrap());
                    json!({ "text": text, "names": names })
                }
                "restore" => json!(restore_placeholders(a.unwrap(), &names)),
                "intact" => json!(template_intact(a, b)),
                "safe" => json!(safe_template(a, b)),
                "fill" => json!(fill_template(a, b, &values)),
                other => panic!("{other}"),
            };
            assert_eq!(got, c["out"], "{line}");
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
    }
}
