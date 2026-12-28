//! `src/lib/concierge/brief.ts`; unit `area:concierge#2`, note `area-concierge-2.md`.
//!
//! The model's standing instructions and the shape of its answer, exported whole (`rust/contract/concierge-brief.json`). The model writes the
//! properties in the order of the schema, and the action has to come first: the order of the keys is part of the export.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::taxonomy::{RangeColumn, TAXONOMY};
use js_compat::{json, number};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Contract {
    /// With `{MAX_YEAR}` where the newest model year goes.
    instructions: String,
    schema: Value,
    gemini_schema: Value,
    pub(crate) categories: Vec<String>,
    pub(crate) hidden_subcategories: Vec<String>,
}

fn read() -> serde_json::Result<Contract> {
    serde_json::from_str(include_str!("../../../contract/concierge-brief.json"))
}

/// The file is compiled in and a test reads it, so the empty one is never served.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "concierge-brief.json");
        Contract::default()
    })
});

pub(crate) fn contract() -> &'static Contract {
    &CONTRACT
}

fn with_year(instructions: &str, newest: f64) -> String {
    instructions.replace("{MAX_YEAR}", &number::to_string(newest))
}

/// The same text on every call: the providers keep what they read of it. The year is the taxonomy's, so it changes with a new process only.
#[must_use]
pub fn concierge_instructions() -> &'static str {
    static TEXT: LazyLock<String> = LazyLock::new(|| {
        let mut ranges = TAXONOMY
            .iter()
            .flat_map(|c| &c.facets)
            .filter_map(|f| f.range.as_ref());
        let year = ranges.find(|r| r.column == RangeColumn::Year);
        with_year(&contract().instructions, year.map_or(f64::NAN, |r| r.max))
    });
    &TEXT
}

/// `CONCIERGE_JSON_SCHEMA`, as `JSON.stringify` writes it.
#[must_use]
pub fn concierge_schema() -> &'static RawValue {
    static SCHEMA: LazyLock<Box<RawValue>> = LazyLock::new(|| {
        json::stringify(&contract().schema)
            .and_then(RawValue::from_string)
            .unwrap_or_default()
    });
    &SCHEMA
}

/// `GEMINI_CONCIERGE_SCHEMA`: the same with `propertyOrdering` on every object, which `OpenAI` refuses.
#[must_use]
pub fn gemini_concierge_schema() -> &'static Value {
    &contract().gemini_schema
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_model_year_is_the_only_gap() {
        let text = &read().unwrap().instructions;
        assert_eq!(text.matches("range 1990-{MAX_YEAR}").count(), 1);
        assert_eq!(text.matches("{MAX_YEAR}").count(), 1);
        let next = time::OffsetDateTime::now_utc().year() + 1;
        let served = concierge_instructions();
        assert_eq!(served, with_year(text, f64::from(next)));
        assert!(served.contains(&format!("range 1990-{next}")));
        assert!(!served.contains("{MAX_YEAR}"));
        assert!(std::ptr::eq(served, concierge_instructions()));
    }

    /// Every object asks for all of its properties, in their order, and takes no other; only Gemini's copy says the order twice.
    fn strict(node: &Value, gemini: bool) -> usize {
        let mut objects = 0;
        if let Some(properties) = node["properties"].as_object() {
            let names = Value::from(properties.keys().cloned().collect::<Vec<_>>());
            assert_eq!(node["required"], names);
            assert_eq!(node["additionalProperties"], false);
            let ordering = node.get("propertyOrdering");
            assert_eq!(ordering, gemini.then_some(&names));
            objects = 1 + properties
                .values()
                .map(|p| strict(p, gemini))
                .sum::<usize>();
        }
        objects + node.get("items").map_or(0, |items| strict(items, gemini))
    }

    #[test]
    fn the_action_is_written_first() {
        let schema: Value = serde_json::from_str(concierge_schema().get()).unwrap();
        for (schema, gemini) in [(&schema, false), (gemini_concierge_schema(), true)] {
            assert_eq!(strict(schema, gemini), 3);
            let names: Vec<_> = schema["properties"].as_object().unwrap().keys().collect();
            assert_eq!(names, ["action", "say", "chips", "end"]);
            let shelves = schema["properties"]["action"]["properties"]["category"]["enum"]
                .as_array()
                .unwrap();
            assert_eq!(shelves[0], "");
            assert_eq!(shelves[1..], contract().categories[..]);
        }
        assert!(!concierge_schema().get().contains('\n'));
    }

    #[test]
    #[ignore = "the full recording: ENO_CONCIERGE_BRIEF names the unpacked oracle/full/brief.jsonl.gz"]
    fn the_texts_are_those_of_the_typescript_byte_for_byte() {
        let path = std::env::var("ENO_CONCIERGE_BRIEF").unwrap();
        let recorded = std::fs::read_to_string(path).unwrap();
        for line in recorded.lines() {
            let (year, instructions, schema, gemini): (f64, String, String, String) =
                serde_json::from_str(line).unwrap();
            assert!(with_year(&contract().instructions, year + 1.0) == instructions);
            assert_eq!(concierge_schema().get(), schema);
            assert_eq!(json::stringify(gemini_concierge_schema()).unwrap(), gemini);
        }
        assert_eq!(recorded.lines().count(), 3);
    }
}
