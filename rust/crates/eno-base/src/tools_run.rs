//! `src/lib/tools/run.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! A generated tool, run. The formula cache of the TypeScript cannot be seen from outside and is not kept.

use crate::tools_expr::{Value, evaluate, parse_formula};
use crate::tools_spec::OutputFormat;
use crate::tools_spec::ToolNote;
use crate::tools_spec::ToolOutput;
use crate::tools_spec::ToolRate;
use indexmap::IndexMap;
use js_compat::intl::{Locale, Zone, format_number, long_date};
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRun {
    /// Each output's value, or `None`: "cannot compute" with these figures.
    pub outputs: IndexMap<String, Option<f64>>,
    /// The indexes of the notes whose condition holds.
    pub notes: Vec<usize>,
}

pub fn run_tool(
    outputs: &[ToolOutput],
    notes: &[ToolNote],
    rates: &[ToolRate],
    inputs: &IndexMap<String, f64>,
) -> ToolRun {
    // What the reader typed, then the official figures: last, so no typed value can stand for one.
    let mut env: HashMap<String, Value> = inputs
        .iter()
        .map(|(id, v)| (id.clone(), Value::Number(*v)))
        .chain(rates.iter().map(|r| (r.id.clone(), Value::Number(r.value))))
        .collect();
    let value_of = |formula: &str, env: &HashMap<String, Value>| {
        parse_formula(formula)
            .ok()
            .and_then(|node| evaluate(&node, env))
    };
    let mut results = IndexMap::new();
    for o in outputs {
        let number = match value_of(&o.formula, &env) {
            Some(Value::Number(v)) => Some(v),
            _ => None,
        };
        results.insert(o.id.clone(), number);
        // A later formula that reads an output with no value cannot compute either.
        if let Some(v) = number {
            env.insert(o.id.clone(), Value::Number(v));
        }
    }
    let notes = notes
        .iter()
        .enumerate()
        .filter(|(_, n)| value_of(&n.when, &env) == Some(Value::Bool(true)))
        .map(|(i, _)| i)
        .collect();
    ToolRun {
        outputs: results,
        notes,
    }
}

/// `PRINTED_UNIT`: what a page prints at each format's precision.
pub fn printed_unit(f: OutputFormat) -> f64 {
    match f {
        OutputFormat::Money => 1.0,
        OutputFormat::Percent | OutputFormat::Months => 0.1,
        OutputFormat::Number => 0.01,
    }
}

/// An output as the page prints it, in en or vi grouping.
pub fn format_output(v: f64, f: OutputFormat, l: Locale) -> String {
    let nf = |v: f64, max: u8| format_number(v, l, 0, max);
    match f {
        OutputFormat::Money => {
            // `Math.round(v) || 0`: never "-0 đ" or "NaN đ".
            let whole = js_compat::number::round(v);
            let whole = if whole == 0.0 || whole.is_nan() {
                0.0
            } else {
                whole
            };
            format!("{} đ", nf(whole, 0))
        }
        OutputFormat::Percent => format!("{}%", nf(v, 1)),
        OutputFormat::Months => {
            let unit = match l {
                Locale::Vi => "tháng",
                Locale::En if v == 1.0 => "month",
                Locale::En => "months",
            };
            format!("{} {unit}", nf(v, 1))
        }
        OutputFormat::Number => nf(v, 2),
    }
}

fn locale(lang: &str) -> Locale {
    if lang == "vi" { Locale::Vi } else { Locale::En }
}

/// An official figure as the page prints it. `unit` is `money`, `percent` or `number`; `lang` is `en` or `vi`.
pub fn format_rate(value: f64, unit: &str, lang: &str) -> String {
    let l = locale(lang);
    match unit {
        "money" => format_output(value, OutputFormat::Money, l),
        "percent" => format!("{}%", format_number(value, l, 0, 3)),
        _ => format_number(value, l, 0, 4),
    }
}

/// The date an official figure was read: `1 January 2026`, `1 tháng 1 2026` (the live Bun prints no comma).
///
/// The TypeScript throws for what is not a date; this gives `""`. The validator lets no such date into a spec.
pub fn format_as_of(iso: &str, lang: &str) -> String {
    let mut parts = iso.split('-').map(js_compat::number::from_text);
    let mut next = || parts.next().unwrap_or(f64::NAN);
    let (y, m, d) = (next(), next(), next());
    let ms = js_compat::date::utc(y, m - 1.0, d, 0.0, 0.0, 0.0, 0.0);
    long_date(ms, locale(lang), Zone::Utc).unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tools_expr::tests::{number, rows};
    use serde_json::{Value as Json, json};

    fn list<T: serde::de::DeserializeOwned>(spec: &Json, key: &str) -> Vec<T> {
        match spec.get(key) {
            Some(v) => serde_json::from_value(v.clone()).unwrap(),
            None => Vec::new(),
        }
    }

    /// The recorded output, note and rate rows lack the words; only what a run reads is filled in.
    fn filled(spec: &Json, key: &str, words: &[&str]) -> Json {
        let mut items = spec.get(key).cloned().unwrap_or_else(|| json!([]));
        for item in items.as_array_mut().unwrap() {
            for word in words {
                if item.get(word).is_none() {
                    item[*word] = json!("");
                }
            }
        }
        json!({ key: items })
    }

    fn check(spec: &Json, row: &Json) {
        let outputs: Vec<ToolOutput> =
            list(&filled(spec, "outputs", &["label", "format"]), "outputs");
        let notes: Vec<ToolNote> = list(&filled(spec, "notes", &["text"]), "notes");
        let rates: Vec<ToolRate> = list(
            &filled(spec, "rates", &["label", "unit", "source", "asOf"]),
            "rates",
        );
        let inputs = row["inputs"]
            .as_object()
            .unwrap()
            .iter()
            // `JSON.stringify` drops a key whose value is `undefined`, and writes no NaN here.
            .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
            .collect();
        let got = run_tool(&outputs, &notes, &rates, &inputs);
        let want = row["outputs"].as_array().unwrap();
        assert_eq!(got.outputs.len(), want.len(), "{row}");
        for ((id, value), want) in got.outputs.iter().zip(want) {
            assert_eq!(want[0], id.as_str(), "{row}");
            let want = (!want[1].is_null()).then(|| number(&want[1]));
            assert_eq!(*value, want, "{id}: {row}");
        }
        assert_eq!(json!(got.notes), row["notes"], "{row}");
    }

    #[test]
    fn runs_as_the_typescript_runs() {
        // The specs as they were recorded, not the carried ones, which change with a carry.
        let specs: HashMap<String, Json> =
            include_str!("../tests/fixtures/shared-lib_tools-1-run-specs.jsonl")
                .lines()
                .map(|line| serde_json::from_str::<Json>(line).unwrap())
                .map(|spec| (spec["slug"].as_str().unwrap().to_owned(), spec))
                .collect();
        for row in rows(
            "run",
            include_str!("../tests/fixtures/shared-lib_tools-1-run.jsonl"),
        ) {
            check(&specs[row["slug"].as_str().unwrap()], &row);
        }
        for row in rows(
            "run-odd",
            include_str!("../tests/fixtures/shared-lib_tools-1-run-odd.jsonl"),
        ) {
            check(&row["spec"], &row);
        }
    }

    #[test]
    fn prints_as_the_typescript_prints() {
        for row in rows(
            "format",
            include_str!("../tests/fixtures/shared-lib_tools-1-format.jsonl"),
        ) {
            let (v, lang) = (number(&row[0]), row[1].as_str().unwrap());
            let l = locale(lang);
            let got = [
                format_output(v, OutputFormat::Money, l),
                format_output(v, OutputFormat::Percent, l),
                format_output(v, OutputFormat::Months, l),
                format_output(v, OutputFormat::Number, l),
                format_rate(v, "money", lang),
                format_rate(v, "percent", lang),
                format_rate(v, "number", lang),
            ];
            assert_eq!(json!(got), json!(row.as_array().unwrap()[2..]), "{row}");
        }
        for row in rows(
            "asof",
            include_str!("../tests/fixtures/shared-lib_tools-1-asof.jsonl"),
        ) {
            let got = format_as_of(row[0].as_str().unwrap(), row[1].as_str().unwrap());
            assert_eq!(row[2], got, "{row}");
        }
        // The live Bun's Vietnamese form (note §6), which a Mac does not print.
        assert_eq!(format_as_of("2026-01-05", "vi"), "5 tháng 1 2026");
        assert_eq!(format_as_of("2026-02-30", "vi"), "2 tháng 3 2026");
        assert_eq!(format_as_of("soon", "en"), "");
        assert_eq!(printed_unit(OutputFormat::Months), 0.1);
    }
}
