//! `import-entries.ts` against TypeScript's answers. The banned words and the phone rule are other units': what they
//! answered is recorded with each case.

#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;
use crate::testkit::{Differences, cases, fixtures};

#[test]
fn entries_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("clean-0", "clean-1", "clean-2")) {
        let has = |list: &Value, text: &str| {
            list.as_array()
                .unwrap()
                .iter()
                // A cut in the middle of a character is U+FFFD in the recording.
                .any(|one| one.as_str() == Some(text))
        };
        let got = clean_with(
            &case[1][0],
            &Rules {
                banned: &|text| has(&case[1][1], text),
                phone: &|text| has(&case[1][2], text),
            },
        );
        let want: Value = serde_json::from_str(case[2].as_str().unwrap()).unwrap();
        // The order of the keys too.
        d.check(&case[1], &json!(got.to_string()), &json!(want.to_string()));
    }
    d.done();
}

#[test]
fn files_as_typescript() {
    let plain = |e: &Value| {
        clean_with(
            e,
            &Rules {
                banned: &|_| false,
                phone: &|_| false,
            },
        )
    };
    let mut d = Differences::default();
    for case in cases(&fixtures!("files")) {
        let got = match read_entries_with(&case[1], &plain) {
            Ok(entries) => json!(entries),
            Err(error) => json!({ "error": error }),
        };
        let want: Value = serde_json::from_str(case[2].as_str().unwrap()).unwrap();
        d.check(&case[1], &got, &want);
    }
    d.done();
}
