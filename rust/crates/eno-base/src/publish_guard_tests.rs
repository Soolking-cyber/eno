//! `oracle/base.ts` of `shared-lib-43` asked the TypeScript.
#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

/// The kept cases, or all of them when `SHARED_LIB_43_FULL` names the folder with the whole recording.
pub(crate) fn cases(name: &str, kept: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_43_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(kept);
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub(crate) fn hex(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn texts() -> Vec<Value> {
    let all = cases(
        "texts",
        include_str!("../tests/fixtures/shared-lib-43-texts.jsonl"),
    );
    assert!(all.len() > 350, "{}", all.len());
    all
}

fn told(answer: Checked) -> Value {
    match answer {
        Ok(()) => Value::Null,
        Err(e) => json!([e.code.as_str(), e.detail]),
    }
}

#[test]
fn contact_details_and_banned_words() {
    for case in texts() {
        let t = case["t"].as_str().unwrap();
        let spans = find_contact_spans(t);
        let spans: Vec<_> = spans.iter().map(|s| [s.start, s.end]).collect();
        let got = json!([
            contains_contact_info(t),
            spans,
            find_banned_word(t),
            find_banned_word_accent_aware(t)
        ]);
        let want = json!([case["contact"], case["spans"], case["word"], case["aware"]]);
        assert_eq!(got, want, "{t:?}");
    }
}

#[test]
fn names_that_may_be_shown() {
    for case in texts() {
        let t = case["t"].as_str();
        assert_eq!(json!(public_safe_name(t)), case["safe"], "{t:?}");
    }
    assert_eq!(public_safe_name(None), "");
}

/// One case of `rules` or `publish`.
fn answer(case: &Value) -> Value {
    let text = |key: &str| case[key].as_str();
    match case["f"].as_str().unwrap() {
        "min" => json!([
            min_photos_for(text("c"), text("s"), text("t")),
            sells_an_object(text("c"))
        ]),
        "import" => json!(is_one_photo_import(text("id"))),
        "job" => json!(is_job_text_block_code(text("c").unwrap())),
        "identity" => {
            let code = text("s").and_then(identity_block_code_for);
            json!([
                told(assert_identity_verified(text("s"))),
                code.map(IdentityBlockCode::as_str)
            ])
        }
        "place" => told(assert_has_location(
            text("d"),
            case["lat"].as_f64(),
            case["lng"].as_f64(),
        )),
        "angles" => {
            let images: Vec<String> = serde_json::from_value(case["images"].clone()).unwrap();
            let o = AngleOpts {
                imported: case["imported"] == true,
                subcategory_slug: text("s"),
                title: text("t"),
            };
            told(assert_enough_angles(&images, text("c"), o))
        }
        "name" => told(assert_clean_contact_name(text("n"))),
        "texts" => {
            let texts = case["n"].as_array().unwrap().iter().map(Value::as_str);
            told(assert_clean_texts(&texts.collect::<Vec<_>>()))
        }
        "publish" => {
            let i = &case["input"];
            let images: Vec<String> = serde_json::from_value(i["images"].clone()).unwrap();
            let texts = i["texts"].as_array().unwrap().iter().map(Value::as_str);
            let texts: Vec<Option<&str>> = texts.collect();
            let charge = &i["releasedCharge"];
            told(assert_publishable(&PublishInput {
                trust_tier: i["trustTier"].as_str(),
                verification_status: i["verificationStatus"].as_str(),
                released_charge: charge.is_object().then(|| ReleasedCharge {
                    waives_restricted: charge["waivesRestricted"] == true,
                    remaining: charge["remaining"].as_i64().unwrap(),
                }),
                images: &images,
                texts: &texts,
                category_slug: i["categorySlug"].as_str(),
                subcategory_slug: i["subcategorySlug"].as_str(),
                lat: i["lat"].as_f64(),
                lng: i["lng"].as_f64(),
                district: i["district"].as_str(),
                imported: i["imported"] == true,
            }))
        }
        other => unreachable!("{other}"),
    }
}

fn rules(identity: bool) {
    let mut n = 0;
    let kept = include_str!("../tests/fixtures/shared-lib-43-rules.jsonl");
    for case in cases("rules", kept) {
        if (case["f"] == "identity") == identity {
            assert_eq!(answer(&case), case["out"], "{case}");
            n += 1;
        }
    }
    assert!(n > if identity { 0 } else { 300 }, "{n}");
}

#[test]
fn photos_place_and_origin() {
    rules(false);
}

#[test]
fn who_may_publish() {
    rules(true);
}

#[test]
fn a_listing_as_a_whole() {
    let kept = include_str!("../tests/fixtures/shared-lib-43-publish.jsonl");
    let all = cases("publish", kept);
    assert!(all.len() > 80, "{}", all.len());
    for case in all {
        assert_eq!(answer(&case), case["out"], "{case}");
    }
}

/// Both options of the matcher, which only the list of severe words uses.
#[test]
fn the_matcher_with_its_options() {
    let kept = include_str!("../tests/fixtures/shared-lib-43-matcher.jsonl");
    let mut cases = cases("matcher", kept).into_iter();
    let made = cases.next().unwrap();
    let matcher = |strict: bool, overlapping: bool| {
        let only: HashSet<String> = serde_json::from_value(made["only"].clone()).unwrap();
        TermMatcher::new(
            serde_json::from_value(made["terms"].clone()).unwrap(),
            serde_json::from_value(made["own"].clone()).unwrap(),
            TermOpts {
                accented_only: if strict { only } else { HashSet::new() },
                overlapping,
            },
        )
    };
    let all = [
        matcher(false, false),
        matcher(false, true),
        matcher(true, false),
        matcher(true, true),
    ];
    let mut n = 0;
    for case in cases {
        let t = case["t"].as_str().unwrap();
        assert_eq!(json!(all[0].folded(t)), case["folded"], "{t:?}");
        let aware = all.each_ref().map(|m| m.accent_aware(t));
        assert_eq!(json!(aware), case["aware"], "{t:?}");
        n += 1;
    }
    assert!(n > 200, "{n}");
}

/// Each code is written as clients read it, by `as_str` and by serde.
#[test]
fn a_code_has_one_name() {
    for code in IdentityBlockCode::ALL {
        let whole = PublishBlockCode::of_identity(code);
        assert_eq!(whole.identity(), Some(code));
        assert_eq!(IdentityBlockCode::parse(whole.as_str()), Some(code));
        assert_eq!(json!(whole), whole.as_str());
    }
    for code in JOB_TEXT_BLOCK_CODES {
        assert_eq!((json!(code), code.identity()), (json!(code.as_str()), None));
    }
}

/// The characters of the first two planes, and beyond them those that TypeScript treats in a way of their own and some of the others, in ten
/// places where their class decides. `SHARED_LIB_43_CHARACTERS` names the recording.
#[test]
#[ignore = "takes minutes; needs the whole recording"]
fn every_character() {
    let file = std::env::var("SHARED_LIB_43_CHARACTERS").unwrap();
    let made: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let mut want: HashMap<char, &str> = HashMap::new();
    for (kind, ranges) in made["others"].as_object().unwrap() {
        for range in ranges.as_array().unwrap() {
            let [from, to] = [0, 1].map(|at| u32::try_from(range[at].as_u64().unwrap()).unwrap());
            want.extend(
                (from..=to)
                    .filter_map(char::from_u32)
                    .map(|c| (c, kind.as_str())),
            );
        }
    }
    let most = made["most"].as_str().unwrap();
    let differs = |c: char| {
        let aware = |t: String| find_banned_word_accent_aware(&t).is_some();
        let contact = |t: String| contains_contact_info(&t);
        let got = [
            aware(format!("vũ khi{c}")),
            aware(format!("vụ khi{c}")),
            aware(format!("vũ{c}khí")),
            aware(format!("vụ{c}khi")),
            contact(format!("{c}@abc")),
            contact(format!("zalo{c}:ab")),
            contact(format!("http://{c}")),
            contact(format!("số nhà 12{c}")),
            contact(format!("aa.com{c}")),
            contact(format!("x@b.c{c}")),
        ];
        let got: String = got.map(|yes| if yes { '1' } else { '0' }).iter().collect();
        let want = want.get(&c).copied().unwrap_or(most);
        (got != want).then(|| format!("U+{:04X} {got}, TypeScript {want}", u32::from(c)))
    };
    let tried: Vec<char> = ('\0'..=char::MAX)
        .filter(|c| {
            let code = u32::from(*c);
            code < 0x20000 || want.contains_key(c) && code < 0x20400 || code.is_multiple_of(61)
        })
        .collect();
    let wrong: Vec<String> = std::thread::scope(|threads| {
        let parts = tried.chunks(tried.len().div_ceil(6));
        let running: Vec<_> = parts
            .map(|part| {
                threads.spawn(|| part.iter().copied().filter_map(differs).collect::<Vec<_>>())
            })
            .collect();
        running
            .into_iter()
            .flat_map(|part| part.join().unwrap())
            .collect()
    });
    assert!(
        wrong.is_empty(),
        "{} {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(40)]
    );
}

/// Each of these ran for seconds with the patterns alone.
#[test]
fn a_hostile_text_takes_no_time() {
    let start = std::time::Instant::now();
    for text in [
        "a".repeat(20_000),
        "a@".repeat(10_000),
        "a.".repeat(10_000),
        "a-".repeat(10_000),
        "@a ".repeat(6_000),
        "at a ".repeat(4_000),
        "www".repeat(6_000),
    ] {
        let _ = contains_contact_info(&text);
        let _ = find_contact_spans(&text);
        let _ = find_banned_word_accent_aware(&text);
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn the_imports_that_need_one_photo() {
    assert!(is_one_photo_import(Some("dungmotorbikes:1")));
    for other in [None, Some("dungmotorbikes"), Some("x:dungmotorbikes:1")] {
        assert!(!is_one_photo_import(other), "{other:?}");
    }
}
