//! `src/lib/schools/import-entries.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! The validation of an imported (or suggested) school. An entry and its answer are JSON, as TypeScript prints them:
//! a field TypeScript leaves `undefined` is absent from the row, one it clears is `null` (or `""` for the summary).

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_base::{
    fold::fold,
    phone::contains_phone_number,
    publish_guard::find_banned_word,
    schools_constants::{is_hcmc_area, is_school_kind},
};
use js_compat::text::{is_space, trim, utf16_len};
use serde::Serialize;
use serde_json::{Map, Value, json};
use url::Url;

use crate::logic::{is_generic_employer, norm_employer};

/// Static routes under `/schools`: never a school's slug.
pub const RESERVED_SLUGS: [&str; 2] = ["awards", "suggest"];

#[must_use]
pub fn slugify(name: &str) -> String {
    let text = fold(name).replace(['\'', '’'], "").replace('&', " and ");
    let words: Vec<&str> = text
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .collect();
    let mut slug = words.join("-");
    slug.truncate(80);
    slug.trim_end_matches('-').to_owned()
}

/// The answers of the other units that `clean` asks.
struct Rules<'a> {
    banned: &'a dyn Fn(&str) -> bool,
    phone: &'a dyn Fn(&str) -> bool,
}

/// `{ok: true, row}` or `{ok: false, why}`.
#[must_use]
pub fn clean(e: &Value) -> Value {
    clean_with(
        e,
        &Rules {
            banned: &|text| find_banned_word(text).is_some(),
            phone: &contains_phone_number,
        },
    )
}

fn refused(why: Vec<String>) -> Value {
    json!({ "ok": false, "why": why })
}

fn web(url: &str) -> Option<Result<Url, ()>> {
    let url = Url::parse(url).ok()?;
    Some(if matches!(url.scheme(), "https" | "http") {
        Ok(url)
    } else {
        Err(())
    })
}

/// `t.slice(0, 40)`. A cut through the middle of a character leaves half of it in JavaScript; here it is dropped.
fn first_40(text: &str) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 40
        })
        .collect()
}

/// Each once, in the order first seen.
fn unique(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    all.into_iter()
        .filter(|one| seen.insert(one.clone()))
        .collect()
}

/// A field that must be a list of strings within `max`. `None`: the entry does not say.
fn list(e: &Value, field: &str, max: usize, why: &mut Vec<String>) -> Option<Vec<String>> {
    let value = e.get(field).filter(|v| !v.is_null())?;
    let strings: Option<Vec<&str>> = value
        .as_array()
        .and_then(|all| all.iter().map(Value::as_str).collect());
    let Some(strings) = strings else {
        why.push(format!("{field} is not a list of strings"));
        return Some(Vec::new());
    };
    let out = unique(
        strings
            .into_iter()
            .map(trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    );
    if out.len() > max {
        why.push(format!("{field} has {} entries (max {max})", out.len()));
    }
    Some(out)
}

fn clean_with(e: &Value, rules: &Rules<'_>) -> Value {
    if !e.is_object() {
        return refused(vec!["entry is not an object".to_owned()]);
    }
    for k in ["name", "kind", "slug", "website", "summary", "summaryVi"] {
        if e.get(k).is_some_and(|v| !v.is_null() && !v.is_string()) {
            return refused(vec![format!("{k} is not a string")]);
        }
    }
    let text = |k: &str| e.get(k).and_then(Value::as_str);
    let mut why = Vec::new();

    let words: Vec<&str> = trim(text("name").unwrap_or_default())
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let name = words.join(" ");
    if !(2..=120).contains(&utf16_len(&name)) {
        why.push("name length".to_owned());
    }
    if !e.get("kind").is_some_and(is_school_kind) {
        let shown = match e.get("kind") {
            None => "undefined",
            Some(kind) => kind.as_str().unwrap_or("null"),
        };
        why.push(format!("kind \"{shown}\""));
    }
    let slug = text("slug").map_or_else(|| slugify(&name), str::to_owned);
    let slug = trim(&slug);
    let shaped = slug.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    });
    if !shaped || slug.len() > 80 {
        why.push(format!("slug \"{slug}\""));
    }
    if RESERVED_SLUGS.contains(&slug) {
        why.push(format!("slug \"{slug}\" is reserved"));
    }
    let mut website = e.get("website").map(|_| Value::Null);
    if let Some(given) = text("website").filter(|w| !w.is_empty()) {
        match web(given) {
            Some(Ok(url)) => website = Some(Value::from(url.as_str())),
            Some(Err(())) => why.push("website protocol".to_owned()),
            None => why.push("website url".to_owned()),
        }
    }
    let summary = e
        .get("summary")
        .map(|v| trim(v.as_str().unwrap_or_default()).to_owned());
    let summary_vi = e.get("summaryVi").map(|v| {
        let text = trim(v.as_str().unwrap_or_default());
        if text.is_empty() {
            Value::Null
        } else {
            Value::from(text)
        }
    });
    if utf16_len(summary.as_deref().unwrap_or_default()) > 600 {
        why.push("summary > 600 chars".to_owned());
    }
    for t in [
        name.as_str(),
        summary.as_deref().unwrap_or_default(),
        text("summaryVi").unwrap_or_default(),
    ] {
        if (rules.banned)(t) {
            why.push(format!("banned word in \"{}\"", first_40(t)));
        }
        if (rules.phone)(t) {
            why.push(format!("phone number in \"{}\"", first_40(t)));
        }
    }
    let source_urls = list(e, "sourceUrls", 10, &mut why);
    for u in source_urls.iter().flatten() {
        if !matches!(web(u), Some(Ok(_))) {
            why.push(format!("sourceUrl \"{u}\""));
        }
    }
    let raw_aliases = list(e, "aliases", 20, &mut why).unwrap_or_default();
    for a in &raw_aliases {
        if utf16_len(a) > 120 {
            why.push(format!("alias longer than 120 chars \"{}…\"", first_40(a)));
        }
        if (rules.banned)(a) {
            why.push(format!("banned word in alias \"{}\"", first_40(a)));
        }
        if (rules.phone)(a) {
            why.push(format!("phone number in alias \"{}\"", first_40(a)));
        }
    }
    // A generic phrase is never an alias, not even the school's own name.
    let aliases = unique(
        std::iter::once(&name)
            .chain(&raw_aliases)
            .map(|a| norm_employer(Some(a)))
            .filter(|a| !is_generic_employer(a)),
    );
    let districts = list(e, "districts", 30, &mut why);
    for d in districts.iter().flatten() {
        if !is_hcmc_area(&Value::from(d.as_str())) {
            why.push(format!("district \"{d}\" is not in HCMC_AREAS"));
        }
    }
    let curricula = list(e, "curricula", 10, &mut why);
    if !why.is_empty() {
        return refused(why);
    }
    let mut row = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            row.insert(key.to_owned(), value);
        }
    };
    put("slug", Some(Value::from(slug)));
    put("name", Some(Value::from(name.as_str())));
    put("kind", e.get("kind").cloned());
    put("website", website);
    put("districts", districts.map(Value::from));
    put("curricula", curricula.map(Value::from));
    put("summary", summary.map(Value::from));
    put("summaryVi", summary_vi);
    put("aliases", Some(Value::from(aliases)));
    put("sourceUrls", source_urls.map(Value::from));
    json!({ "ok": true, "row": row })
}

/// An entry `clean` refused.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Refused {
    pub at: usize,
    pub name: String,
    pub why: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entries {
    pub rows: Vec<Value>,
    pub refused: Vec<Refused>,
}

/// The whole file: its shape, every entry, and duplicates inside it.
///
/// # Errors
/// The message TypeScript throws: a wrong shape, a slug twice, an alias of two schools.
pub fn read_entries(raw: &Value) -> Result<Entries, String> {
    read_entries_with(raw, &clean)
}

fn read_entries_with(raw: &Value, clean: &dyn Fn(&Value) -> Value) -> Result<Entries, String> {
    let Some(entries) = raw.get("schools").and_then(Value::as_array) else {
        return Err("the file must be { \"schools\": [ … ] } — nothing was written".to_owned());
    };
    let mut out = Entries {
        rows: Vec::new(),
        refused: Vec::new(),
    };
    for (at, e) in entries.iter().enumerate() {
        let mut answer = clean(e);
        if answer["ok"] == Value::Bool(true) {
            out.rows.push(answer["row"].take());
        } else {
            let name = e.get("name").and_then(Value::as_str).unwrap_or_default();
            out.refused.push(Refused {
                at,
                name: name.to_owned(),
                why: answer["why"].take(),
            });
        }
    }
    let mut slugs: HashMap<&str, &str> = HashMap::new();
    let mut aliases: HashMap<&str, &str> = HashMap::new();
    for row in &out.rows {
        let slug = row["slug"].as_str().unwrap_or_default();
        let name = row["name"].as_str().unwrap_or_default();
        if let Some(first) = slugs.insert(slug, name) {
            return Err(format!("duplicate slug \"{slug}\": {first} / {name}"));
        }
        for a in row["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(other) = aliases.insert(a, slug)
                && other != slug
            {
                return Err(format!(
                    "alias \"{a}\" claimed by both {other} and {slug} — give one of them a more specific alias"
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "import_entries_tests.rs"]
mod tests;
