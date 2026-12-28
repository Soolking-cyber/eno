//! `src/lib/signup-prompt-counter.ts`; unit `area:signup-prompt#1`, note `area-signup-prompt-1.md`.
//!
//! One anonymous total per Vietnam day, edition, event and context class in `kv_store`: a number, nothing about the caller. Here too is
//! the part of the route that reads a beacon's body, because it ends in one of these counters.

use eno_base::edition::Edition;
use eno_base::signup_prompt::{
    ContextClass, GateAction, PromptEvent, SignInGate, TeacherFormEvent, counter_key,
    gate_counter_key, is_counted_gate, is_gate_action, is_signup_prompt_event,
    is_teacher_form_event, teacher_counter_key, vn_day,
};
use eno_db::Db;
use eno_db::DbError;
use eno_guard::Limit;
use serde_json::Value;
use std::time::Duration;

/// A gate that sends events of its own: every one but the timed prompt. Only [`event`] makes one, after `isCountedGate`.
#[derive(Clone, Debug)]
pub struct Gate(SignInGate);

#[derive(Clone, Debug)]
pub enum Event {
    Prompt(PromptEvent),
    Gate(Gate, GateAction),
    Teacher(TeacherFormEvent),
}

/// The four closed lists of `signup-prompt.ts`, which `eno_base` owns. A test puts the lists that TypeScript recorded in their place.
#[derive(Clone, Copy)]
pub(crate) struct Lists {
    pub prompt: fn(&Value) -> bool,
    pub counted_gate: fn(&Value) -> bool,
    pub action: fn(&Value) -> bool,
    pub teacher: fn(&Value) -> bool,
}

pub(crate) const LISTS: Lists = Lists {
    prompt: is_signup_prompt_event,
    counted_gate: is_counted_gate,
    action: is_gate_action,
    teacher: is_teacher_form_event,
};

/// The values of a body that name its counter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Chosen<'a> {
    Prompt(&'a Value),
    Gate(&'a Value, &'a Value),
    Teacher(&'a Value),
}

/// `JSON.parse` of the text. A byte-order mark that is still there makes it fail, as in JavaScript.
pub(crate) fn parse_body(text: &str) -> Option<Value> {
    js_compat::json::parse(text).ok()
}

/// Which counter a body means: the first that matches of `e`, then `g` with `a`, then `t`. Other keys are ignored, and a body that is not
/// an object has none of them.
pub(crate) fn choose<'a>(body: &'a Value, lists: &Lists) -> Option<Chosen<'a>> {
    if let Some(e) = body.get("e").filter(|e| (lists.prompt)(e)) {
        return Some(Chosen::Prompt(e));
    }
    if let (Some(g), Some(a)) = (body.get("g"), body.get("a"))
        && (lists.counted_gate)(g)
        && (lists.action)(a)
    {
        return Some(Chosen::Gate(g, a));
    }
    let t = body.get("t").filter(|t| (lists.teacher)(t))?;
    Some(Chosen::Teacher(t))
}

pub(crate) fn event(chosen: Chosen<'_>) -> Option<Event> {
    Some(match chosen {
        Chosen::Prompt(e) => Event::Prompt(PromptEvent::parse(e)?),
        Chosen::Gate(g, a) => Event::Gate(Gate(SignInGate::parse(g)?), GateAction::parse(a)?),
        Chosen::Teacher(t) => Event::Teacher(TeacherFormEvent::parse(t)?),
    })
}

/// The `op` of the log line when the increment fails.
pub(crate) fn log_op(chosen: Chosen<'_>) -> &'static str {
    match chosen {
        Chosen::Prompt(_) => "signup-prompt.count",
        Chosen::Gate(..) => "signin-gate.count",
        Chosen::Teacher(_) => "teacher-form.count",
    }
}

/// Whether a request's `Origin`, when it names one, is the host it was sent to: `new URL(origin).host === Host`, byte for byte. The
/// scheme is not compared.
pub fn same_origin(origin: Option<&str>, host: &str) -> bool {
    let Some(origin) = origin.filter(|origin| !origin.is_empty()) else {
        return true;
    };
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    let name = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => host == format!("{name}:{port}"),
        None => host == name,
    }
}

/// The counter and the context class a body means, or `None` when it means none. The class never refuses a body.
pub fn parse_event(text: &str) -> Option<(Event, ContextClass)> {
    let body = parse_body(text)?;
    let event = event(choose(&body, &LISTS)?)?;
    Some((event, ContextClass::parse(body.get("c"))))
}

pub fn counter_key_for(event: Event, ctx: &ContextClass, site: Edition, now_ms: i64) -> String {
    let day = vn_day(now_ms);
    match event {
        Event::Prompt(e) => counter_key(&day, site, e, ctx),
        Event::Gate(Gate(gate), action) => gate_counter_key(&day, site, gate, action, ctx),
        Event::Teacher(e) => teacher_counter_key(&day, site, e, ctx),
    }
}

/// +1 on one total; the total then lives [`COUNTER_TTL`] from now.
pub(crate) async fn add(db: &Db, key: &str) -> Result<(), DbError> {
    db.kv().incr_by(key, 1, Some(COUNTER_TTL)).await?;
    Ok(())
}

/// +1 on the total of this event for the day in Vietnam. The route swallows the error: a counter never errors to a visitor.
pub async fn count(
    db: &Db,
    event: Event,
    ctx: &ContextClass,
    site: Edition,
    now_ms: i64,
) -> Result<(), DbError> {
    add(db, &counter_key_for(event, ctx, site, now_ms)).await
}

pub const COUNTER_TTL: Duration = Duration::from_secs(34_560_000);

pub const LIMIT: Limit = Limit {
    bucket: "signup-prompt",
    max: 60,
    window_sec: 60,
    strict: false,
};
