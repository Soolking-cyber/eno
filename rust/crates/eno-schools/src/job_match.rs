//! `src/lib/schools/job-match.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! A job is `{city, employer, sellerId}` as JSON (the employer is read only if it is a string); the maps are JSON objects
//! `sellerId -> schoolId` and `alias -> schoolId`.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::job_listing::job_provinces;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::logic::{is_generic_employer, norm_employer};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobPlace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
}

/// A listing whose city is Ho Chi Minh City, by the job importer's own place rule. Only the city is read.
#[must_use]
pub fn in_hcmc(place: &JobPlace) -> bool {
    job_provinces(&[place.city.as_deref()]).contains(&"Hồ Chí Minh")
}

/// A value of one of the maps; an empty id is no id.
fn id_of<'a>(map: &'a Value, key: &str) -> Option<&'a str> {
    map.get(key)
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

fn own_school<'a>(job: &Value, by_seller: &'a Value) -> Option<&'a str> {
    id_of(by_seller, job.get("sellerId").and_then(Value::as_str)?)
}

/// The school an HCMC job's employer name exactly matches, never a generic phrase.
fn named_school<'a>(
    job: &Value,
    by_alias: &'a Value,
    hcmc: &dyn Fn(&JobPlace) -> bool,
) -> Option<&'a str> {
    let city = job.get("city").and_then(Value::as_str).map(str::to_owned);
    if !hcmc(&JobPlace { city }) {
        return None;
    }
    let key = norm_employer(job.get("employer").and_then(Value::as_str));
    if key.is_empty() || is_generic_employer(&key) {
        return None;
    }
    id_of(by_alias, &key)
}

/// The school whose linked shop posted the job, wherever it is; otherwise the one its employer names, in HCMC only.
#[must_use]
pub fn job_school_id(job: &Value, by_seller: &Value, by_alias: &Value) -> Option<String> {
    job_school_id_with(job, by_seller, by_alias, &in_hcmc)
}

fn job_school_id_with(
    job: &Value,
    by_seller: &Value,
    by_alias: &Value,
    hcmc: &dyn Fn(&JobPlace) -> bool,
) -> Option<String> {
    own_school(job, by_seller)
        .or_else(|| named_school(job, by_alias, hcmc))
        .map(str::to_owned)
}

/// Every school whose page lists the job: its shop's and the named one, the shop's first, each once.
#[must_use]
pub fn job_school_ids(job: &Value, by_seller: &Value, by_alias: &Value) -> Vec<String> {
    job_school_ids_with(job, by_seller, by_alias, &in_hcmc)
}

fn job_school_ids_with(
    job: &Value,
    by_seller: &Value,
    by_alias: &Value,
    hcmc: &dyn Fn(&JobPlace) -> bool,
) -> Vec<String> {
    let own = own_school(job, by_seller);
    let named = named_school(job, by_alias, hcmc).filter(|named| Some(*named) != own);
    own.into_iter().chain(named).map(str::to_owned).collect()
}

#[cfg(test)]
#[path = "job_match_tests.rs"]
mod tests;
