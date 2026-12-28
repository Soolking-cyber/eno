//! `src/lib/vn-ward-pairs.ts`; unit `area:geo#1`, note `area-geo-1.md`.
//!
//! The pilot ported it for its routes, in `eno-geo` (`tables.rs`, `places.rs`); that copy is used, not a second one written.
//! `PROVINCE_ALIASES` is `provinceAliases` of rust/contract/geo.json, which only `provinceOf` reads.

pub use eno_geo::{is_known_province, province_of, ward_of};

/// `isWardOf`: a ward of that province, each name in either spelling.
#[must_use]
pub fn is_ward_of(name: &str, province: &str) -> bool {
    ward_of(name, province).is_some()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Recorded by running the TypeScript; `ORACLE_FULL` names the whole recording, unpacked.
    #[test]
    fn the_answers_are_those_of_the_typescript() {
        let text = match std::env::var("ORACLE_FULL") {
            Ok(path) => std::fs::read_to_string(path).unwrap(),
            Err(_) => include_str!("../tests/fixtures/area-geo-1-wards.jsonl").to_owned(),
        };
        let mut compared = 0;
        let mut wrong = Vec::new();
        for line in text.lines() {
            let case: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            let text = |at: usize| case["a"][at].as_str().unwrap();
            let ours = match case["f"].as_str() {
                Some("ward") => json!(ward_of(text(0), text(1))),
                Some("known") => json!(is_known_province(text(0))),
                Some("of") => json!(province_of(text(0))),
                // The other functions are compared in `eno-geo`; some of their lines only JavaScript reads.
                _ => continue,
            };
            compared += 1;
            if ours != case["o"] || case.get("t").is_some() {
                wrong.push(format!("{line} ours: {ours}"));
            }
        }
        println!("compared {compared}");
        assert!(compared > 500, "{compared}");
        let first: Vec<_> = wrong.iter().take(8).collect();
        assert!(wrong.is_empty(), "{}: {first:#?}", wrong.len());
    }

    #[test]
    fn a_ward_has_one_name_and_needs_its_own_province() {
        assert_eq!(ward_of("Hoi An", "Da Nang"), Some("Hội An"));
        assert!(!is_ward_of("Bắc Từ Liêm", "Hà Nội"));
    }
}
