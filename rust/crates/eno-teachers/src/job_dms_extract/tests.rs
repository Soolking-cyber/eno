//! `tests/fixtures/job-dms-extract*.jsonl`: posts, titles and what the TypeScript answered, recorded by a program: made ones that together
//! touch every regex and every kind of answer, and all that `extract.test.ts` asks.

#![allow(clippy::unwrap_used)]

use serde::Deserialize;
use serde_json::{Value, json};

use super::pattern::units;
use super::*;

/// text, title, listing, fieldsOnly, the time of the post, isVisaWorded, readPost without its ordinary answers, readSchedule,
/// demographicMention, denyReason, vietnameseWithoutForeignerCue, languageNames of a short text.
#[derive(Deserialize)]
struct Case(
    String,
    Option<String>,
    bool,
    bool,
    i64,
    bool,
    Value,
    Value,
    Value,
    Value,
    bool,
    Option<Value>,
);

/// Without the version, nulls, `false`, `none` and empty lists.
fn lean(value: Value) -> Value {
    let Value::Object(map) = value else {
        return value;
    };
    let ordinary = |v: &Value| *v == json!([]) || *v == json!({}) || *v == json!(false);
    map.into_iter()
        .map(|(k, v)| {
            if k == "requirements" {
                (k, lean(v))
            } else {
                (k, v)
            }
        })
        .filter(|(k, v)| k != "version" && !v.is_null() && *v != "none" && !ordinary(v))
        .collect()
}

fn check(line: &str) -> Result<(), String> {
    let c: Case = serde_json::from_str(line).unwrap();
    let Case(text, title, listing, fields_only, at, visa, ..) = &c;
    let o = ReadOpts {
        listing: *listing,
        title: title.as_deref(),
        fields_only: *fields_only,
    };
    let t = units(&fold_post(text));
    let got = [
        lean(json!(read_post(text, *at, o))),
        json!(is_visa_worded(text)),
        json!(schedule::read_schedule(&t, *at)),
        json!(deny::demographic_mention(&t)),
        json!(deny::deny_reason(text)),
        json!(languages::vietnamese_without_foreigner_cue(text)),
        json!(c.11.as_ref().map(|_| language_names(text))),
    ];
    let expected = [
        &c.6,
        &json!(visa),
        &c.7,
        &c.8,
        &c.9,
        &json!(c.10),
        c.11.as_ref().unwrap_or(&Value::Null),
    ];
    for (got, expected) in got.iter().zip(expected) {
        if got != expected {
            return Err(format!(
                "{text:?} {title:?}\n  is        {got}\n  should be {expected}"
            ));
        }
    }
    Ok(())
}

fn check_all(lines: &str, count: usize) {
    let wrong: Vec<_> = lines.lines().filter_map(|line| check(line).err()).collect();
    assert_eq!(lines.lines().count(), count);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn reads_made_posts_as_the_typescript() {
    check_all(
        include_str!("../../tests/fixtures/job-dms-extract.jsonl"),
        167,
    );
}

#[test]
fn reads_the_posts_of_its_tests_1() {
    check_all(
        include_str!("../../tests/fixtures/job-dms-extract-tests-1.jsonl"),
        248,
    );
}

#[test]
fn reads_the_posts_of_its_tests_2() {
    check_all(
        include_str!("../../tests/fixtures/job-dms-extract-tests-2.jsonl"),
        231,
    );
}

#[test]
fn reads_the_posts_of_its_tests_3() {
    check_all(
        include_str!("../../tests/fixtures/job-dms-extract-tests-3.jsonl"),
        16,
    );
}

/// `oracle/dense.ts`: figures, benefits, levels and mentions close together, in one clause and over several.
#[test]
fn reads_dense_texts_as_the_typescript() {
    check_all(
        include_str!("../../tests/fixtures/job-dms-extract-dense.jsonl"),
        48,
    );
}

/// What stands before, and what is repeated after it.
const DENSE: [(&str, &str); 14] = [
    ("", "½"),
    ("", "㎯"),
    ("", "1/1 "),
    ("", "8 (1) "),
    ("bonus ", "60k "),
    ("bonus ", "a60k "),
    ("", "bonus 60k salary "),
    ("", "tefl preferred "),
    ("preferred ", "tefl "),
    ("student preferred ", "ba degree "),
    ("preferred ", "5 years experience "),
    ("", "c1 "),
    ("certificate preferred ", "c1 level "),
    ("office ", "3 days a week "),
];

fn read_plain(text: &str) -> RuleFacts {
    read_post(text, 0, ReadOpts::default())
}

/// Strangers write the posts: a text four times as long may take four times the work, not sixteen times.
#[test]
fn the_work_grows_with_the_length_only() {
    let work = |text: &str| {
        let before = pattern::READ.get();
        read_plain(text);
        pattern::READ.get() - before
    };
    // The tables of places are built by the first text.
    work("a");
    for (head, dense) in DENSE {
        let times = 400 / dense.encode_utf16().count();
        let of = |times| work(&format!("{head}{}", dense.repeat(times)));
        let (short, long) = (of(times), of(4 * times));
        assert!(long < 5 * short, "{head}{dense}: {short} -> {long}");
    }
}

/// As long as a post can be. The first four took 3 to 39 s in a release build when every figure looked for its clause from the start.
#[test]
#[cfg_attr(debug_assertions, ignore = "times a release build")]
fn no_post_holds_a_core() {
    read_plain("a");
    for (head, dense) in DENSE {
        let times = 6_000 / dense.encode_utf16().count();
        let text = format!("{head}{}", dense.repeat(times));
        let start = std::time::Instant::now();
        let facts = read_plain(&text);
        let took = start.elapsed();
        assert!(took.as_millis() < 2_500, "{head}{dense}: {took:?}");
        assert!(facts.pay.is_none(), "{head}{dense}: {:?}", facts.pay);
    }
}

#[test]
fn every_pattern_compiles() {
    for (name, pattern) in patterns::ALL {
        assert!(pattern.compiles(), "{name}");
    }
    let needles = [
        &places::DISTRICT_NEEDLES,
        &places::HUB_NEEDLES,
        &places::PROVINCE_NEEDLES,
    ];
    assert_eq!(needles.map(|n| n.len()), [118, 51, 85]);
    for needle in needles.into_iter().flat_map(|n| n.iter()) {
        assert!(needle.name.compiles(), "{}", needle.key);
        assert!(needle.cue.as_ref().is_none_or(pattern::Pattern::compiles));
    }
}

/// What `run.ts` stores, byte for byte.
#[test]
fn facts_are_stored_as_the_typescript_stores_them() {
    let text = "URGENT cover needed tomorrow 6-7:30pm, kids class, Binh Thanh, 400k/h";
    let facts = read_post(text, 1_792_548_000_000, ReadOpts::default());
    let stored = r#"{"version":"job-rules-2026-12-22a","kind":"cover_request","employment":["cover"],"poster":"unknown","places":["binh-thanh","ho-chi-minh-city"],"cityOnly":false,"pay":{"min":400000,"max":400000,"unit":"hour","text":"400k"},"schedule":{"date":"2026-10-22","day":"thu","part":"eve","hour":18,"label":"Thu 22 Oct, evening"},"ageGroups":["kids"],"subjects":[],"languages":[],"requirements":{"native":"none","degree":"none","tefl":"none","minYears":null,"proficiency":"none","inVietnam":false,"abroadOk":false},"deny":null,"mention":null}"#;
    assert_eq!(serde_json::to_string(&facts).unwrap(), stored);
    assert_eq!(serde_json::from_str::<RuleFacts>(stored).unwrap(), facts);
    // Facts of before 2026-10-22 have neither.
    let old = stored
        .replace(r#""proficiency":"none","#, "")
        .replace(r#""languages":[],"#, "");
    let old: RuleFacts = serde_json::from_str(&old).unwrap();
    assert_eq!(
        (old.requirements.proficiency, old.languages.len()),
        (None, 0)
    );
}
