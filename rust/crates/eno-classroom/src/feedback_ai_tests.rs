//! `feedback_ai.rs` against what `oracle/pure.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_classroom-2-report.jsonl");

fn owned(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn list<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn input(v: &Value) -> FeedbackInput {
    let focus = &v["plan"]["focus"];
    FeedbackInput {
        level: owned(&v["level"]),
        band: match v["band"].as_str().unwrap() {
            "adult" => AgeBand::Adult,
            "teen" => AgeBand::Teen,
            "child" => AgeBand::Child,
            _ => AgeBand::ChildYoung,
        },
        plan_brief: owned(&v["plan"]["brief"]),
        plan_focus: PlanFocus {
            goals: list(&focus["goals"], owned),
            focus_words: list(&focus["focusWords"], owned),
            recycle: list(&focus["recycle"], owned),
            drill: list(&focus["drill"], owned),
        },
        working_on: list(&v["workingOn"], owned),
        turns: list(&v["turns"], |t| Exchange {
            seq: t["seq"].as_i64().unwrap(),
            learner: t["learner"].as_str().map(str::to_owned),
            avatar: owned(&t["avatar"]),
        }),
        flagged_words: list(&v["flaggedWords"], |w| FlaggedWord {
            word: owned(&w["word"]),
            score: w["score"].as_f64().unwrap(),
            reliable: w["reliable"].as_bool().unwrap(),
            phonemes: w["phonemes"].as_str().map(str::to_owned),
        }),
        heard_as: v["heardAs"].as_array().unwrap().clone(),
    }
}

fn as_typescript(d: &FeedbackDraft) -> Value {
    let found: Vec<Value> = d
        .focus_found
        .iter()
        .map(|(kind, label)| json!({ "kind": kind, "label": label }))
        .collect();
    let focus = &d.next_plan.focus;
    json!({
        "summary": d.summary, "summaryVi": d.summary_vi, "wins": d.wins, "mistakes": d.mistakes,
        "tips": d.tips.iter().map(|(word, tip)| json!([word, tip])).collect::<Vec<_>>(),
        "newWords": d.new_words, "focusWordsUsed": d.focus_words_used, "focusFound": found, "rightAgain": d.right_again,
        "nextPlan": {
            "brief": d.next_plan.brief,
            "focus": { "goals": focus.goals, "focusWords": focus.focus_words, "recycle": focus.recycle, "drill": focus.drill },
            "openingLine": d.next_plan.opening_line,
        },
    })
}

/// The random mark around each piece of data.
fn without_marks(part: &str) -> String {
    let mut pieces = part.split("DATA-");
    let mut out = pieces.next().unwrap().to_owned();
    for piece in pieces {
        assert!(piece[..18].bytes().all(|b| b.is_ascii_hexdigit()));
        out += "DATA-MARK";
        out += &piece[18..];
    }
    out
}

#[test]
fn the_contract_reads() {
    let contract = read().unwrap();
    assert!(
        contract
            .instruction
            .starts_with("You are an experienced English teacher")
    );
    let keys: Vec<&String> = contract.schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(json!(keys), contract.schema["required"]);
}

#[test]
#[ignore = "waits for the bodies of shared-lib_classroom-1"]
fn asks_what_the_typescript_asks() {
    let mut seen = 0;
    for line in RECORDED.lines() {
        let case = js_compat::json::parse(line).unwrap();
        if case[0] != "ask" {
            continue;
        }
        let ask = feedback_ask(&input(&case[1]));
        let parts: Vec<String> = ask.contents[0]
            .parts
            .iter()
            .map(|p| without_marks(p))
            .collect();
        assert_eq!(ask.contents.len(), 1);
        assert_eq!(ask.contents[0].role, Role::User);
        assert_eq!(json!([["user", parts]]), case[2], "{line}");
        assert_eq!(json!(ask.max_output_tokens), case[3]);
        assert_eq!(
            (ask.thinking, &case[4]),
            (ThinkingLevel::Low, &json!("LOW"))
        );
        seen += 1;
    }
    assert!(seen > 5, "{seen}");
}

#[test]
#[ignore = "waits for the bodies of shared-lib_classroom-1, shared-lib_classroom-4 and shared-lib-43"]
fn accepts_what_the_typescript_accepts() {
    let mut seen = 0;
    for line in RECORDED.lines() {
        let case = js_compat::json::parse(line).unwrap();
        if case[0] != "accept" {
            continue;
        }
        let draft = accept_feedback(case[2].as_object().unwrap(), &input(&case[1]));
        let ours = draft.map_or(Value::Null, |d| as_typescript(&d));
        assert_eq!(ours, case[3], "{line}");
        seen += 1;
    }
    assert!(seen > 10, "{seen}");
}
