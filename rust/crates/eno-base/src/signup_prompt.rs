//! `src/lib/signup-prompt.ts`, the server's half: the words a sign-up beacon may count, the class of browser it names, and the keys of
//! the totals. When the prompt shows is decided in the browser and stays TypeScript, as does the reading back of the totals, which only
//! the owner's report (`scripts/signup-prompt-report.ts`) does.
//!
//! The browser sends these words, so TypeScript is their source: a test holds them to `rust/contract/signup-prompt.json`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::date::to_iso_string;
use serde_json::Value;

use crate::edition::Edition;

/// A closed list of words, in TypeScript's order.
macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($variant:ident = $word:literal,)+ }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }

            /// `None` for anything but a string that is one of the words, exactly.
            #[must_use]
            pub fn parse(v: &Value) -> Option<Self> {
                let word = v.as_str()?;
                Self::ALL.iter().copied().find(|one| one.as_str() == word)
            }
        }
    };
}

words! {
    /// `SIGNUP_PROMPT_EVENTS`: what is counted of the "Join eno" prompt.
    PromptEvent {
        Shown = "shown",
        Dismissed = "dismissed",
        DismissedThenContinued = "dismissed_then_continued",
        GoogleClick = "google_click",
        AppleClick = "apple_click",
        FacebookClick = "facebook_click",
        EmailClick = "email_click",
        SignupCompleted = "signup_completed",
        LeftOpen = "left_open",
    }
}

words! {
    /// `SIGNIN_GATES`: where a sign-in was asked for. `Timed` is the prompt itself, whose events are [`PromptEvent`]s: see
    /// [`is_counted_gate`].
    SignInGate {
        Timed = "timed",
        FirstSave = "first_save",
        Chat = "chat",
        Offer = "offer",
        RentalCheck = "rental_check",
        SaveSearch = "save_search",
        Post = "post",
        Teacher = "teacher",
        Nav = "nav",
        Page = "page",
        FbImport = "fb_import",
        Other = "other",
    }
}

words! {
    /// `GATE_ACTIONS`: what happened at a gate.
    GateAction {
        Open = "open",
        Google = "google",
        Apple = "apple",
        Facebook = "facebook",
        Email = "email",
        Completed = "completed",
        CompletedGoogle = "completed_google",
        CompletedApple = "completed_apple",
        CompletedFacebook = "completed_facebook",
        CompletedEmail = "completed_email",
    }
}

words! {
    /// `TEACHER_FORM_EVENTS`: the steps of the teachers' sign-up form.
    TeacherFormEvent {
        Step1Ready = "step1_ready",
        Step1Answered = "step1_answered",
        Step1Blocked = "step1_blocked",
        Step1Continue = "step1_continue",
        Published = "published",
        StepWhere = "step_where",
        StepTeaching = "step_teaching",
        StepAbout = "step_about",
        StepCover = "step_cover",
        StepFinish = "step_finish",
        VideoPicked = "video_picked",
        VideoRefused = "video_refused",
        VideoFailed = "video_failed",
        VideoUploaded = "video_uploaded",
        PublishTap = "publish_tap",
        PublishRefusedVideo = "publish_refused_video",
        PublishRefusedPhoto = "publish_refused_photo",
        PublishRefusedCv = "publish_refused_cv",
        PublishRefusedGoal = "publish_refused_goal",
        PublishRefusedOther = "publish_refused_other",
        PublishFailed = "publish_failed",
        ContinueAd = "continue_ad",
        ContinueGroups = "continue_groups",
        ContinueZalo = "continue_zalo",
        ContinueOther = "continue_other",
        ContinueNone = "continue_none",
        EscapeTap = "escape_tap",
        EscapeShown = "escape_shown",
        EscapeStay = "escape_stay",
        EscapeArrived = "escape_arrived",
        SeeTeachers = "see_teachers",
    }
}

#[must_use]
pub fn is_signup_prompt_event(v: &Value) -> bool {
    PromptEvent::parse(v).is_some()
}

/// A gate that sends events of its own: every one but the timed prompt.
#[must_use]
pub fn is_counted_gate(v: &Value) -> bool {
    SignInGate::parse(v).is_some_and(|gate| gate != SignInGate::Timed)
}

#[must_use]
pub fn is_gate_action(v: &Value) -> bool {
    GateAction::parse(v).is_some()
}

#[must_use]
pub fn is_teacher_form_event(v: &Value) -> bool {
    TeacherFormEvent::parse(v).is_some()
}

const CONTEXTS: [&str; 6] = [
    "native",
    "inapp-fb",
    "inapp-zalo",
    "inapp-other",
    "pwa",
    "browser",
];
const DEVICES: [&str; 2] = ["phone", "desktop"];
const LANGS: [&str; 2] = ["vi", "en"];
const UNKNOWN_CONTEXT: &str = "unknown";

/// The kind of browser an event happened in, `browser.phone.vi`: one of 24, or `unknown`. Nothing else a client sends reaches a key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextClass(Option<String>);

impl ContextClass {
    /// `parseContextClass`: whatever is not one of the classes is `unknown`.
    #[must_use]
    pub fn parse(v: Option<&Value>) -> Self {
        let class = v.and_then(Value::as_str).filter(|class| {
            let parts: Vec<&str> = class.split('.').collect();
            matches!(parts.as_slice(), [context, device, lang]
                if CONTEXTS.contains(context) && DEVICES.contains(device) && LANGS.contains(lang))
        });
        Self(class.map(str::to_owned))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_deref().unwrap_or(UNKNOWN_CONTEXT)
    }
}

/// Vietnam is seven hours ahead of UTC all year.
const VIETNAM_MS: i64 = 7 * 60 * 60 * 1000;

/// The calendar day in Vietnam, `YYYY-MM-DD`. Empty for a time no JavaScript date can hold, where TypeScript throws; no clock gives one.
#[must_use]
pub fn vn_day(now_ms: i64) -> String {
    let iso = to_iso_string(now_ms.saturating_add(VIETNAM_MS) as f64);
    iso.and_then(|iso| iso.get(..10).map(str::to_owned))
        .unwrap_or_default()
}

/// The `kv_store` key of one day's total of a prompt event.
#[must_use]
pub fn counter_key(day: &str, site: Edition, e: PromptEvent, c: &ContextClass) -> String {
    prompt_key(day, site.as_str(), e, c)
}

/// `gateCounterKey`. TypeScript's type leaves out [`SignInGate::Timed`]: ask [`is_counted_gate`] first.
#[must_use]
pub fn gate_counter_key(
    day: &str,
    site: Edition,
    gate: SignInGate,
    action: GateAction,
    c: &ContextClass,
) -> String {
    gate_key(day, site.as_str(), gate, action, c)
}

/// `teacherCounterKey`.
#[must_use]
pub fn teacher_counter_key(
    day: &str,
    site: Edition,
    e: TeacherFormEvent,
    c: &ContextClass,
) -> String {
    teacher_key(day, site.as_str(), e, c)
}

fn prompt_key(day: &str, site: &str, e: PromptEvent, c: &ContextClass) -> String {
    format!("signup-prompt:{day}:{site}:{}:{}", e.as_str(), c.as_str())
}

fn gate_key(day: &str, site: &str, gate: SignInGate, a: GateAction, c: &ContextClass) -> String {
    let (gate, action, class) = (gate.as_str(), a.as_str(), c.as_str());
    format!("signin-gate:{day}:{site}:{gate}:{action}:{class}")
}

fn teacher_key(day: &str, site: &str, e: TeacherFormEvent, c: &ContextClass) -> String {
    format!("teacher-form:{day}:{site}:{}:{}", e.as_str(), c.as_str())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_words_are_the_exported_ones() {
        let text = include_str!("../../../contract/signup-prompt.json");
        let words: Value = serde_json::from_str(text).unwrap();
        fn all<T: Copy>(list: &[T], word: fn(T) -> &'static str) -> Vec<&'static str> {
            list.iter().map(|one| word(*one)).collect()
        }
        let ours = json!({
            "promptEvents": all(PromptEvent::ALL, PromptEvent::as_str),
            "gates": all(SignInGate::ALL, SignInGate::as_str),
            "gateActions": all(GateAction::ALL, GateAction::as_str),
            "teacherFormEvents": all(TeacherFormEvent::ALL, TeacherFormEvent::as_str),
            "contexts": CONTEXTS,
            "devices": DEVICES,
            "langs": LANGS,
            "unknownContext": UNKNOWN_CONTEXT,
        });
        assert_eq!(ours, words);
    }

    /// Written by `w/shared-lib-53/oracle/base.ts`, which runs the TypeScript.
    #[test]
    fn answers_as_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib-53-prompt.jsonl");
        let mut seen = 0;
        for line in recorded.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            seen += 1;
            let got = if let Some(v) = c.get("v") {
                json!([
                    is_signup_prompt_event(v),
                    SignInGate::parse(v).is_some(),
                    is_counted_gate(v),
                    is_gate_action(v),
                    is_teacher_form_event(v),
                    ContextClass::parse(Some(v)).as_str(),
                ])
            } else if let Some(ms) = c.get("ms") {
                json!(vn_day(ms.as_i64().unwrap()))
            } else {
                let k = c["k"].as_array().unwrap();
                let (day, site) = (k[1].as_str().unwrap(), k[2].as_str().unwrap());
                let class = ContextClass::parse(k.last());
                json!(match k[0].as_str().unwrap() {
                    "prompt" => prompt_key(day, site, PromptEvent::parse(&k[3]).unwrap(), &class),
                    "teacher" =>
                        teacher_key(day, site, TeacherFormEvent::parse(&k[3]).unwrap(), &class),
                    "gate" => {
                        let gate = SignInGate::parse(&k[3]).unwrap();
                        gate_key(day, site, gate, GateAction::parse(&k[4]).unwrap(), &class)
                    }
                    other => panic!("{other}"),
                })
            };
            assert_eq!(got, c["out"], "{line}");
        }
        assert!(seen > 400, "{seen}");
        assert_eq!(ContextClass::parse(None).as_str(), "unknown");
        assert_eq!(vn_day(i64::MAX), "");
    }
}
