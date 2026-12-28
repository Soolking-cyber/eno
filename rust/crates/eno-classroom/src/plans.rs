//! `src/lib/classroom/plans.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! What a session works on: the shape of a plan, the first plan of a seat and which plan the next session uses. A teacher's plan is
//! never overwritten by the AI, and a student never waits for the teacher.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use js_compat::text::{is_space, trim, utf16_truncate};
use serde::Serialize;
use serde_json::Value;

/// `PLAN_LIMITS`
#[derive(Clone, Copy, Debug)]
pub struct PlanLimits {
    pub brief: usize,
    pub item: usize,
    pub goals: usize,
    pub focus_words: usize,
    pub recycle: usize,
    pub drill: usize,
}

pub const PLAN_LIMITS: PlanLimits = PlanLimits {
    brief: 600,
    item: 120,
    goals: 4,
    focus_words: 10,
    recycle: 5,
    drill: 3,
};

/// Of a word to work into the talk.
const FOCUS_WORD_MAX: usize = 40;
/// Of the stored greeting that opens a first session.
const OPENING_MAX: usize = 300;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstPlan {
    pub brief: String,
    pub focus: PlanFocus,
    pub opening_line: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFocus {
    pub goals: Vec<String>,
    pub focus_words: Vec<String>,
    pub recycle: Vec<String>,
    pub drill: Vec<String>,
}

/// Runs of JavaScript space made one space, and none at the ends.
fn one_line(value: &str) -> String {
    let words: Vec<&str> = value.split(is_space).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

/// Typographic apostrophes and dashes made plain, double quotes of any kind dropped, whitespace collapsed.
#[must_use]
pub fn speakable(value: &str) -> String {
    let plain: String = value
        .chars()
        .filter(|c| !matches!(c, '\u{201C}' | '\u{201D}' | '"'))
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
            '\u{2013}' | '\u{2014}' => '-',
            _ => c,
        })
        .collect();
    trim(&one_line(&plain)).to_owned()
}

/// `DRILL_RE`, `^[A-Za-z][A-Za-z0-9 ,.'?!-]{1,79}$`: a sentence that starts with a letter, of at most 80 plain characters.
#[must_use]
pub fn is_drill(value: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b" ,.'?!-".contains(&b);
    (2..=80).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && value.bytes().all(plain)
}

fn clip(value: &Value, max: usize) -> String {
    value
        .as_str()
        .map_or_else(String::new, |text| utf16_truncate(&one_line(text), max))
}

fn list(value: Option<&Value>, n: usize, max: usize) -> Vec<String> {
    let items = value.and_then(Value::as_array).into_iter().flatten();
    first_of(
        items.map(|item| clip(item, max)).filter(|t| !t.is_empty()),
        n,
    )
}

/// The first `n` different ones, in their order.
fn first_of(items: impl Iterator<Item = String>, n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if out.len() == n {
            break;
        }
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// Any stored or submitted focus as a valid one.
#[must_use]
pub fn parse_focus(value: &Value) -> PlanFocus {
    // A drill sentence is checked whole and before the cap: a too long one is dropped, never cut.
    let drill = value.get("drill").and_then(Value::as_array).into_iter();
    let drill = drill.flatten().filter_map(Value::as_str);
    PlanFocus {
        goals: list(value.get("goals"), PLAN_LIMITS.goals, PLAN_LIMITS.item),
        focus_words: list(
            value.get("focusWords"),
            PLAN_LIMITS.focus_words,
            FOCUS_WORD_MAX,
        ),
        recycle: list(value.get("recycle"), PLAN_LIMITS.recycle, PLAN_LIMITS.item),
        drill: first_of(
            drill.map(speakable).filter(|t| is_drill(t)),
            PLAN_LIMITS.drill,
        ),
    }
}

#[must_use]
pub fn clean_brief(value: &Value) -> String {
    clip(value, PLAN_LIMITS.brief)
}

/// The first session of a seat: no report to build on, so a get-to-know-you talk pitched at the seat's level.
#[must_use]
pub fn first_plan(level: &str, greeting: &str, avatar_name: &str) -> FirstPlan {
    let beginner = level == "A1" || level == "A2";
    let brief = if beginner {
        "First conversation: get to know each other. Ask about the learner’s day, favourite food and what they like to do. Short, simple questions; present simple tense."
    } else {
        "First conversation: get to know each other. Talk about the learner’s week, interests and plans, and ask follow-up questions that make them explain and give reasons."
    };
    let goal = if beginner {
        "Answer simple questions in full sentences"
    } else {
        "Give reasons and examples"
    };
    let mut opening_line = utf16_truncate(&one_line(greeting), OPENING_MAX);
    if opening_line.is_empty() {
        opening_line = format!("Hi! I'm {avatar_name}. It's nice to meet you. How are you today?");
    }
    FirstPlan {
        brief: brief.to_owned(),
        focus: PlanFocus {
            goals: vec![goal.to_owned()],
            ..PlanFocus::default()
        },
        opening_line,
    }
}

#[derive(Clone, Debug)]
pub struct PlanRow {
    pub id: String,
    pub source: String,
    pub status: String,
    pub brief: String,
    pub focus: Value,
    pub opening_line: String,
    pub updated_at: DbTime,
    pub from_session_id: Option<String>,
}

/// The newest approved plan that is not used, else the newest one not used; of two as new, the first.
#[must_use]
pub fn pick_plan(value: &[PlanRow]) -> Option<&PlanRow> {
    let open = || value.iter().filter(|p| p.status != "used");
    let approved = open().any(|p| p.status == "approved");
    open()
        .filter(|p| !approved || p.status == "approved")
        .reduce(|best, p| {
            if p.updated_at > best.updated_at {
                p
            } else {
                best
            }
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn plans_are_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-plans.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let [name, args, want] = [&case[0], &case[1], &case[2]];
            let text = |i: usize| args[i].as_str().unwrap();
            let ours = match name.as_str().unwrap() {
                "speakable" => json!(speakable(text(0))),
                "drill" => json!(is_drill(text(0))),
                "parseFocus" => json!(parse_focus(&args[0])),
                "cleanBrief" => json!(clean_brief(&args[0])),
                "firstPlan" => json!(first_plan(text(0), text(1), text(2))),
                "planLimits" => {
                    let l = PLAN_LIMITS;
                    json!({ "brief": l.brief, "item": l.item, "goals": l.goals, "focusWords": l.focus_words, "recycle": l.recycle, "drill": l.drill })
                }
                "pickPlan" => {
                    let rows: Vec<PlanRow> = args[0]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|row| PlanRow {
                            id: row["id"].as_str().unwrap().into(),
                            source: row["source"].as_str().unwrap().into(),
                            status: row["status"].as_str().unwrap().into(),
                            brief: String::new(),
                            focus: Value::Null,
                            opening_line: String::new(),
                            updated_at: DbTime::from_millis(row["at"].as_i64().unwrap()).unwrap(),
                            from_session_id: None,
                        })
                        .collect();
                    json!(pick_plan(&rows).map(|p| &p.id))
                }
                _ => continue,
            };
            assert_eq!(&ours, want, "{line}");
            seen += 1;
        }
        assert!(seen > 250, "{seen}");
    }
}
