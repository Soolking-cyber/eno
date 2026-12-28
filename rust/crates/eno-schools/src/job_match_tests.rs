//! `job-match.ts` against TypeScript's answers. The place rule is another unit's: its answers are recorded with the cases.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use serde_json::json;

use super::*;
use crate::testkit::{Differences, cases, fixtures};

#[test]
fn jobs_as_typescript() {
    let places: HashMap<Option<String>, bool> = cases(&fixtures!("hcmc"))
        .into_iter()
        .map(|c| (c[1].as_str().map(str::to_owned), c[2].as_bool().unwrap()))
        .collect();
    let hcmc = |place: &JobPlace| places[&place.city];
    let mut d = Differences::default();
    for case in cases(&fixtures!("jobs")) {
        let (job, by_seller, by_alias) = (&case[1][0], &case[1][1], &case[1][2]);
        let got = json!([
            job_school_id_with(job, by_seller, by_alias, &hcmc),
            job_school_ids_with(job, by_seller, by_alias, &hcmc)
        ]);
        d.check(&case[1], &got, &case[2]);
    }
    d.done();
}

#[test]
fn hcmc_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("hcmc")) {
        let city = case[1].as_str().map(str::to_owned);
        d.check(&case[1], &json!(in_hcmc(&JobPlace { city })), &case[2]);
    }
    d.done();
}
