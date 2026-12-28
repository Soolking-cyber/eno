//! `src/lib/classroom/own-voice-script.ts`; unit `shared:lib/classroom#3`, note `shared-lib_classroom-3.md`.
//!
//! What a teacher reads aloud for their own voice, and how much of it was read.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::LazyLock;

use js_compat::text;
use serde::Deserialize;

pub const SCRIPT_LENGTH: usize = 6;

pub const SCRIPT_MATCH_MIN: f64 = 0.75;

#[derive(Deserialize)]
struct Texts {
    sentences: Vec<String>,
}

fn read_texts() -> serde_json::Result<Texts> {
    serde_json::from_str(include_str!("../../../contract/classroom-texts.json"))
}

/// In the order of the TypeScript: stored scripts name a sentence by its place.
///
/// The file is compiled in and a test reads it, so the empty list is never served.
pub static SENTENCES: LazyLock<Vec<String>> = LazyLock::new(|| {
    read_texts().map_or_else(
        |error| {
            tracing::error!(%error, "classroom-texts.json");
            Vec::new()
        },
        |texts| texts.sentences,
    )
});

/// `n` places of different sentences in a random order. `random` returns [0, 1), from a secure source.
pub fn pick_script(mut random: impl FnMut() -> f64, n: usize) -> Vec<usize> {
    let mut pool: Vec<usize> = (0..SENTENCES.len()).collect();
    for i in (1..pool.len()).rev() {
        let j = (random() * (i + 1) as f64).floor() as usize;
        pool.swap(i, j.min(i));
    }
    pool.truncate(n);
    pool
}

/// How a script is stored.
#[must_use]
pub fn script_key(i: &[usize]) -> String {
    let places: Vec<String> = i.iter().map(usize::to_string).collect();
    places.join(",")
}

/// The sentences of a stored script; `None` for anything that is not one: 4 to 10 different places, each of 1 to 3 digits.
#[must_use]
pub fn script_of(key: &str) -> Option<Vec<&'static str>> {
    let mut seen = HashSet::new();
    let mut sentences = Vec::new();
    for place in key.split(',') {
        if !(1..=3).contains(&place.len()) || !place.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let place: usize = place.parse().ok()?;
        if !seen.insert(place) {
            return None;
        }
        sentences.push(SENTENCES.get(place)?.as_str());
    }
    (4..=10).contains(&sentences.len()).then_some(sentences)
}

/// Lower-case words of the letters a to z and digits, without accents: what a transcript and a script are compared on.
#[must_use]
pub fn words_of(text: &str) -> Vec<String> {
    let plain = text::nfkd(&text::to_lower_case(text));
    let mut words = vec![String::new()];
    for c in plain.chars() {
        match (c, words.last_mut()) {
            // An apostrophe joins: "don't" is one word.
            ('\u{300}'..='\u{36f}' | '\'', _) => {}
            ('a'..='z' | '0'..='9', Some(word)) => word.push(c),
            _ => words.push(String::new()),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// How much of the script was read in its order, 0 to 1: the longest common subsequence of the words over the script's word count. Extra
/// words cost nothing.
#[must_use]
pub fn script_match(transcript: &str, script: &[&str]) -> f64 {
    let want = words_of(&script.join(" "));
    if want.is_empty() {
        return 0.0;
    }
    // One row of the table: `row[j]` is the longest for the first `j` words of the script.
    let mut row = vec![0_usize; want.len() + 1];
    for heard in words_of(transcript) {
        let mut before = 0;
        for (j, word) in want.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if *word == heard {
                before + 1
            } else {
                above.max(row[j])
            };
            before = above;
        }
    }
    row[want.len()] as f64 / want.len() as f64
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// `‹a40›` in a recording is forty letters `a`: written out, the made-up key would look like a real one.
    pub(crate) fn with_keys(line: &str) -> String {
        let nines = line.replace("‹9×30›", &"9".repeat(30));
        [19, 20, 30, 40].iter().fold(nines, |line, &n| {
            line.replace(&format!("‹a{n}›"), &"a".repeat(n))
        })
    }

    /// The rows of one kind that `oracle/pure.ts` recorded from the TypeScript: the kind, what went in, what came out.
    pub(crate) fn recorded(kind: &str) -> Vec<Vec<Value>> {
        let rows: Vec<Vec<Value>> = include_str!("../tests/fixtures/shared-lib_classroom-3.jsonl")
            .lines()
            .map(|line| serde_json::from_str(&with_keys(line)).unwrap())
            .filter(|row: &Vec<Value>| row[0] == kind)
            .collect();
        assert!(!rows.is_empty(), "{kind}");
        rows
    }

    #[test]
    fn a_script_is_drawn_as_in_the_typescript() {
        assert_eq!(read_texts().unwrap().sentences.len(), 40);
        for row in recorded("pick") {
            let mut seed = row[1].as_i64().unwrap();
            let random = || match seed {
                0 => 0.0,
                -1 => 1.0 - f64::EPSILON / 2.0,
                _ => {
                    seed = seed * 16807 % 2_147_483_647;
                    seed as f64 / 2_147_483_647.0
                }
            };
            let n = usize::try_from(row[2].as_u64().unwrap()).unwrap();
            assert_eq!(json!(pick_script(random, n)), row[3], "{row:?}");
        }
        assert_eq!(pick_script(|| 0.5, SCRIPT_LENGTH).len(), 6);
    }

    #[test]
    fn a_stored_script_is_read_or_refused_as_in_the_typescript() {
        for row in recorded("of") {
            let got = script_of(row[1].as_str().unwrap()).map(|sentences| {
                let place = |s: &str| SENTENCES.iter().position(|t| t == s).unwrap();
                sentences.into_iter().map(place).collect::<Vec<_>>()
            });
            assert_eq!(json!(got), row[2], "{row:?}");
            if let Some(places) = got {
                assert_eq!(script_key(&places), row[3], "{row:?}");
            }
        }
        assert_eq!(script_key(&[]), "");
    }

    #[test]
    fn words_are_cut_as_in_the_typescript() {
        for row in recorded("words") {
            assert_eq!(json!(words_of(row[1].as_str().unwrap())), row[2], "{row:?}");
        }
    }

    #[test]
    fn a_reading_is_measured_as_in_the_typescript() {
        for row in recorded("match") {
            let script: Vec<&str> = row[2]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap())
                .collect();
            let got = script_match(row[1].as_str().unwrap(), &script);
            assert_eq!(got, row[3].as_f64().unwrap(), "{row:?}");
        }
    }
}
