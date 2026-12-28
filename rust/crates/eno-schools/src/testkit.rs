//! What the tests of this unit share: the recordings, one case a line.

#![allow(clippy::unwrap_used)]

use serde_json::Value;

macro_rules! fixtures {
    ($($name:literal),+ $(,)?) => {
        [$(include_str!(concat!("../tests/fixtures/schools-1-", $name, ".jsonl"))),+]
    };
}
pub(crate) use fixtures;

/// The cases of some recordings, each `[what, input, answer, …]`.
pub(crate) fn cases(files: &[&str]) -> Vec<Value> {
    files
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub(crate) fn str_of(v: &Value) -> &str {
    v.as_str().unwrap()
}

pub(crate) fn int(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

/// Numbers compare as numbers: JSON writes `3` where Rust writes `3.0`.
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Fails with every difference counted and the first ones shown.
#[derive(Default)]
pub(crate) struct Differences {
    pub compared: usize,
    found: Vec<String>,
}

impl Differences {
    pub fn check(&mut self, case: &Value, got: &Value, want: &Value) {
        self.compared += 1;
        if !same(got, want) {
            self.found
                .push(format!("{case}\n   got {got}\n  want {want}"));
        }
    }

    pub fn done(self) {
        assert!(self.compared > 0, "nothing was compared");
        assert!(
            self.found.is_empty(),
            "{} of {} differ:\n{}",
            self.found.len(),
            self.compared,
            self.found[..self.found.len().min(8)].join("\n")
        );
        println!("compared {}", self.compared);
    }
}
