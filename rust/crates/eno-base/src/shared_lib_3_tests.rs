//! The small files of unit `shared-lib-3` and its publish guard against what TypeScript answered.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{COMMISSION_URL_PREFIXES, is_commission_link};
use crate::adsense::{ads_reask_due, copy_record_names_ads};
use crate::affiliate_qr::safe_affiliate_url;
use crate::publish_guard as guard;
use crate::unsubscribe_token::UnsubscribeKey;
use crate::used_signal::{is_used_title, text_says_used, url_says_used};
use crate::utils::{get_initials, mask_email_handle};

/// The kept cases, or all of them when `SHARED_LIB_3_FULL` names the folder with the whole recording.
pub fn cases(name: &str, kept: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(kept);
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub fn hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn small_ones() {
    let mut seen = BTreeMap::new();
    let kept = include_str!("../tests/fixtures/shared-lib-3-small.jsonl");
    for case in cases("small", kept) {
        let (a, text) = (&case["a"], case["a"].as_str());
        let kind = case["f"].as_str().unwrap().to_owned();
        let got = match kind.as_str() {
            "prefixes" => json!(COMMISSION_URL_PREFIXES),
            "commission" => json!(is_commission_link(text)),
            "affiliate" => json!(safe_affiliate_url(text)),
            "ads" => {
                let (t, now) = (case["t"].as_f64(), case["now"].as_str().unwrap());
                json!([
                    copy_record_names_ads(text, t, now),
                    ads_reask_due(t, text, now)
                ])
            }
            "initials" => json!(get_initials(text)),
            "mask" => json!(mask_email_handle(text)),
            "used" => json!(text_says_used(text)),
            "usedUrl" => json!(url_says_used(text)),
            "usedTitle" => json!(is_used_title(a[0].as_str(), a[1].as_str(), a[2].as_str())),
            "mint" => {
                let env = |name: &str| match name {
                    "SUPABASE_SECRET_KEY" => case["s"].as_str(),
                    "CRON_SECRET" => case["c"].as_str(),
                    _ => None,
                };
                let key = UnsubscribeKey::from_env(env).unwrap();
                let token = key.mint(text.unwrap());
                if let Some(token) = &token {
                    assert_eq!(key.verify(token), text);
                    assert_eq!(key.verify(&token[..token.len() - 1]), None);
                    assert_eq!(key.verify(&format!("{token}=")), None);
                    assert_eq!(key.verify(&format!("x{token}")), None);
                }
                json!(token.map(|token| hex(&token)))
            }
            other => unreachable!("{other}"),
        };
        assert_eq!(got, case["out"], "{case}");
        *seen.entry(kind).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 10, "{seen:?}");
}

#[test]
fn without_a_secret_there_is_no_token() {
    assert!(UnsubscribeKey::from_env(|_| None).is_none());
    assert!(UnsubscribeKey::from_env(|_| Some("")).is_none());
    let key = UnsubscribeKey::from_env(|_| Some("made up")).unwrap();
    for bad in ["", ".", ".x", "x", "x.", "a.b.c"] {
        assert_eq!(key.verify(bad), None, "{bad}");
    }
    assert_eq!(format!("{key:?}"), "UnsubscribeKey");
}

fn publish_texts(real_phone: bool) {
    let kept = include_str!("../tests/fixtures/shared-lib-3-texts.jsonl");
    let all = cases("texts", kept);
    assert!(all.len() > 300);
    for case in all {
        let t = case["t"].as_str().unwrap();
        assert_eq!(guard::contains_contact_info(t), case["contact"], "{t:?}");
        let spans: Vec<_> = guard::find_contact_spans(t)
            .iter()
            .map(|s| (s.start, s.end))
            .collect();
        assert_eq!(json!(spans), case["spans"], "{t:?}");
        assert_eq!(json!(guard::find_banned_word(t)), case["word"], "{t:?}");
        assert_eq!(
            json!(guard::find_banned_word_accent_aware(t)),
            case["aware"],
            "{t:?}"
        );
        let recorded = |_: &str| case["trimmed"] == true;
        let safe = if real_phone {
            guard::public_safe_name(Some(t))
        } else {
            guard::safe_name(t, &recorded)
        };
        assert_eq!(safe, case["safe"], "{t:?}");
    }
}

/// `ſ` and the Kelvin sign are not the `s` and `k` of a pattern that ignores case.
fn odd_letters(real_phone: bool) {
    let kept = include_str!("../tests/fixtures/shared-lib-3-long-s.jsonl");
    let mut wrong = Vec::new();
    let all = cases("long-s", kept);
    assert!(all.len() > 200);
    for case in all {
        let t = case["t"].as_str().unwrap();
        let spans = guard::find_contact_spans(t);
        let spans: Vec<_> = spans.iter().map(|s| (s.start, s.end)).collect();
        let recorded = |_: &str| case["trimmed"] == true;
        let safe = if real_phone {
            guard::public_safe_name(Some(t))
        } else {
            guard::safe_name(t, &recorded)
        };
        let got = json!([guard::contains_contact_info(t), spans, safe]);
        let want = json!([case["contact"], case["spans"], case["safe"]]);
        if got != want {
            wrong.push(format!("{t:?}: {got}, TypeScript {want}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(12)]
    );
}

fn publish(real_phone: bool) {
    let mut seen = HashMap::new();
    let kept = include_str!("../tests/fixtures/shared-lib-3-publish.jsonl");
    for case in cases("publish", kept) {
        let text = |key: &str| case[key].as_str();
        let phones = case["phones"].as_array().cloned().unwrap_or_default();
        let recorded = |t: &str| phones.iter().any(|p| p == t);
        let phone: &dyn Fn(&str) -> bool = if real_phone {
            &crate::phone::contains_phone_number
        } else {
            &recorded
        };
        let told = |r: Result<(), guard::PublishBlocked>| match r {
            Ok(()) => Value::Null,
            Err(e) => json!([e.code.as_str(), e.detail]),
        };
        let kind = case["f"].as_str().unwrap().to_owned();
        let got = match kind.as_str() {
            "min" => json!([
                guard::min_photos_for(text("c"), text("s"), text("t")),
                guard::sells_an_object(text("c"))
            ]),
            "publish" => {
                let i = &case["input"];
                let images: Vec<String> = serde_json::from_value(i["images"].clone()).unwrap();
                let texts: Vec<Option<&str>> = i["texts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(Value::as_str)
                    .collect();
                let charge = &i["releasedCharge"];
                let input = guard::PublishInput {
                    trust_tier: i["trustTier"].as_str(),
                    verification_status: i["verificationStatus"].as_str(),
                    released_charge: charge.is_object().then(|| guard::ReleasedCharge {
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
                };
                told(guard::publishable(&input, phone))
            }
            "name" => {
                let code = guard::PublishBlockCode::ContactInName;
                told(guard::clean(text("n").unwrap_or(""), code, phone))
            }
            "import" => json!(guard::is_one_photo_import(text("id"))),
            "job" => json!(guard::is_job_text_block_code(text("c").unwrap())),
            other => unreachable!("{other}"),
        };
        assert_eq!(got, case["out"], "{case}");
        *seen.entry(kind).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
}

#[test]
fn publish_guard_with_the_telephone_numbers_of_typescript() {
    publish_texts(false);
    odd_letters(false);
    publish(false);
}

#[test]
fn publish_guard() {
    publish_texts(true);
    odd_letters(true);
    publish(true);
}

#[test]
fn odd_letters_in_other_patterns() {
    let kept = include_str!("../tests/fixtures/shared-lib-3-odd-small.jsonl");
    let mut n = 0;
    for case in cases("odd-small", kept) {
        let text = case["a"].as_str();
        let got = match case["f"].as_str().unwrap() {
            "initials" => json!(get_initials(text)),
            "usedUrl" => json!(url_says_used(text)),
            "used" => json!(text_says_used(text)),
            _ => json!(guard::min_photos_for(Some("electronics"), Some("x"), text)),
        };
        assert_eq!(got, case["out"], "{case}");
        n += 1;
    }
    assert!(n > 40, "{n}");
}

/// A text made to be slow: each of these ran for seconds with a plain pattern.
#[test]
fn a_hostile_text_takes_no_time() {
    let start = std::time::Instant::now();
    for text in [
        "a".repeat(20_000),
        "a@".repeat(10_000),
        "a.".repeat(10_000),
        "@a ".repeat(6_000),
        "at a ".repeat(4_000),
        "www".repeat(6_000),
    ] {
        let _ = guard::contains_contact_info(&text);
        let _ = guard::find_contact_spans(&text);
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
