//! `src/lib/teacher-cost-index-editions.ts`; unit `shared:lib#58`, note `shared-lib-58.md`.
//!
//! The frozen editions, newest first, and their errata, with the shape `editionSchema` holds them to. The raw files are compiled
//! in (`content_teacher_cost_index_editions`), so the test that parses them is what `next build` is to TypeScript: a bad file
//! fails there. At run time a bad file would leave the list empty and write a log line.
//! Others also import `EDITIONS`, `ERRATA`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::order::compare_utf16;
use serde::{Deserialize, Serialize};

use crate::content_teacher_cost_index_editions::{EDITION_FILES, ERRATA_FILE};
use crate::teacher_cost_index::{Erratum, ModelInputs, Output, RentCell, TakeHome};
use crate::teacher_cost_index::{nullable, present};

/// One dated publication of the index, not the edition of the site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edition {
    pub edition: String,
    pub frozen_at: String,
    #[serde(deserialize_with = "nullable")]
    pub note: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub series_break: Option<String>,
    pub rent: Rent,
    pub model: Model,
    pub outputs: Vec<Output>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rent {
    pub source: String,
    pub csv_sha256: String,
    pub snapshot_utc: String,
    pub rules_version: i64,
    /// Absent or a text, never `null`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sources: Option<String>,
    pub min_cell_n: i64,
    pub cells: Vec<RentCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Model {
    pub version: i64,
    pub inputs: ModelInputs,
    pub take_home: Vec<TakeHome>,
}

/// `EDITION_FILES.map(editionSchema.parse).sort(newestFirst)`.
///
/// # Errors
/// The id of the first file that is not an edition, and why.
fn load(files: &[(&str, &str)]) -> Result<Vec<Edition>, String> {
    let mut out = Vec::with_capacity(files.len());
    for (id, text) in files {
        let edition: Edition = serde_json::from_str(text).map_err(|e| format!("{id}: {e}"))?;
        if !edition.is_valid() {
            return Err(format!("{id}: a value the schema refuses"));
        }
        out.push(edition);
    }
    out.sort_by(|a, b| compare_utf16(&b.edition, &a.edition));
    Ok(out)
}

fn load_errata(text: &str) -> Result<Vec<Erratum>, String> {
    let errata: Vec<Erratum> = serde_json::from_str(text).map_err(|e| format!("errata: {e}"))?;
    if !errata.iter().all(Erratum::is_valid) {
        return Err("errata: a value the schema refuses".to_owned());
    }
    Ok(errata)
}

fn or_empty<T>(loaded: Result<Vec<T>, String>) -> Vec<T> {
    loaded.unwrap_or_else(|error| {
        tracing::error!(event = "teacher_cost_index.bad_file", error);
        Vec::new()
    })
}

pub static EDITIONS: LazyLock<Vec<Edition>> = LazyLock::new(|| or_empty(load(EDITION_FILES)));

/// Append-only corrections.
pub static ERRATA: LazyLock<Vec<Erratum>> = LazyLock::new(|| or_empty(load_errata(ERRATA_FILE)));

pub fn edition_by_id(id: &str) -> Option<&'static Edition> {
    EDITIONS.iter().find(|e| e.edition == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_file_is_accepted() {
        let editions = load(EDITION_FILES).unwrap();
        assert_eq!(editions.len(), EDITION_FILES.len());
        load_errata(ERRATA_FILE).unwrap();
        assert_eq!(EDITIONS.len(), editions.len());
        assert!(ERRATA.len() == load_errata(ERRATA_FILE).unwrap().len());
        assert!(EDITIONS.windows(2).all(|w| w[0].edition > w[1].edition));
        assert_eq!(edition_by_id("2026-10").unwrap().edition, "2026-10");
        assert!(edition_by_id("2026-1").is_none());
        assert!(edition_by_id("2026-10 ").is_none());
    }

    /// The parsed values written back are the files: nothing is lost, renamed or added.
    #[test]
    fn a_file_round_trips() {
        for (id, text) in EDITION_FILES {
            let want: Value = serde_json::from_str(text).unwrap();
            let got = serde_json::to_value(edition_by_id(id).unwrap()).unwrap();
            assert_eq!(numbers_as_f64(got), numbers_as_f64(want), "{id}");
        }
    }

    fn numbers_as_f64(v: Value) -> Value {
        match v {
            Value::Number(n) => n.as_f64().into(),
            Value::Array(a) => a.into_iter().map(numbers_as_f64).collect(),
            Value::Object(o) => o.into_iter().map(|(k, v)| (k, numbers_as_f64(v))).collect(),
            v => v,
        }
    }

    /// The first line is a small edition; each other line is one change to it (or an errata file) and whether zod accepts it.
    #[test]
    fn refuses_what_zod_refuses() {
        let text = include_str!("../tests/fixtures/teacher-cost-index-schema.jsonl");
        let mut lines = text.lines();
        let one: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let (mut n, mut accepted) = (0, 0);
        for line in lines {
            let case: Value = serde_json::from_str(line).unwrap();
            let ok = if case[0] == "errata" {
                load_errata(case[1].as_str().unwrap()).is_ok()
            } else {
                let mut edition = one.clone();
                let path = case[1].as_str().unwrap();
                let (parents, key) = path.rsplit_once('.').unwrap_or(("", path));
                let pointer: String = parents
                    .split('.')
                    .filter(|p| !p.is_empty())
                    .map(|p| format!("/{p}"))
                    .collect();
                match edition.pointer_mut(&pointer).unwrap() {
                    Value::Object(o) if case[0] == "del" => {
                        o.shift_remove(key);
                    }
                    Value::Object(o) => {
                        o.insert(key.to_owned(), case[2].clone());
                    }
                    Value::Array(a) => a[key.parse::<usize>().unwrap()] = case[2].clone(),
                    other => panic!("{other}"),
                }
                load(&[("x", &edition.to_string())]).is_ok()
            };
            assert_eq!(ok, case[3], "{line}");
            n += 1;
            accepted += i32::from(ok);
        }
        assert!(n > 80 && accepted > 10, "{n} {accepted}");
    }
}
