//! `src/lib/mcp/arg-names.ts`; unit `area:mcp#3`, note `area-mcp-3.md`.

use js_compat::json::{as_javascript, stringify};
use serde_json::{Map, Value};

/// Old spelling, new spelling. The order is the order the new keys are appended in.
pub const OLD_ARG_NAMES: [(&str, &str); 7] = [
    ("categorySlug", "category_slug"),
    ("externalId", "external_id"),
    ("listingType", "listing_type"),
    ("salaryM", "salary_m"),
    ("avatarUrl", "avatar_url"),
    ("adId", "ad_id"),
    ("applyBy", "apply_by"),
];

fn rename_in(map: &mut Map<String, Value>) -> Result<(), String> {
    for (old, now) in OLD_ARG_NAMES {
        let Some(value) = map.get(old) else {
            continue;
        };
        match map.get(now) {
            // `JSON.stringify` of a parsed value cannot fail, so the two `Ok`s compare as texts.
            Some(current) if stringify(current).ok() != stringify(value).ok() => {
                return Err(format!(
                    "Send {now} once: it came as both {now} and {old}, with different values."
                ));
            }
            Some(_) => {}
            None => {
                let value = value.clone();
                map.insert(now.to_owned(), value);
            }
        }
        map.shift_remove(old);
    }
    Ok(())
}

/// A call's arguments with the old names moved to the new ones, at the top and in each row of
/// `listings`. Err = the conflict sentence.
pub fn current_arg_names(args: Value) -> Result<Value, String> {
    // Key order and numbers as `JSON.parse` holds them: the conflict test compares texts.
    let mut args = as_javascript(args);
    if let Value::Object(top) = &mut args {
        rename_in(top)?;
        if let Some(Value::Array(rows)) = top.get_mut("listings") {
            for (i, row) in rows.iter_mut().enumerate() {
                if let Value::Object(row) = row {
                    rename_in(row).map_err(|conflict| format!("Row {}: {conflict}", i + 1))?;
                }
            }
        }
    }
    Ok(args)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn answers_as_the_typescript() {
        let cases = include_str!("../tests/fixtures/mcp_arg_names.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let input: Value = serde_json::from_str(case["in"].as_str().unwrap()).unwrap();
            let got = match current_arg_names(input) {
                Ok(args) => format!("{{\"args\":{}}}", stringify(&args).unwrap()),
                Err(conflict) => {
                    format!("{{\"conflict\":{}}}", stringify(&conflict).unwrap())
                }
            };
            assert_eq!(got, case["out"].as_str().unwrap(), "{line}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }
}
