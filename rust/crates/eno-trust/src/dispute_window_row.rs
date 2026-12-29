//! `src/lib/dispute-window-row.ts`; unit `area:admin-moderate#1`, note `area-admin-moderate-1.md`.
//!
//! The row of a case that says until when both sides may send evidence. It is stored in English with the moment as ISO text: the team reads
//! it as it is, and the parties' page, which is Next's, reads the moment out of it and says it in their language and time.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;

/// ⛔ The page looks for exactly these words, also in rows that are stored already.
#[must_use]
pub fn window_extended_body(until: DbTime) -> String {
    format!("Evidence window extended until {until}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `oracle/window.ts`
    #[test]
    fn the_words_of_typescript() {
        for line in include_str!("../tests/fixtures/area-admin-moderate-1-window.jsonl").lines() {
            let (at, body): (i64, String) = serde_json::from_str(line).unwrap();
            assert_eq!(window_extended_body(DbTime::from_millis(at).unwrap()), body);
        }
    }
}
