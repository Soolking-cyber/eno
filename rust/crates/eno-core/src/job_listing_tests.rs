//! Recorded from `job-listing.ts` by `w/shared-lib-24/oracle/text.ts`: every string of its tests, and seeded mixtures.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Instant;

use serde_json::{Value, json};

use super::*;

type Fields = Vec<(String, Option<String>, Option<String>, Option<String>)>;
type Problem = Option<(PublishBlockCode, String, String)>;

fn problems(recorded: &str) {
    for line in recorded.lines() {
        let (fields, expected): (Fields, Problem) = serde_json::from_str(line).unwrap();
        let fields: Vec<_> = fields
            .iter()
            .map(|(field, text, kind, key)| JobTextField {
                field: field.into(),
                text: text.as_deref().map(Cow::from),
                kind: match kind.as_deref() {
                    Some("rich") => FieldKind::Rich,
                    _ => FieldKind::Line,
                },
                key: key.as_deref(),
            })
            .collect();
        let got = job_text_problem(&fields).map(|p| (p.code, p.field, p.snippet));
        assert_eq!(got, expected, "{line}");
    }
}

fn words(recorded: &str) {
    for line in recorded.lines() {
        let (text, visa, deny, places): (String, bool, Option<JobDeny>, Vec<String>) =
            serde_json::from_str(line).unwrap();
        assert_eq!(has_visa_word(&text), visa, "{line}");
        assert_eq!(job_deny_reason(Some(&text)), deny, "{line}");
        assert_eq!(job_provinces(&[Some(&text)]), places, "{line}");
    }
}

#[test]
fn a_hiring_posts_text_is_judged_as_in_typescript() {
    problems(include_str!(
        "../tests/fixtures/shared-lib-24-problems-1.jsonl"
    ));
    problems(include_str!(
        "../tests/fixtures/shared-lib-24-problems-2.jsonl"
    ));
    problems(include_str!(
        "../tests/fixtures/shared-lib-24-problems-3.jsonl"
    ));
}

#[test]
fn words_and_places_are_read_as_in_typescript() {
    words(include_str!("../tests/fixtures/shared-lib-24-words.jsonl"));
}

/// `SHARED_LIB_24_FULL` is the folder with the unpacked recordings.
#[test]
#[ignore = "needs the full recording"]
fn the_full_recording() {
    let folder = std::env::var("SHARED_LIB_24_FULL").unwrap();
    let read = |name: &str| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap();
    problems(&read("problems"));
    words(&read("words"));
}

#[test]
fn places_of_several_texts_expiry_and_hiring() {
    let recorded = include_str!("../tests/fixtures/shared-lib-24-small.jsonl");
    for line in recorded.lines() {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let text = |i: usize| case[i].as_str();
        let got = match text(0).unwrap() {
            "provinces" => {
                let texts = case[1].as_array().unwrap().iter().map(Value::as_str);
                json!(job_provinces(&texts.collect::<Vec<_>>()))
            }
            "expired" => json!(is_expired_job(text(1), case[2].as_i64().unwrap())),
            _ => json!(is_hiring_post(text(1), text(2))),
        };
        assert_eq!(&got, case.last().unwrap(), "{line}");
    }
}

#[test]
fn the_file_holds_every_board_and_refusal() {
    assert!(load().is_ok(), "{:?}", load().err());
    assert_eq!(job_boards().len(), 25);
    assert_eq!(
        job_boards()[21].seller_id,
        "linkedin-com-import-seller-0001"
    );
    for why in [JobDeny::Discriminatory, JobDeny::AdultVenue, JobDeny::Fee] {
        assert!(job_text_refusal(why.code()).is_some());
    }
    assert!(job_text_refusal(PublishBlockCode::JobResidenceWording).is_some());
    assert!(job_text_refusal(PublishBlockCode::PriceRequired).is_none());
    let problem = JobTextProblem {
        code: PublishBlockCode::JobCandidateFee,
        field: "description".to_owned(),
        snippet: "training fee: 5".to_owned(),
    };
    assert_eq!(job_text_detail(&problem), "description:training fee: 5");
    assert_eq!(job_deny_reason(None), None);
    assert_eq!(job_deny_reason(Some("")), None);
}

/// The longest description a listing may have, made to backtrack. `oracle/hostile.ts` times the same texts in Bun.
#[test]
fn a_hostile_description_is_judged_in_time() {
    for piece in [
        "no fee or a a a a ",
        "khong phi hay phi hoac ",
        "no training registration application ",
        "không thu phí đào tạo ",
        "đăng ký tạm trú ",
        "no a the or nor ",
        "- - 1. a) ",
        "khong mien phi ",
        "tạm.",
        "aB",
        "a.",
        "n't ",
        " -",
        "#a",
        "đặt cọc: ",
        "phi dao tao: khong ",
        "deposit of a ",
        "trung tâm sẽ không phí ",
    ] {
        let text: String = piece.chars().cycle().take(5_000).collect();
        let began = Instant::now();
        let field = JobTextField {
            field: "description".into(),
            text: Some(text.into()),
            kind: FieldKind::Rich,
            key: None,
        };
        let problem = job_text_problem(&[field]);
        let took = began.elapsed();
        println!("{piece:?} {took:?} {:?}", problem.map(|p| p.code));
        assert!(took.as_secs() < 20, "{piece:?} {took:?}");
    }
}
