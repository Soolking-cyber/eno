//! `src/lib/schools/suggest.ts`; unit `shared:lib/schools#2`, note `shared-lib_schools-2.md`.
//!
//! "Suggest a school": pure. A suggestion passes the same validation as an imported school.

use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::find_banned_word;
use eno_base::schools_constants::{SUGGESTION_NOTE_MAX, is_hcmc_area};
use js_compat::text::{is_space, trim, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use crate::import_entries::clean;
use crate::logic::{is_generic_employer, norm_employer};

/// Hosts many schools share (a page on a social network, a site builder): a match on one says nothing.
const SHARED_HOSTS: [&str; 18] = [
    "facebook.com",
    "fb.com",
    "fb.me",
    "instagram.com",
    "linkedin.com",
    "tiktok.com",
    "youtube.com",
    "zalo.me",
    "google.com",
    "goo.gl",
    "linktr.ee",
    "wixsite.com",
    "blogspot.com",
    "wordpress.com",
    "weebly.com",
    "business.site",
    "canva.site",
    "notion.site",
];

/// A website's host for matching (lower case, no `www.`); `None` when there is none or it is a shared one.
#[must_use]
pub fn website_key(url: Option<&str>) -> Option<String> {
    let url = Url::parse(url.filter(|url| !url.is_empty())?).ok()?;
    let host = url.host_str().unwrap_or_default().to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let shared = SHARED_HOSTS.iter().any(|s| {
        host.strip_suffix(s)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    });
    (host.contains('.') && !shared).then(|| host.to_owned())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SuggestionInput<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub website: Option<&'a str>,
    pub districts: Option<&'a [String]>,
    pub note: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionRefusal {
    SchoolNameInvalid,
    WebsiteInvalid,
    DistrictInvalid,
    ContactInText,
    BannedWords,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedSuggestion {
    /// The row a moderator would add, as `clean` of `import-entries.ts` answers it.
    pub row: Value,
    pub name_key: String,
    pub host: Option<String>,
    pub note: String,
}

/// The answers of the other units.
pub trait SuggestionRules {
    fn contains_phone_number(&self, text: &str) -> bool {
        contains_phone_number(text)
    }
    fn has_banned_word(&self, text: &str) -> bool {
        find_banned_word(text).is_some()
    }
    fn is_hcmc_area(&self, area: &str) -> bool {
        is_hcmc_area(&Value::from(area))
    }
    fn clean(&self, entry: &Value) -> Value {
        clean(entry)
    }
    fn norm_employer(&self, name: &str) -> String {
        norm_employer(Some(name))
    }
    fn is_generic_employer(&self, normalised: &str) -> bool {
        is_generic_employer(normalised)
    }
}

struct Live;

impl SuggestionRules for Live {}

/// A teacher's suggestion, checked.
///
/// # Errors
/// The one reason it is refused.
pub fn check_suggestion(
    input: &SuggestionInput<'_>,
) -> Result<CheckedSuggestion, SuggestionRefusal> {
    check_suggestion_with(input, &Live)
}

/// `.trim().replace(/\s+/g, ' ')`.
fn one_line(text: &str) -> String {
    let words: Vec<&str> = trim(text)
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// `/[^\s@]+@[^\s@]+\.[a-z]{2,}/i`, found anywhere.
fn has_email(text: &str) -> bool {
    text.split(is_space).any(|word| {
        let mut parts = word.split('@');
        let mut before = parts.next().unwrap_or_default();
        parts.any(|after| {
            let local = !std::mem::replace(&mut before, after).is_empty();
            local
                && after.match_indices('.').any(|(at, _)| {
                    let ending = after.as_bytes().get(at + 1..at + 3);
                    at > 0 && ending.is_some_and(|two| two.iter().all(u8::is_ascii_alphabetic))
                })
        })
    })
}

/// `/^https?:\/\//i`.
fn has_scheme(website: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        website
            .get(..scheme.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
    })
}

/// [`check_suggestion`] with the other units' answers given.
///
/// # Errors
/// As [`check_suggestion`].
pub fn check_suggestion_with(
    input: &SuggestionInput<'_>,
    rules: &dyn SuggestionRules,
) -> Result<CheckedSuggestion, SuggestionRefusal> {
    use SuggestionRefusal as No;
    let max = usize::try_from(SUGGESTION_NOTE_MAX).unwrap_or(usize::MAX);
    let note = utf16_truncate(&one_line(input.note.unwrap_or_default()), max);
    let name = one_line(input.name);
    for text in [&name, &note] {
        if rules.contains_phone_number(text) || has_email(text) {
            return Err(No::ContactInText);
        }
        if rules.has_banned_word(text) {
            return Err(No::BannedWords);
        }
    }
    let districts = input.districts.unwrap_or_default();
    if districts.iter().any(|d| !rules.is_hcmc_area(d)) {
        return Err(No::DistrictInvalid);
    }
    let website = trim(input.website.unwrap_or_default());
    let full = (!website.is_empty()).then(|| {
        if has_scheme(website) {
            website.to_owned()
        } else {
            format!("https://{website}")
        }
    });
    if let Some(full) = &full {
        let usable = Url::parse(full).is_ok_and(|u| {
            matches!(u.scheme(), "https" | "http") && u.host_str().is_some_and(|h| h.contains('.'))
        });
        if !usable {
            return Err(No::WebsiteInvalid);
        }
    }
    let mut cleaned = rules.clean(&json!({
        "name": name,
        "kind": input.kind,
        "website": full,
        "districts": districts,
        "summary": "",
    }));
    if cleaned["ok"] != Value::Bool(true) {
        let starts = |prefix: &str| {
            cleaned["why"].as_array().is_some_and(|why| {
                why.iter()
                    .any(|w| w.as_str().is_some_and(|w| w.starts_with(prefix)))
            })
        };
        return Err(if starts("website") {
            No::WebsiteInvalid
        } else if starts("district") {
            No::DistrictInvalid
        } else {
            No::SchoolNameInvalid
        });
    }
    let row = cleaned["row"].take();
    let name_key = rules.norm_employer(row["name"].as_str().unwrap_or_default());
    // ⛔ A generic phrase is no school's name: it would match every job ad that says it.
    if rules.is_generic_employer(&name_key) || row["aliases"].as_array().is_none_or(Vec::is_empty) {
        return Err(No::SchoolNameInvalid);
    }
    let host = website_key(row["website"].as_str());
    Ok(CheckedSuggestion {
        row,
        name_key,
        host,
        note,
    })
}

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;
