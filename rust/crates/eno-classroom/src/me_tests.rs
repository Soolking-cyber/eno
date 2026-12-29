//! `me.rs` against what `oracle/db.ts` recorded. See `report_tests.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::report::tests::{Bench, sent, time};

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_home_is_as_in_typescript() {
    let sample = concat!(
        include_str!("../tests/fixtures/area-classroom-3-me.jsonl"),
        include_str!("../tests/fixtures/area-classroom-3-me-one.jsonl")
    );
    let (mut bench, cases) = Bench::new("me", sample).await;
    assert!(cases.len() > 5);
    for case in cases {
        bench.fill(&case).await;
        let account = Uuid::parse_str(case["account"].as_str().unwrap()).unwrap();
        let ours = classroom_me(&bench.cx, account, time(&case["now"])).await;
        // Letter by letter: the order of the keys too.
        let ours = sent(&ours.unwrap());
        assert_eq!(ours, sent(&case["me"]), "{}", case["rows"]);
    }
}
