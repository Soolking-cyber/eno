#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

/// What `oracle/pure.ts` recorded from `shared.ts`.
const RECORDED: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-shared.jsonl");

fn report(value: &Value) -> Value {
    let Some(report) = parse_worker_report(value) else {
        return Value::Null;
    };
    let plain = |kind: &str, job: String, lease: String| json!({ "kind": kind, "jobId": job, "leaseId": lease });
    match report {
        WorkerReport::Items {
            job_id,
            lease_id,
            items,
        } => json!({ "kind": "items", "jobId": job_id, "leaseId": lease_id, "items": items }),
        WorkerReport::Finished { job_id, lease_id } => plain("finished", job_id, lease_id),
        WorkerReport::NotFound { job_id, lease_id } => plain("not_found", job_id, lease_id),
        WorkerReport::Unavailable { job_id, lease_id } => plain("unavailable", job_id, lease_id),
        WorkerReport::Error { job_id, lease_id } => plain("error", job_id, lease_id),
    }
}

#[test]
fn answers_as_the_typescript() {
    let mut seen = 0;
    let mut wrong = Vec::new();
    for line in RECORDED.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let a = &case["a"];
        let got = match case["f"].as_str().unwrap() {
            "url" => json!(is_facebook_photo_url(a[0].as_str().unwrap())),
            "price" => {
                let (amount, currency) = (a[0].as_str(), a[1].as_str());
                let units = [
                    None,
                    Some("as_is"),
                    Some("thousand"),
                    Some("million"),
                    Some("unknown"),
                    Some("junk"),
                ];
                let mut out = vec![json!(vnd_from_facebook(amount, currency))];
                out.extend(units.map(|u| json!(price_from_unit(amount, currency, u))));
                Value::from(out)
            }
            "change" => {
                let price = price_after_facebook_change(
                    a[0].as_f64(),
                    (a[1].as_str(), a[2].as_str()),
                    (a[3].as_str(), a[4].as_str()),
                );
                json!(price.map(|p| p as i64))
            }
            "report" => report(&a[0]),
            other => panic!("{other}"),
        };
        seen += 1;
        if got != case["out"] {
            wrong.push(format!("{line} -> {got}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {seen}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
    assert!(seen > 300);
}
