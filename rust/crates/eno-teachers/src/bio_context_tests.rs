#![allow(clippy::unwrap_used, clippy::panic)]
//! Against `oracle/bio.ts`: the TypeScript in Bun on Linux. What the functions of other units answered is recorded with each case, so these
//! tests do not wait for them; two more run the whole way and do.

use std::collections::BTreeSet;

use serde_json::json;

use super::*;

/// With `ENO_TEACHERS_1_REQUEST` and `ENO_TEACHERS_1_ANSWER` the full recordings, unpacked.
fn lines(variable: &str, small: &str) -> Vec<Value> {
    let full = std::env::var(variable).ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let text = full.as_deref().unwrap_or(small);
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect()
}

fn requests() -> Vec<Value> {
    let small = include_str!("../tests/fixtures/shared-lib_teachers-1-request.jsonl");
    lines("ENO_TEACHERS_1_REQUEST", small)
}

fn answers() -> Vec<Value> {
    let small = include_str!("../tests/fixtures/shared-lib_teachers-1-answer.jsonl");
    lines("ENO_TEACHERS_1_ANSWER", small)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn seen(r: &TeacherBioRequest) -> Value {
    json!({
        "facts": r.facts,
        "ownBio": r.own_bio,
        "grounds": {
            "text": r.grounds.text,
            "numbers": r.grounds.numbers.iter().collect::<BTreeSet<_>>(),
            "native": r.grounds.native,
            "degree": r.grounds.degree,
            "certified": r.grounds.certified,
        },
    })
}

fn request(case: &Value) -> TeacherBioRequest {
    let g = &case["grounds"];
    TeacherBioRequest {
        facts: Vec::new(),
        own_bio: text(&case["ownBio"]).to_owned(),
        grounds: BioGrounds {
            text: text(&g["text"]).to_owned(),
            numbers: serde_json::from_value(g["numbers"].clone()).unwrap(),
            native: g["native"] == true,
            degree: g["degree"] == true,
            certified: g["certified"] == true,
        },
    }
}

fn verdict(result: Result<String, BioRejection>) -> Value {
    match result {
        Ok(bio) => json!({ "ok": bio }),
        Err(reason) => json!({ "no": reason }),
    }
}

#[test]
fn the_patterns_compile() {
    assert!(RULES.is_some());
}

#[test]
fn the_request_from_saved_answers() {
    let cases = requests();
    assert!(cases.len() >= 28);
    for case in &cases {
        let t: TeacherInput = serde_json::from_value(case["t"].clone()).unwrap();
        // Asking for a text that TypeScript did not ask for fails here.
        let known = |text: &str| case["known"][text].as_bool().unwrap();
        let year = i32::try_from(case["year"].as_i64().unwrap()).unwrap();
        let got = request_of(&t, text(&case["own"]).to_owned(), year, &known);
        assert_eq!(seen(&got), case["out"], "{case}");
    }
}

#[test]
fn contacts_claims_and_answers() {
    let cases = answers();
    let of = |f: &str| {
        let cases: Vec<&Value> = cases.iter().filter(|c| c["f"] == f).collect();
        assert!(cases.len() >= 10, "{f}");
        cases
    };
    for case in of("contact") {
        let known = |_: &str| case["known"].as_bool().unwrap();
        assert_eq!(contact_in(text(&case["in"]), &known), case["out"], "{case}");
    }
    for case in of("squashed") {
        assert_eq!(squashed(text(&case["in"])), case["out"], "{case}");
    }
    let requests: Vec<_> = of("req").into_iter().map(request).collect();
    let request = |case: &Value| {
        let at = usize::try_from(case["req"].as_u64().unwrap()).unwrap();
        &requests[at]
    };
    for case in of("claims") {
        let claims = ungrounded_claims(text(&case["in"]), &request(case).grounds);
        assert_eq!(json!(claims), case["out"], "{case}");
    }
    for case in of("accept") {
        let r = request(case);
        let words = |t: &str| usize::try_from(case["words"][t].as_u64().unwrap()).unwrap();
        let published = |t: &str| {
            assert_eq!(t, case["published"][0][0], "{case}");
            text(&case["published"][0][1]).to_owned()
        };
        let plain = text(&case["plain"]);
        let got = accept(plain, &r.own_bio, &r.grounds, &words, &published);
        assert_eq!(verdict(got), case["out"], "{case}");
    }
}

/// `oracle/domain.ts`: names of sites and what only looks like one. No case holds a phone number, a messenger or a slash, so the whole
/// answer of `contact_in` is the one about the domain.
#[test]
fn domains() {
    let small = include_str!("../tests/fixtures/shared-lib_teachers-1-domain.jsonl");
    let cases = lines("ENO_TEACHERS_1_DOMAIN", small);
    let sites = cases.iter().filter(|case| case[1] == 1).count();
    assert!(sites > 100 && cases.len() - sites > 100);
    for case in &cases {
        assert_eq!(
            contact_in(text(&case[0]), &|_| false),
            case[1] == 1,
            "{case}"
        );
    }
}

/// How many times as long `slow` takes as `quick`, the best of a few tries: this machine may be busy.
fn times_as_long(slow: impl Fn(), quick: impl Fn(), enough: f64) -> f64 {
    let took = |f: &dyn Fn()| {
        let begun = std::time::Instant::now();
        f();
        begun.elapsed().as_secs_f64()
    };
    let (mut slowest, mut quickest) = (f64::MAX, f64::MAX);
    for _ in 0..6 {
        slowest = slowest.min(took(&slow));
        quickest = quickest.min(took(&quick));
        if slowest / quickest < enough {
            break;
        }
    }
    slowest / quickest
}

/// Decision 28. Eight times the text may take about eight times as long; a check that starts again and again takes 64 times as long.
#[test]
fn hostile_texts_are_read_once() {
    let g = grounds_of(&[], "", &[], 2026);
    let read = |text: &str| {
        contact_in(text, &|_| false);
        ungrounded_claims(text, &g);
        squashed(text);
        has_placeholder(text);
        without_marks(text);
    };
    // A beginning that opens a pattern, and what is repeated after it. The end closes none.
    let texts = [
        ("", "a-"),
        ("", "a."),
        ("@", "a-a."),
        ("@", "a.vn"),
        ("", "a.vna"),
        ("", "1"),
        ("", "1,111,"),
        ("", "2019 - "),
        ("", "+1"),
        ("zalo", " "),
        ("zalo", ":-"),
        ("", "zalo "),
        ("native", " -"),
        ("", "native english "),
        ("not", " "),
        ("", "not a "),
        ("không", " "),
        ("", "không phải "),
        ("", "ph. "),
        ("", "certified_"),
        ("", "["),
        ("", "\t"),
        ("", "- "),
        ("", "\n- "),
        ("", "e\u{301}"),
        ("", "\u{17f}"),
    ];
    for (start, bit) in texts {
        let hostile = |length: usize| format!("{start}{}!", bit.repeat(length / bit.len()));
        let (long, short) = (hostile(4000), hostile(500));
        let ratio = times_as_long(|| read(&long), || read(&short), 20.0);
        assert!(ratio < 20.0, "{start}{bit:?}: {ratio}");
    }
}

/// `publishable_bio` drops one sentence from the end and asks again about the whole text: here 321 times.
fn asked_321_times() -> String {
    format!("zalo\n\nabc {}. {}", "a-".repeat(500), "b. ".repeat(320))
}

/// No slower than a plain text of the same length. With the one pattern of TypeScript it was about 20 times as slow.
#[test]
fn a_bio_asked_about_again_and_again() {
    let ask = |bio: &str| {
        for dropped in (0..=320).step_by(16) {
            contact_in(&bio[..bio.len() - 3 * dropped], &|_| false);
        }
    };
    let hostile = asked_321_times();
    let plain = "I teach. ".repeat(hostile.len() / 9 + 1);
    let plain = &plain[..hostile.len()];
    let ratio = times_as_long(|| ask(&hostile), || ask(plain), 5.0);
    assert!(ratio < 5.0, "{ratio}");
}

/// The whole TypeScript function took 6.3 to 6.5 s for it, 2.35 s of them in the patterns of this file. Run it with `--release`.
#[test]
#[ignore = "measures time"]
fn a_hostile_bio_from_the_body() {
    let body = json!({ "bio": asked_321_times() });
    let begun = std::time::Instant::now();
    teacher_bio_request(&body, 2026);
    let took = begun.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}

#[test]
fn the_request_from_the_body() {
    for case in requests() {
        let year = i32::try_from(case["year"].as_i64().unwrap()).unwrap();
        let got = teacher_bio_request(&case["raw"], year);
        assert_eq!(seen(&got), case["out"], "{case}");
    }
}

#[test]
fn the_answer_from_the_model() {
    let cases = answers();
    let of = |f: &'static str| cases.iter().filter(move |c| c["f"] == f);
    let requests: Vec<_> = of("req").map(request).collect();
    for case in of("accept") {
        let at = usize::try_from(case["req"].as_u64().unwrap()).unwrap();
        let got = accept_teacher_bio(text(&case["in"]), &requests[at]);
        assert_eq!(verdict(got), case["out"], "{case}");
    }
}
