//! `award-rank.ts` against TypeScript's answers.

#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;
use crate::testkit::{Differences, cases, fixtures, int, str_of};

#[test]
fn awards_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("awards")) {
        let i = &case[1];
        let got = match str_of(&case[0]) {
            "window" => {
                let year = i32::try_from(int(i)).unwrap();
                json!(award_window_millis(year).map(|(start, end)| [start, end]))
            }
            "year" => json!(current_award_year(DbTime::from_millis(int(i)).unwrap())),
            "rank" => {
                let tallies = i.as_array().unwrap().iter().map(|t: &Value| Tally {
                    school_id: str_of(&t[0]).to_owned(),
                    name: str_of(&t[1]).to_owned(),
                    up: int(&t[2]),
                    down: int(&t[3]),
                    reviews: int(&t[4]),
                });
                let ranked = rank_category(tallies.collect());
                json!([
                    ranked
                        .iter()
                        .map(|s| json!([s.tally.school_id, s.voters, s.score]))
                        .collect::<Vec<_>>(),
                    places_of(&ranked)
                        .into_iter()
                        .map(|(rank, s)| json!([s.tally.school_id, rank]))
                        .collect::<Vec<_>>()
                ])
            }
            other => panic!("{other}"),
        };
        d.check(&case, &got, &case[2]);
    }
    assert_eq!(award_window(i32::MAX), None);
    d.done();
}
