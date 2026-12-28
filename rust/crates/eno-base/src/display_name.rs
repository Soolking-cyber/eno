//! `src/lib/display-name.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! A name that Google or Apple sent, made safe to start a profile with: no control characters, nothing that reverses the text around it
//! or makes two names look alike, one line, at most 80 UTF-16 units.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{is_space, nfc, trim};

use crate::feed_text::cut_text;

/// `DISPLAY_NAME_MAX`, the only length a caller uses.
pub const DISPLAY_NAME_MAX: f64 = 80.0;

/// The zero-width characters and the marks that set the direction of a text.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
    )
}

/// `cleanDisplayName`; `None` stands for a value that is no text. Empty when nothing is left: the caller then has a name of its own.
#[must_use]
pub fn clean_display_name(raw: Option<&str>) -> String {
    clean(raw.unwrap_or_default(), DISPLAY_NAME_MAX)
}

fn clean(raw: &str, max: f64) -> String {
    let mut name = String::new();
    let mut gap = false;
    for c in nfc(raw).chars() {
        // Before the control characters go: "John\nDoe" stays two words.
        if matches!(c, '\t'..='\r' | '\u{85}') || (is_space(c) && !is_invisible(c)) {
            gap = true;
        } else if !c.is_control() && !is_invisible(c) {
            if gap {
                name.push(' ');
            }
            gap = false;
            name.push(c);
        }
    }
    trim(&cut_text(trim(&name), max)).to_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn answers_as_the_typescript_does() {
        let full = std::env::var("ENO_LIB9_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/display-name.jsonl")).unwrap());
        let lines = full.as_deref().unwrap_or(include_str!(
            "../tests/fixtures/shared-lib-9-display-name.jsonl"
        ));
        let mut count = 0;
        for line in lines.lines() {
            let (raw, max, want): (Option<String>, Option<f64>, String) =
                serde_json::from_str(line).unwrap();
            let got = match max {
                Some(max) => clean(raw.as_deref().unwrap(), max),
                None => clean_display_name(raw.as_deref()),
            };
            assert_eq!(got, want, "{line}");
            count += 1;
        }
        assert!(count > 400, "{count}");
    }
}
