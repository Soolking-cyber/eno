//! `src/lib/tripping-words.ts`; unit `shared:lib#60`, note `shared-lib-60.md`.
//! The words that trip a text rule, cut from the text exactly as typed.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::is_space;

/// The longest snippet a refusal carries, in code points (a longer word run is cut, with "…").
pub const SNIPPET_MAX: usize = 80;

const EDGE: [char; 7] = ['.', ',', ';', ':', '!', '?', '…'];
const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('“', '”'), ('«', '»')];

/// The fewest whole words around the first hit joined to the fewest around the last. Empty for a text without a word, where
/// TypeScript throws; callers only ask after `trips(piece)` is true.
pub fn tripping_words(piece: &str, trips: impl Fn(&str) -> bool) -> String {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (at, c) in piece.char_indices() {
        match (is_space(c), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                words.push((from, at));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        words.push((from, piece.len()));
    }
    if words.is_empty() {
        return String::new();
    }
    // Words `a..b`, with what stands between them.
    let span = |a: usize, b: usize| -> &str {
        match (
            words.get(a),
            b.checked_sub(1).and_then(|last| words.get(last)),
        ) {
            (Some(first), Some(last)) => piece.get(first.0..last.1).unwrap_or_default(),
            _ => "",
        }
    };
    let narrow = |back_first: bool| -> (usize, usize) {
        let (mut a, mut b) = (0, words.len());
        for back in [back_first, !back_first] {
            let (mut lo, mut hi) = (a, b);
            while hi.saturating_sub(lo) > 1 {
                let mid = (lo + hi) >> 1;
                // The last end that still trips (back), or the last start that still trips (front).
                let cut = if back { span(a, mid) } else { span(mid, b) };
                if trips(cut) == back {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            if back {
                b = hi;
            } else {
                a = lo;
            }
        }
        (a, b)
    };
    let (first, last) = (narrow(true), narrow(false));
    // Edge punctuation and an unpaired bracket or quote off a cut, only while what is left still trips.
    let tidy = |cut: &str| -> String {
        let mut trimmed = cut.trim_matches(EDGE);
        for (open, close) in PAIRS {
            if let Some(rest) = trimmed.strip_prefix(open)
                && !trimmed.contains(close)
            {
                trimmed = rest;
            }
            if let Some(rest) = trimmed.strip_suffix(close)
                && !trimmed.contains(open)
            {
                trimmed = rest;
            }
        }
        if !trimmed.is_empty() && trimmed != cut && trips(trimmed) {
            trimmed.to_owned()
        } else {
            cut.to_owned()
        }
    };
    let mut out = tidy(span(first.0.min(last.0), first.1.max(last.1)));
    if out.chars().count() > SNIPPET_MAX {
        out = tidy(span(first.0, first.1));
    }
    if out.chars().count() > SNIPPET_MAX {
        let mut cut: String = out.chars().take(SNIPPET_MAX - 1).collect();
        cut.push('…');
        return cut;
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Each line: the text, the words of which any one trips (`all`: every one is needed), and what TypeScript answered.
    #[test]
    fn answers_as_typescript() {
        let recorded = include_str!("../tests/fixtures/tripping_words.jsonl");
        let mut cases = 0;
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let words: Vec<&str> = case["w"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w.as_str().unwrap())
                .collect();
            let all = case["all"].as_bool().unwrap();
            let trips = |s: &str| {
                if all {
                    words.iter().all(|w| s.contains(w))
                } else {
                    words.iter().any(|w| s.contains(w))
                }
            };
            let piece = case["p"].as_str().unwrap();
            assert_eq!(
                tripping_words(piece, trips),
                case["o"].as_str().unwrap(),
                "{piece:?} {words:?} {all}"
            );
            cases += 1;
        }
        assert!(cases > 250, "{cases}");
    }
}
