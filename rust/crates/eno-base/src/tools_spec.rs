//! `src/lib/tools/spec.ts`; unit `shared:lib/tools#2`, note `shared-lib_tools-2.md`.
//!
//! The shapes of a generated tool and the pages it may link. The validator (`validateToolSpec`, with `officialSourceProblem`,
//! `inputValueProblem`, `TOOL_INTERNALS_BANNED` and `ToolCtx`) is not ported: validators stay in the TypeScript (decision 56),
//! which runs it at carry and build time, so Rust reads already checked JSON.
//!
//! The words of an output, a note and a rate stay JSON values: `tools_run` reads only their ids, figures and formulas.

use indexmap::IndexMap;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

/// Bump when a change alters what a spec means: every spec carries the version it was written for.
pub const TOOL_SPEC_VERSION: u32 = 1;

/// `Copy`: one text in both languages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bilingual {
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Money,
    Months,
    Number,
    Percent,
    Choice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutputFormat {
    #[serde(rename = "money")]
    Money,
    #[serde(rename = "percent")]
    Percent,
    #[serde(rename = "months")]
    Months,
    #[serde(rename = "number")]
    Number,
}

/// An official figure, with the page it was read on and the date it was read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRate {
    pub id: String,
    pub label: Value,
    pub value: f64,
    /// `money`, `percent` or `number`.
    pub unit: Value,
    /// `{ name, url }`.
    pub source: Value,
    pub as_of: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOutput {
    pub id: String,
    pub label: Value,
    pub formula: String,
    pub format: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolNote {
    pub when: String,
    pub text: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolChoice {
    pub value: f64,
    pub label: Bilingual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInput {
    pub id: String,
    pub kind: InputKind,
    pub label: Bilingual,
    pub help: Bilingual,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<ToolChoice>>,
}

/// A worked case: figures typed in, and what some outputs should then be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolTest {
    pub inputs: IndexMap<String, f64>,
    pub expect: IndexMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolExample {
    pub inputs: IndexMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolFaq {
    pub q: Bilingual,
    pub a: Bilingual,
}

/// One thing to check, why it matters, and the eno.vn page where the matching listings are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub text: Bilingual,
    pub why: Bilingual,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecklistSection {
    pub title: Bilingual,
    pub items: Vec<ChecklistItem>,
}

/// The `kind` of a checklist, its only value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChecklistKind {
    Checklist,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChecklistSpec {
    pub version: f64,
    pub kind: ChecklistKind,
    pub slug: String,
    pub title: Bilingual,
    pub description: Bilingual,
    pub intro: Bilingual,
    /// Paragraphs, separated by a blank line.
    pub how_it_works: Bilingual,
    /// One limitation a line.
    pub limitations: Bilingual,
    pub sections: Vec<ChecklistSection>,
    pub faqs: Vec<ToolFaq>,
    pub related: Vec<String>,
}

/// A spec without `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CalculatorSpec {
    pub version: f64,
    pub slug: String,
    pub title: Bilingual,
    pub description: Bilingual,
    pub intro: Bilingual,
    /// Paragraphs, separated by a blank line.
    pub how_it_works: Bilingual,
    /// One limitation a line.
    pub limitations: Bilingual,
    pub inputs: Vec<ToolInput>,
    pub outputs: Vec<ToolOutput>,
    pub notes: Vec<ToolNote>,
    pub example: ToolExample,
    pub tests: Vec<ToolTest>,
    pub faqs: Vec<ToolFaq>,
    pub related: Vec<String>,
    /// Official figures the formulas read (none when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rates: Option<Vec<ToolRate>>,
}

/// Either kind. Serialise with `js_compat::json::stringify`, so whole figures print as JavaScript prints them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolSpec {
    Checklist(ChecklistSpec),
    Calculator(CalculatorSpec),
}

pub fn is_checklist(s: &ToolSpec) -> bool {
    matches!(s, ToolSpec::Checklist(_))
}

/// One eno.vn page a tool may link, with the words its link prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ToolLink {
    pub path: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

// A file that cannot be read gives no links; the tests read it.
static TOOL_LINKS: LazyLock<Vec<ToolLink>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/tools-links.json")).unwrap_or_default()
});

/// `TOOL_LINKS`, in its order.
pub fn tool_links() -> &'static [ToolLink] {
    &TOOL_LINKS
}

/// `TOOL_LINKS[path]` as `(en, vi)`.
pub fn tool_link(path: &str) -> Option<(&'static str, &'static str)> {
    tool_links()
        .iter()
        .find(|l| l.path == path)
        .map(|l| (l.en, l.vi))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(text: &str) -> Vec<Value> {
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Each recorded spec reads into the types, is of the recorded kind and writes back with nothing lost or added.
    fn check(row: &Value) {
        let name = &row["name"];
        let spec: ToolSpec = serde_json::from_value(row["spec"].clone())
            .unwrap_or_else(|e| unreachable!("{name}: {e}"));
        assert_eq!(json!(is_checklist(&spec)), row["checklist"], "{name}");
        let back: Value =
            serde_json::from_str(&js_compat::json::stringify(&spec).unwrap()).unwrap();
        assert_eq!(back, row["spec"], "{name}");
    }

    #[test]
    fn reads_the_specs_of_the_typescript() {
        let recorded = rows(include_str!(
            "../tests/fixtures/shared-lib_tools-2-specs.jsonl"
        ));
        assert!(recorded.iter().any(|r| r["checklist"] == true));
        assert!(recorded.iter().any(|r| r["checklist"] == false));
        recorded.iter().for_each(check);
        assert_eq!(TOOL_SPEC_VERSION, 1);
    }

    #[test]
    fn refuses_another_kind_and_unknown_fields() {
        let recorded = rows(include_str!(
            "../tests/fixtures/shared-lib_tools-2-specs.jsonl"
        ));
        for row in &recorded {
            let edits = [
                ("kind", json!("quiz")),
                ("kind", json!("calculator")),
                ("kind", Value::Null),
                ("extra", json!(1)),
            ];
            for (key, value) in edits {
                let mut spec = row["spec"].clone();
                spec[key] = value;
                assert!(serde_json::from_value::<ToolSpec>(spec).is_err(), "{key}");
            }
        }
    }

    #[test]
    fn links_as_the_typescript_links() {
        for row in rows(include_str!(
            "../tests/fixtures/shared-lib_tools-2-links.jsonl"
        )) {
            let path = row[0].as_str().unwrap();
            let got = tool_link(path).map(|(en, vi)| [en, vi]);
            assert_eq!(json!(got), row[1], "{path:?}");
        }
        assert_eq!(tool_links().len(), 16);
        assert_eq!(tool_links()[0].path, "/tools");
    }
}
