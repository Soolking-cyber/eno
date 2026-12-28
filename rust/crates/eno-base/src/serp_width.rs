//! `src/lib/serp-width.ts`; unit `shared:lib#51`, note `shared-lib-51.md`.
//!
//! How wide a title or description is in a search result, in pixels, the way Seobility measures it: Arial's advance widths in 1/1000 em.
//! A letter with marks measures as its base letter.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{nfc, nfd};

/// Seobility's 580 and 1,000 less a margin for the table's error.
pub const TITLE_MAX_PX: f64 = 570.0;
pub const DESCRIPTION_MAX_PX: f64 = 980.0;

/// U+0020 to U+007E.
const ASCII: [u32; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn units(c: char, wide: u32) -> u32 {
    let own = u32::from(c)
        .checked_sub(32)
        .and_then(|at| ASCII.get(usize::try_from(at).ok()?));
    if let Some(own) = own {
        return *own;
    }
    match c {
        // Nothing of their own: a mark NFC could not fold, a variation selector, a zero-width space or joiner.
        '\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}' | '\u{200b}'..='\u{200d}' => 0,
        '—' | '…' => 1000,
        '·' | '“' | '”' | '²' => 333,
        '₫' => 513,
        'Đ' => 722,
        '’' | '‘' => 222,
        '•' => 350,
        '×' => 584,
        '°' => 400,
        '№' => 1073,
        '\u{a0}' => 278,
        // Emoji and pictographs.
        '\u{1f000}'.. | '\u{2600}'..='\u{27ff}' => 1000,
        '\u{2e80}'.. => wide,
        // Arial's digit, also for `đ`, `–` and `€`.
        _ => 556,
    }
}

/// `wide` is the width of a Chinese, Japanese or Korean character: 750 in a title, 1000 in a description.
#[must_use]
pub fn serp_width(text: &str, size_px: u32, wide: u32) -> f64 {
    let mut sum = 0.0;
    // Character by character: NFD of the whole text would split a Hangul syllable into letters.
    for c in nfc(text).chars() {
        let base = if c.is_ascii() {
            c
        } else {
            let first = nfd(c.encode_utf8(&mut [0; 4])).chars().next();
            first.filter(|b| u32::from(*b) < 0x250).unwrap_or(c)
        };
        sum += f64::from(units(base, wide));
    }
    sum * f64::from(size_px) / 1000.0
}

#[must_use]
pub fn title_px(s: &str) -> f64 {
    serp_width(s, 20, 750)
}

#[must_use]
pub fn description_px(s: &str) -> f64 {
    serp_width(s, 14, 1000)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    /// Written by `oracle/pure.ts`.
    #[derive(Deserialize)]
    struct Fixture {
        /// Runs of characters of the same width: the first, and the width with `wide` 750 and 1000.
        runs: Vec<(u32, f64, f64)>,
        texts: Vec<(String, f64, f64)>,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-51-serp.json")).unwrap()
    }

    /// Every character of today's Unicode, and a sample of the empty rest.
    #[test]
    fn characters_as_in_typescript() {
        let mut runs = fixture().runs.into_iter().peekable();
        let mut now = (0.0, 0.0);
        for at in (0..0x3_4000).chain((0x3_4000..=0x0010_ffff).step_by(251)) {
            while let Some((_, title, description)) = runs.next_if(|run| run.0 <= at) {
                now = (title, description);
            }
            // Half a surrogate pair is no `char`.
            let Some(c) = char::from_u32(at) else {
                continue;
            };
            let c = c.to_string();
            let got = (serp_width(&c, 1000, 750), serp_width(&c, 1000, 1000));
            assert_eq!(got, now, "U+{at:04X}");
        }
        assert_eq!(runs.next(), None);
    }

    #[test]
    fn texts_as_in_typescript() {
        for (text, title, description) in fixture().texts {
            assert_eq!(title_px(&text), title, "{text:?}");
            assert_eq!(description_px(&text), description, "{text:?}");
        }
    }
}
