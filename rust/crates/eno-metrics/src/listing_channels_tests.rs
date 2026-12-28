//! Expected values from TypeScript (`fleet` oracle `pure.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use serde::Deserialize;

use super::*;
use crate::listing_channels_export::{build_body, decode_cursor, encode_cursor, parse_query};

const CHANNELS: &str = include_str!("../tests/fixtures/area-reach-1-channels.jsonl");
const CURSOR: &str = include_str!("../tests/fixtures/area-reach-1-cursor.jsonl");
const QUERY: &str = include_str!("../tests/fixtures/area-reach-1-query.jsonl");
const PAGES: &str = include_str!("../tests/fixtures/area-reach-1-pages.jsonl");
const ORIGIN: &str = "https://eno.vn";

#[derive(Deserialize)]
struct Case {
    row: ChannelRow,
    facts: Facts,
    out: String,
    rev: String,
}

#[test]
fn channels_as_in_typescript() {
    assert!(CHANNELS.lines().count() > 40);
    for line in CHANNELS.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let got = channels_from(&case.row, ORIGIN, case.facts);
        assert_eq!(
            js_compat::json::stringify(&got).unwrap(),
            case.out,
            "{line}"
        );
        assert_eq!(revision_of(&case.row), case.rev, "{line}");
    }
}

/// The same with the product markup and the feed rules of the other modules.
#[test]
fn channels_with_the_other_modules() {
    for line in CHANNELS.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let got = listing_channels(&case.row, ORIGIN, 1_798_272_000_000);
        assert_eq!(
            js_compat::json::stringify(&got).unwrap(),
            case.out,
            "{line}"
        );
    }
}

#[test]
fn cursor_as_in_typescript() {
    #[derive(Deserialize)]
    struct Cursor {
        raw: Option<String>,
        out: serde_json::Value,
        enc: Option<String>,
    }
    for line in CURSOR.lines() {
        let case: Cursor = serde_json::from_str(line).unwrap();
        let got = decode_cursor(case.raw.as_deref());
        if case.out == "bad" {
            assert!(got.is_err(), "{line}");
            continue;
        }
        let expected = case.out.as_object().map(|o| {
            (
                o["t"].as_f64().unwrap(),
                o["id"].as_str().unwrap().to_owned(),
            )
        });
        assert_eq!(got.unwrap(), expected, "{line}");
        if let (Some(enc), Some((t, id))) = (case.enc, expected) {
            assert_eq!(encode_cursor(t as i64, &id), enc, "{line}");
        }
    }
}

#[test]
fn query_as_in_typescript() {
    #[derive(Deserialize)]
    struct Query {
        limit: Option<String>,
        cursor: Option<String>,
        since: Option<String>,
        out: serde_json::Value,
    }
    let mut refused_here_alone = Vec::new();
    for line in QUERY.lines() {
        let case: Query = serde_json::from_str(line).unwrap();
        let got = parse_query(
            case.limit.as_deref(),
            case.cursor.as_deref(),
            case.since.as_deref(),
        );
        match (got, case.out.as_str()) {
            (Err(code), Some(expected)) => assert_eq!(code, expected, "{line}"),
            (Ok(got), None) => {
                assert_eq!(
                    got.limit as u64,
                    case.out["limit"].as_u64().unwrap(),
                    "{line}"
                );
                assert_eq!(got.since, case.out["since"].as_f64(), "{line}");
            }
            (Err("bad_since"), None) => refused_here_alone.push(case.since.unwrap()),
            (got, _) => panic!("{line}: {got:?}"),
        }
    }
    // Forms `Date.parse` only guesses at.
    assert_eq!(refused_here_alone, Vec::<String>::new());
}

#[test]
fn pages_as_in_typescript() {
    #[derive(Deserialize)]
    struct Page {
        rows: Vec<ChannelRow>,
        limit: usize,
        out: String,
    }
    for line in PAGES.lines() {
        let case: Page = serde_json::from_str(line).unwrap();
        let got = build_body(&case.rows, case.limit, 1_796_871_600_123, |row| {
            channels_from(row, ORIGIN, Facts::default())
        });
        assert_eq!(
            js_compat::json::stringify(&got).unwrap(),
            case.out,
            "{line}"
        );
    }
}
