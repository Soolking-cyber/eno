//! `src/lib/facet-tokens.ts`; unit `shared:lib#16`, note `shared-lib-16.md`.
//!
//! Facets with several values for one listing: `Listing.facetTokens` holds `|key:value|key:value|`, or NULL and never `||`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use indexmap::IndexSet;

/// `/^[a-z][a-z0-9]*$/i`, in ASCII only as JavaScript reads it.
fn is_key(key: &str) -> bool {
    key.starts_with(|c: char| c.is_ascii_alphabetic())
        && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `/^[a-z0-9][a-z0-9-]*$/i`
fn is_value(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

type Pairs<'a> = IndexSet<(&'a str, &'a str)>;

fn valid<'a>(key: &'a str, values: &[&'a str]) -> impl Iterator<Item = (&'a str, &'a str)> {
    let values = if is_key(key) { values } else { &[] };
    let values = values.iter().copied().filter(|value| is_value(value));
    values.map(move |value| (key, value))
}

fn write(pairs: &Pairs<'_>) -> Option<String> {
    if pairs.is_empty() {
        return None;
    }
    let mut out = String::from("|");
    for (key, value) in pairs {
        out.push_str(key);
        out.push(':');
        out.push_str(value);
        out.push('|');
    }
    Some(out)
}

/// The column for these facets. A key or a value the taxonomy could not have written is left out, a repeated pair counts once.
#[must_use]
pub fn build_facet_tokens(f: &[(&str, &[&str])]) -> Option<String> {
    write(
        &f.iter()
            .flat_map(|(key, values)| valid(key, values))
            .collect(),
    )
}

/// The text a filter for `key=value` looks for in the column.
#[must_use]
pub fn facet_token_for(key: &str, value: &str) -> String {
    format!("|{key}:{value}|")
}

/// Every pair of a stored column, in its order.
#[must_use]
pub fn parse_facet_tokens(s: Option<&str>) -> Vec<(&str, &str)> {
    s.unwrap_or_default()
        .split('|')
        .filter_map(|token| token.split_once(':'))
        .filter(|(key, _)| !key.is_empty())
        .collect()
}

/// The values stored for one key.
#[must_use]
pub fn facet_values<'a>(s: Option<&'a str>, key: &str) -> Vec<&'a str> {
    let pairs = parse_facet_tokens(s).into_iter();
    pairs.filter(|(k, _)| *k == key).map(|(_, v)| v).collect()
}

/// `stored` without the tokens of `keys`, then the values `next` has for them. Every other token stays, in its order.
#[must_use]
pub fn replace_facet_tokens(
    stored: Option<&str>,
    keys: &[&str],
    next: &HashMap<&str, Vec<&str>>,
) -> Option<String> {
    let mut pairs: Pairs<'_> = parse_facet_tokens(stored)
        .into_iter()
        .filter(|(key, _)| !keys.contains(key))
        .collect();
    for key in keys {
        pairs.extend(valid(key, next.get(key).map_or(&[], Vec::as_slice)));
    }
    write(&pairs)
}

/// The same tokens, whatever their order.
#[must_use]
pub fn same_facet_tokens(a: Option<&str>, b: Option<&str>) -> bool {
    let set = |s| parse_facet_tokens(s).into_iter().collect::<HashSet<_>>();
    set(a) == set(b)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn texts(v: &Value) -> Vec<&str> {
        let list = v.as_array().map_or(&[][..], Vec::as_slice);
        list.iter().filter_map(Value::as_str).collect()
    }

    /// Recorded by `oracle/tokens.ts` of the unit; `SHARED_LIB_16_TOKENS` names the full recording.
    #[test]
    fn as_the_typescript() {
        let full = std::env::var("SHARED_LIB_16_TOKENS")
            .map(|path| std::fs::read_to_string(path).unwrap());
        let text = full
            .as_deref()
            .unwrap_or(include_str!("../tests/fixtures/shared-lib-16-tokens.jsonl"));
        let mut seen = HashMap::new();
        for line in text.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let (name, a) = (case["f"].as_str().unwrap(), &case["a"]);
            let next = |v: &Value| -> Vec<(String, Vec<String>)> {
                serde_json::from_value(v.clone()).unwrap()
            };
            let got = match name {
                "build" => {
                    let facets = next(&a[0]);
                    let lists: Vec<(&str, Vec<&str>)> = facets
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.iter().map(String::as_str).collect()))
                        .collect();
                    let lists: Vec<(&str, &[&str])> =
                        lists.iter().map(|(k, v)| (*k, v.as_slice())).collect();
                    json!(build_facet_tokens(&lists))
                }
                "token" => json!(facet_token_for(
                    a[0].as_str().unwrap(),
                    a[1].as_str().unwrap()
                )),
                "parse" => json!(parse_facet_tokens(a[0].as_str())),
                "values" => json!(facet_values(a[0].as_str(), a[1].as_str().unwrap())),
                "replace" => {
                    let facets = next(&a[2]);
                    let map = facets
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.iter().map(String::as_str).collect()))
                        .collect();
                    json!(replace_facet_tokens(a[0].as_str(), &texts(&a[1]), &map))
                }
                "same" => json!(same_facet_tokens(a[0].as_str(), a[1].as_str())),
                other => unreachable!("{other}"),
            };
            assert_eq!(got, case["out"], "{case}");
            *seen.entry(name.to_owned()).or_insert(0) += 1;
        }
        assert!(
            seen.len() == 6 && seen.values().all(|n| *n > 20),
            "{seen:?}"
        );
    }
}
