//! The recordings of `oracle/pure.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

fn texts(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

fn item(key: usize, title: &str) -> DmItem {
    DmItem {
        key: key.to_string(),
        title: title.to_owned(),
        when: None,
        pay: None,
        asks: Vec::new(),
        source: "Posted on LinkedIn".to_owned(),
        link: Some(format!("https://www.facebook.com/groups/1/posts/{key}/")),
        apply: None,
    }
}

fn read_item(value: &Value) -> DmItem {
    let text = |name: &str| value[name].as_str().map(str::to_owned);
    DmItem {
        key: text("key").unwrap(),
        title: text("title").unwrap(),
        when: text("when"),
        pay: text("pay"),
        asks: texts(&value["asks"]),
        source: text("source").unwrap(),
        link: text("link"),
        apply: text("apply"),
    }
}

fn composed(name: Option<&str>, items: &[DmItem], kind: &Value, first: &Value) -> Value {
    let kind = [DmKind::Jobs, DmKind::Cover]
        .into_iter()
        .find(|known| known.as_str() == kind)
        .unwrap();
    let done = compose_dm(name, items, kind, first.as_bool().unwrap());
    let length = utf16_len(&done.text);
    let text = if length > 350 {
        let hash = Sha256::digest(done.text.as_bytes());
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        json!([length, hash])
    } else {
        json!(done.text)
    };
    json!([text, done.included, done.skipped])
}

fn answer(call: &str, a: &Value) -> Value {
    match call {
        "place" => json!(place_text(&texts(&a[0]))),
        "pay" => {
            let pay: Option<Pay> = serde_json::from_value(a[0].clone()).unwrap();
            json!(pay_text(pay.as_ref()))
        }
        "asks" => json!(asks_of(&serde_json::from_value(a[0].clone()).unwrap())),
        "title" => {
            let employment: Vec<Employment> =
                serde_json::from_value(a[0]["employment"].clone()).unwrap();
            let list = |name: &str| texts(&a[0][name]);
            json!(title_of(&TitleFacts {
                cover_request: a[0]["kind"] == "cover_request",
                employment: &employment,
                age_groups: &list("ageGroups"),
                subjects: &list("subjects"),
                places: &list("places"),
                languages: &list("languages"),
            }))
        }
        "source" => {
            let source = match a[0].as_str().unwrap() {
                "fb" => LineSource::Fb,
                "linkedin" => LineSource::Linkedin,
                "intake" => LineSource::Intake,
                _ => LineSource::Eno,
            };
            json!(source_line(source, a[1].as_str()))
        }
        "compose" => {
            let items: Vec<DmItem> = a[1].as_array().unwrap().iter().map(read_item).collect();
            composed(a[0].as_str(), &items, &a[2], &a[3])
        }
        "made" => {
            let n = usize::try_from(a[1].as_u64().unwrap()).unwrap();
            let items = if a[0] == "many" {
                (1000..1000 + n)
                    .map(|key| item(key, "Teaching job — Hanoi"))
                    .collect()
            } else {
                vec![
                    item(1000, &format!("😀{}", "x".repeat(n))),
                    item(1001, "Teaching job — Hanoi"),
                ]
            };
            composed(Some("A"), &items, &a[2], &a[3])
        }
        _ => panic!("{call}"),
    }
}

/// How many lines were compared.
fn replay(recorded: &str, wanted: impl Fn(&str) -> bool) -> usize {
    let mut compared = 0;
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let call = case[0].as_str().unwrap();
        if wanted(call) {
            assert_eq!(answer(call, &case[1]), case[2], "{line}");
            compared += 1;
        }
    }
    compared
}

const LINES: &str = include_str!("../tests/fixtures/shared-lib_teachers_job-dms-1-lines.jsonl");

#[test]
fn lines_as_the_typescript() {
    assert!(replay(LINES, |call| call != "pay") > 300);
}

#[test]
fn pay_as_the_typescript() {
    assert!(replay(LINES, |call| call == "pay") > 60);
}

#[test]
fn a_web_address_in_how_to_apply_is_read_as_the_link_is() {
    let job = |(key, apply): (&str, &str)| DmItem {
        key: key.to_owned(),
        link: None,
        apply: Some(apply.to_owned()),
        ..item(0, "Teaching job — Hanoi")
    };
    let items = [
        ("scheme", "Apply at https://example.com/immigration-jobs/12"),
        ("bare", "Form: example.com/giay-phep/apply."),
        ("host", "See www.tamtru-example.com"),
        ("capitals", "See WWW.TamTru-Example.COM"),
        ("clean", "Apply at https://example.com/jobs/12"),
        ("email", "Send your CV to hr@residence-school.example"),
        (
            "words",
            "Ask at the desk of Riverside Residence, District 7.",
        ),
    ]
    .map(job);
    let done = compose_dm(Some("Sam"), &items, DmKind::Jobs, false);
    assert_eq!(done.skipped, ["scheme", "bare", "host", "capitals"]);
    assert_eq!(done.included, ["clean", "email", "words"]);
}

#[test]
fn messages_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib_teachers_job-dms-1-compose.jsonl");
    assert!(replay(recorded, |_| true) > 100);
}

/// `JOB_DMS_1_FULL`: the folder with the unpacked files of `oracle/full`.
#[test]
#[ignore = "needs the full recording"]
fn the_full_recording() {
    let folder = std::env::var("JOB_DMS_1_FULL").unwrap();
    for name in ["lines", "compose"] {
        let path = format!("{folder}/shared-lib_teachers_job-dms-1-{name}.jsonl");
        let compared = replay(&std::fs::read_to_string(path).unwrap(), |_| true);
        println!("{name}: {compared}");
    }
}
