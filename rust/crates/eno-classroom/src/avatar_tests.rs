#![allow(clippy::unwrap_used)]
//! Recorded by `oracle/pure.ts`, which runs the TypeScript.

use serde_json::json;

use super::*;

const CASES: &str = include_str!("../tests/fixtures/shared-lib_classroom-1-avatar.jsonl");

fn as_json<T: Serialize>(v: &AvatarInput<T>) -> Value {
    let mut out = json!({
        "name": v.name,
        "bestFor": v.best_for,
        "persona": v.persona,
        "greeting": v.greeting,
        "traits": v.traits,
        "voice": v.voice,
        "look": v.look,
        "libraryAvatarId": v.library_avatar_id,
    });
    if let Some(id) = &v.background_id {
        out["backgroundId"] = json!(id);
    }
    if let Some(own) = v.own_voice {
        out["ownVoice"] = json!(own);
    }
    out
}

fn each(mut check: impl FnMut(&Map<String, Value>, &str, &Value)) {
    let (mut kept, mut refused) = (0, 0);
    for line in CASES.lines() {
        let case = js_compat::json::parse(line).unwrap();
        check(
            case["raw"].as_object().unwrap(),
            case["status"].as_str().unwrap(),
            &case,
        );
        if case.get("value").is_some() {
            kept += 1;
        } else {
            refused += 1;
        }
    }
    assert!(kept > 15 && refused > 15, "{kept} {refused}");
}

/// `clean`, `screen` and `traits` hold what the TypeScript of other units said of the texts of this form.
#[test]
fn a_form_is_checked_as_in_typescript() {
    each(|raw, status, case| {
        let clean = |_: &Value, max: usize| {
            let cleaned = &case["clean"][max.to_string()];
            cleaned.as_str().unwrap().to_owned()
        };
        let screen = |field: &str, text: &str| {
            let asked = case["screen"].as_array().unwrap().iter();
            let mut same = asked.filter(|a| a[0] == field && a[1] == text);
            serde_json::from_value(same.next().unwrap()[2].clone()).unwrap()
        };
        let traits = |_: &Value| case["traits"].clone();
        match validate_by(raw, status, clean, screen, traits) {
            // Decision 27: a look that only prints like one, unless something before it is refused.
            Err("look_invalid") if case["odd"] == true => {}
            Err(code) => assert_eq!(case["code"], code, "{case}"),
            Ok(mut form) => {
                assert_eq!(case["value"], as_json(&form), "{case}");
                if case["own"] == true {
                    form.own_voice_id = Some(case["ownVoiceId"].as_str().map(str::to_owned));
                }
                assert_eq!(case["data"], json!(avatar_data(&form)), "{case}");
            }
        }
    });
}

#[test]
fn a_form_is_checked_as_in_typescript_with_the_real_screens() {
    each(|raw, status, case| match validate_avatar(raw, status) {
        Err("look_invalid") if case["odd"] == true => {}
        Err(code) => assert_eq!(case["code"], code, "{case}"),
        Ok(form) => {
            assert_eq!(case["value"]["name"], form.name, "{case}");
            assert_eq!(case["value"]["persona"], form.persona, "{case}");
            assert_eq!(case["value"]["greeting"], form.greeting, "{case}");
            assert_eq!(case["value"]["bestFor"], form.best_for, "{case}");
        }
    });
}
