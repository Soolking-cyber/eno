//! `src/lib/classroom/quiet-error.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! An error as it may be logged from a write that carried what a learner said: only its kind and code survive.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

/// The message to log. `name` is the error's kind (`Error` where it has none), `code` its code where that is a text.
#[must_use]
pub fn quiet_error(name: &str, code: Option<&str>) -> String {
    match code.filter(|c| !c.is_empty()) {
        Some(code) => format!("{name} {code} (details withheld: the write carried learner text)"),
        None => format!("{name} (details withheld: the write carried learner text)"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn an_error_is_hushed_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-safety.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "quietError" {
                // What TypeScript reads off the thrown value, then what it made of it.
                let e = &case[1][0];
                let name = e.get("name").and_then(Value::as_str).unwrap_or("Error");
                let code = e.get("code").and_then(Value::as_str);
                assert_eq!(quiet_error(name, code), case[2].as_str().unwrap(), "{line}");
                seen += 1;
            }
        }
        assert!(seen > 20, "{seen}");
    }
}
