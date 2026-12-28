//! `src/lib/import-photo-mark.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.
//!
//! Only the cover rule is ported. The rest of the file (`whiteTopHat`, `markTemplate`, `markScore`, `markWindowOf`,
//! `markTemplateFromUrls`, `fetchStoredImage`, `markSeedUrls`) has no server caller and stays TypeScript with the importers.

/// sharp's `limitInputPixels` for every decode of an imported photo.
pub const PHOTO_INPUT_PIXELS: i64 = 50_000_000;
/// Only the poster's first photos may become the cover.
pub const COVER_CANDIDATES: usize = 3;
/// Below this the cover's mark is not worth acting on.
pub const MARK_VISIBLE: f64 = 1.5;
/// The pick must show the mark at least this much less than the cover it replaces.
pub const MARK_MIN_GAIN: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverMove {
    pub from: usize,
    pub was: f64,
    pub now: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoverPick {
    pub keep: Vec<usize>,
    pub moved: Option<CoverMove>,
    pub why: &'static str,
}

/// `coverByMark`. `keep` holds photo indices in the source's order; `scores[i]` is photo `i`'s mark score, `None`
/// (or an index past the end) where the TypeScript has `null` or `undefined`.
pub fn cover_by_mark(keep: &[usize], scores: &[Option<f64>]) -> CoverPick {
    let same = |why| CoverPick {
        keep: keep.to_vec(),
        moved: None,
        why,
    };
    let score = |i: usize| scores.get(i).copied().flatten().filter(|s| s.is_finite());
    let (cover, rest) = match keep.split_first() {
        Some((&cover, rest)) if !rest.is_empty() => (cover, rest),
        _ => return same("one photo"),
    };
    let Some(was) = score(cover) else {
        return same("cover not scored");
    };
    if was < MARK_VISIBLE {
        return same("mark not visible on the cover");
    }
    let (mut best, mut now) = (cover, was);
    for &i in rest.iter().take(COVER_CANDIDATES - 1) {
        if let Some(s) = score(i).filter(|&s| s < now) {
            (best, now) = (i, s);
        }
    }
    if best == cover || now > was * (1.0 - MARK_MIN_GAIN) {
        // The 3 is `COVER_CANDIDATES`.
        return same("no clearly cleaner photo among the first 3");
    }
    let others = keep.iter().copied().filter(|&i| i != best);
    CoverPick {
        keep: std::iter::once(best).chain(others).collect(),
        moved: Some(CoverMove {
            from: best,
            was,
            now,
        }),
        why: "moved",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Recorded by `w/shared-lib-22/oracle/pure.ts`.
    #[test]
    fn cover_rule_answers_as_the_type_script() {
        let cases = include_str!("../tests/fixtures/cover-by-mark.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let Ok((keep, scores, want)) =
                serde_json::from_str::<(Vec<usize>, Vec<Option<f64>>, Value)>(line)
            else {
                unreachable!("bad case: {line}")
            };
            let got = cover_by_mark(&keep, &scores);
            let moved = got
                .moved
                .map(|m| json!({"from": m.from, "was": m.was, "now": m.now}));
            let got = json!({"keep": got.keep, "moved": moved, "why": got.why});
            // Numbers are compared as numbers: the recording writes `3`, Rust writes `3.0`.
            assert_eq!(floats(got), floats(want), "{line}");
            n += 1;
        }
        assert!(n > 300);
    }

    fn floats(v: Value) -> Value {
        match v {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(a) => a.into_iter().map(floats).collect(),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, floats(v))).collect()),
            other => other,
        }
    }
}
