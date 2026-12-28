//! The form as Bun reads it (`oracle/forms.ts`), and the numbers of the cap. The route itself is in `disputes_tests.rs`.
#![allow(clippy::unwrap_used)]

use super::*;

/// `DISPUTES_FORMS=<file>`: the whole recording too. A character of a body is one byte.
#[test]
fn a_form_is_read_as_bun_reads_it() {
    let mut lines = include_str!("../../tests/fixtures/disputes-forms.jsonl").to_owned();
    if let Ok(file) = std::env::var("DISPUTES_FORMS") {
        lines += &std::fs::read_to_string(file).unwrap();
    }
    let (mut found, mut count) = (0, 0);
    for line in lines.lines() {
        let (kind, body, expected): (String, String, Option<Vec<(String, usize)>>) =
            serde_json::from_str(line).unwrap();
        let headers = HeaderMap::from_iter([(header::CONTENT_TYPE, kind.parse().unwrap())]);
        let body: Vec<u8> = body.chars().map(|c| u8::try_from(c).unwrap()).collect();
        let shown = |file: File| {
            let kind = Some(file.kind).filter(|kind| img_allowed(kind));
            (kind.unwrap_or_default(), file.bytes.len())
        };
        let ours = files(&headers, &body.into());
        let ours: Option<Vec<_>> = ours.map(|files| files.into_iter().map(shown).collect());
        assert_eq!(ours, expected, "{line}");
        found += expected.map_or(0, |files| files.len());
        count += 1;
    }
    assert!(count > 150 && found > 50, "{count} {found}");
}

#[test]
fn eighteen_places_for_a_party() {
    for (want, total, allowed) in [
        (6, 6, 6),
        (6, 18, 6),
        (6, 21, 3),
        (2, 19, 1),
        (6, 24, 0),
        (1, 41, 0),
        (6, i64::MAX, 0),
        (6, -3, 6),
    ] {
        assert_eq!(fit(want, total), allowed, "{want} of {total}");
    }
    assert_eq!((MOST, MAX_BODY), (18, 76_546_048));
    assert_eq!(COUNTED_FOR.as_secs(), 691_200);
}
