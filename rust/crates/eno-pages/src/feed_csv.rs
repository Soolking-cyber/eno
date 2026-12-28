//! `src/lib/feed-csv.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. A cell of the two Meta catalogues.
#![warn(clippy::all, clippy::todo)]

use std::borrow::Cow;

use js_compat::text::is_space;

/// Line ends become spaces, the ends are trimmed, a formula is disarmed with `'`, and a cell with `"`, `,` or `;` is quoted.
#[must_use]
pub fn escape_csv(val: &str) -> String {
    // `\r\n` first: it is one space, not two.
    let flat = if val.contains(['\r', '\n']) {
        val.replace("\r\n", " ").replace(['\r', '\n'], " ").into()
    } else {
        Cow::Borrowed(val)
    };
    let trimmed = flat.trim_matches(is_space);
    let mut clean = String::with_capacity(trimmed.len() + 1);
    if trimmed.starts_with(['=', '+', '-', '@']) {
        clean.push('\'');
    }
    clean.push_str(trimmed);
    if clean.contains(['"', ',', ';']) {
        format!("\"{}\"", clean.replace('"', "\"\""))
    } else {
        clean
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// What the TypeScript `escapeCsv` answered (`w/area-feeds-1/oracle/x.ts`).
    #[test]
    fn the_cells_of_typescript() {
        // The fixture, or the full recording when `FEEDS_FULL` names the directory it was unpacked into.
        let cases = match std::env::var("FEEDS_FULL") {
            Ok(dir) => std::fs::read_to_string(format!("{dir}/csv.jsonl")).unwrap(),
            Err(_) => include_str!("../tests/fixtures/area-feeds-1-csv.jsonl").to_owned(),
        };
        let mut count = 0;
        for line in cases.lines() {
            let (input, want): (String, String) = serde_json::from_str(line).unwrap();
            assert_eq!(escape_csv(&input), want, "{input:?}");
            count += 1;
        }
        println!("csv cases: {count}");
        assert!(count > 300, "{count}");
    }
}
