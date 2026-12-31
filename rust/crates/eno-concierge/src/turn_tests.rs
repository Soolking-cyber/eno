//! The turn against `turn.ts`: the same scripted brain, page reader and voice (`oracle/turn.ts`), the same lines, prompts,
//! reads and logs. The action validator's answers are the TypeScript's, as recorded: `actions.rs` has its own tests.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use serde_json::Value;

use super::*;
use crate::i18n_index::SpokenLanguage;

const CASES: [&str; 6] = [
    include_str!("../tests/fixtures/area-concierge-6-turn-1.jsonl"),
    include_str!("../tests/fixtures/area-concierge-6-turn-2.jsonl"),
    include_str!("../tests/fixtures/area-concierge-6-turn-3.jsonl"),
    include_str!("../tests/fixtures/area-concierge-6-turn-4.jsonl"),
    include_str!("../tests/fixtures/area-concierge-6-turn-5.jsonl"),
    include_str!("../tests/fixtures/area-concierge-6-turn-6.jsonl"),
];

#[derive(Default)]
struct Seen {
    brain: Vec<Value>,
    reads: Vec<Value>,
    remember: Vec<Value>,
    logs: Vec<Value>,
    /// Prompts of answers whose cancel token was not yet cancelled.
    cancels: Vec<CancellationToken>,
}

struct Scripted {
    answers: Mutex<VecDeque<Vec<Value>>>,
    reads: Mutex<VecDeque<Value>>,
    resolves: Mutex<VecDeque<Value>>,
    seen: Arc<Mutex<Seen>>,
}

fn arc_lines(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn event(v: &Value) -> ConciergeEvent {
    match v["kind"].as_str().unwrap() {
        "action" => ConciergeEvent::Action {
            action: serde_json::from_value(v["action"].clone()).unwrap(),
        },
        "say" => ConciergeEvent::Say {
            text: text(&v["text"]),
        },
        "spoken" => ConciergeEvent::Spoken,
        _ => ConciergeEvent::Final {
            said: text(&v["said"]),
            chips: arc_lines(&v["chips"]).iter().map(text).collect(),
            model: text(&v["model"]),
            calls: v["calls"].as_u64().unwrap() as u32,
            end: v["end"].as_bool().unwrap(),
        },
    }
}

impl Scripted {
    fn new(case: &Value) -> Self {
        let queue = |v: &Value| Mutex::new(arc_lines(v).into_iter().collect());
        Self {
            answers: Mutex::new(arc_lines(&case["answers"]).iter().map(arc_lines).collect()),
            reads: queue(&case["reads"]),
            resolves: queue(&case["out"]["resolve"]),
            seen: Arc::default(),
        }
    }
}

impl TurnDeps for Scripted {
    fn brain(
        &self,
        input: TurnInput,
        cancel: CancellationToken,
    ) -> BoxStream<'static, Result<ConciergeEvent, BrainError>> {
        {
            let mut seen = lock(&self.seen);
            seen.brain
                .push(json!({ "input": input.input, "teacherTurn": input.teacher_turn }));
            seen.cancels.push(cancel.clone());
        }
        let steps: VecDeque<Value> = lock(&self.answers).pop_front().unwrap_or_default().into();
        let start = (steps, cancel, false, false);
        stream::unfold(start, |(mut steps, cancel, mut emitted, over)| async move {
            if over {
                return None;
            }
            let s = steps.pop_front()?;
            sleep(Duration::from_millis(s["delay"].as_u64().unwrap_or(4))).await;
            let aborted = |emitted| BrainError {
                message: "aborted".to_owned(),
                emitted,
                calls: 1,
            };
            let failed = if cancel.is_cancelled() {
                Some(aborted(emitted))
            } else if s["hang"] == json!(true) {
                cancel.cancelled().await;
                Some(aborted(emitted))
            } else {
                s.get("throws").map(|t| BrainError {
                    message: "boom".to_owned(),
                    emitted: t["emitted"].as_bool().unwrap(),
                    calls: t["calls"].as_u64().unwrap() as u32,
                })
            };
            if let Some(e) = failed {
                return Some((Err(e), (steps, cancel, emitted, true)));
            }
            let ev = event(&s["ev"]);
            emitted |= match &ev {
                ConciergeEvent::Say { .. } => true,
                ConciergeEvent::Action { action } => action.kind != "none",
                _ => false,
            };
            Some((Ok(ev), (steps, cancel, emitted, false)))
        })
        .boxed()
    }

    fn page_state_for(&self, href: String, ask: PageAsk) -> BoxFuture<'static, Option<PageState>> {
        lock(&self.seen).reads.push(json!({
            "href": href, "lang": ask.lang, "timeoutMs": ask.timeout_ms, "cards": ask.cards,
            "rateMax": ask.rate_max, "hidden": ask.hidden,
        }));
        let r = lock(&self.reads)
            .pop_front()
            .unwrap_or_else(|| json!({ "state": null }));
        async move {
            sleep(Duration::from_millis(r["delay"].as_u64().unwrap_or(22))).await;
            if r["hang"] == json!(true) {
                std::future::pending::<()>().await;
            }
            if r["fail"] == json!(true) || r["state"].is_null() {
                return None;
            }
            Some(serde_json::from_value(r["state"].clone()).unwrap())
        }
        .boxed()
    }

    fn remember_page_state(&self, state: &PageState, lang: Option<&str>, hidden: &[String]) {
        lock(&self.seen).remember.push(
            json!({ "href": state.href, "total": state.total, "lang": lang, "hidden": hidden }),
        );
    }

    fn resolve_action(
        &self,
        action: &ConciergeAction,
        page: &PageState,
        lang: &str,
        listing_ids: &HashSet<String>,
    ) -> Option<ResolvedAction> {
        let want = lock(&self.resolves)
            .pop_front()
            .expect("an action the TypeScript did not resolve");
        assert_eq!(serde_json::to_value(action).unwrap(), want["action"]);
        assert_eq!(page.href, text(&want["page"]));
        assert_eq!(lang, text(&want["lang"]));
        let ids: HashSet<String> = arc_lines(&want["ids"]).iter().map(text).collect();
        assert_eq!(listing_ids, &ids);
        let r = want.get("result").filter(|r| !r.is_null())?;
        let (href, label) = (text(&r["href"]), text(&r["label"]));
        Some(match r["kind"].as_str().unwrap() {
            "browse" => ResolvedAction::Browse {
                href,
                label,
                category: text(&r["category"]),
                partial: r["partial"] == json!(true),
                rate_max: r["rateMax"].as_u64().map(|n| n as u32),
            },
            "listing" => ResolvedAction::Listing { href, label },
            _ => ResolvedAction::Page {
                href,
                label,
                closes: r["closes"] == json!(true),
            },
        })
    }

    fn log(&self, level: Severity, message: &str, mut ctx: Map<String, Value>) {
        let had_ms = ctx.shift_remove("ms").is_some();
        let level = match level {
            Severity::Info => "info",
            Severity::Warning => "warn",
            Severity::Error => "error",
        };
        lock(&self.seen)
            .logs
            .push(json!([level, message, ctx, had_ms]));
    }
}

/// A voice of one ten-byte frame a sentence: the sentence's first UTF-16 unit, cut to a byte.
#[derive(Default)]
struct Voice {
    rate: f64,
    fails: Option<String>,
    asked: Arc<Mutex<Vec<(String, CancellationToken)>>>,
}

impl Speaker for Voice {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        _: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        lock(&self.asked).push((text.clone(), cancel));
        let fails = self.fails.as_deref().is_some_and(|f| text.contains(f));
        let rate = self.rate;
        async move {
            if fails {
                return Err(SpeechFail { status: None });
            }
            let byte = text.encode_utf16().next().unwrap_or(0) as u8;
            let chunk = Ok(Bytes::from(vec![byte; 10]));
            Ok(VoiceStream {
                rate,
                chunks: stream::iter([chunk]).boxed(),
                pause_ms: 0,
                preroll_ms: None,
            })
        }
        .boxed()
    }

    fn ahead(&self) -> usize {
        3
    }
    fn turn_ms(&self) -> Option<u64> {
        Some(7)
    }
    fn vi_turn_ms(&self) -> Option<u64> {
        Some(9)
    }
    fn boxed(&self) -> bool {
        true
    }
}

fn start(a: &Value, deps: Arc<Scripted>, speak: Option<Arc<dyn Speaker>>) -> ConciergeStream {
    let seen = Arc::clone(&deps.seen);
    let throws = a["offerThrows"] == json!(true);
    let told = Told {
        transcript: text(&a["transcript"]),
        history: arc_lines(&a["history"])
            .iter()
            .map(|h| HistoryItem {
                role: if h["role"] == "user" {
                    Role::User
                } else {
                    Role::Assistant
                },
                text: text(&h["text"]),
            })
            .collect(),
        page: serde_json::from_value(a["page"].clone()).unwrap(),
        lang: serde_json::from_value(a.get("lang").cloned().unwrap_or(json!("en"))).unwrap(),
        speak,
        accepted_offer: a["acceptedOffer"] == json!(true),
        hidden: arc_lines(&a["hidden"]).iter().map(text).collect(),
        kyc_hidden: a["kycHidden"] == json!(true),
        answer_ms: a["answerMs"].as_u64(),
    };
    let on_offer = Box::new(move || {
        lock(&seen).logs.push(json!(["offer"]));
        assert!(!throws, "offer");
    });
    turn_with(told, Some(on_offer), deps)
}

/// A line as the oracle wrote it: the sound by its length and first letters, the looking line by its role.
fn normal(line: &str) -> String {
    let mut v: Value = js_compat::json::parse(line).unwrap();
    if v["kind"] == "pcm" && !v["data"].as_str().unwrap().contains(':') {
        let data = text(&v["data"]);
        let pad = data.chars().rev().take_while(|&c| c == '=').count();
        v["data"] = format!(
            "{}:{}",
            data.len() / 4 * 3 - pad,
            data.chars().take(8).collect::<String>()
        )
        .into();
    }
    // The ten bytes are the sentence's first letter, and the looking lines take turns.
    if v["kind"] == "pcm" && text(&v["data"]).starts_with("10:") {
        v["data"] = "10".into();
    }
    if v["kind"] == "say" {
        let said = text(&v["text"]);
        if SpokenLanguage::ALL
            .iter()
            .any(|&l| lines_for(l).looking.contains(&said))
        {
            v["text"] = "LOOKING".into();
        }
    }
    js_compat::json::stringify(&v).unwrap()
}

fn sorted(v: &[Value]) -> Vec<String> {
    let mut all: Vec<String> = v
        .iter()
        .map(|v| js_compat::json::stringify(v).unwrap())
        .collect();
    all.sort();
    all
}

/// After a find the first answer runs on beside the second: whether its own log line comes before or after the list is shown,
/// and so what it says of `moved`, is a matter of the clock in both languages.
fn without_the_race(logs: &[Value]) -> Vec<Value> {
    let mut logs = logs.to_vec();
    if logs.iter().any(|l| l[1] == "[concierge] find") {
        for l in &mut logs {
            if l[1] == "[concierge] turn" && l[2]["found"] == json!(false) {
                l[2]["moved"] = Value::Null;
            }
        }
    }
    logs
}

/// The marks of a data part, numbered in the order they appear over all the prompts.
fn marks(prompts: &[Value]) -> Vec<Value> {
    let re = Regex::new("DATA-[0-9a-f]{18}").unwrap();
    let mut seen: Vec<String> = Vec::new();
    prompts
        .iter()
        .map(|p| {
            let input = text(&p["input"]);
            let mut out = String::new();
            let mut at = 0;
            for m in re.find_iter(&input) {
                let mark = &input[m.range()];
                let n = seen.iter().position(|s| s == mark).unwrap_or_else(|| {
                    seen.push(mark.to_owned());
                    seen.len() - 1
                });
                out.push_str(&input[at..m.start()]);
                out.push_str(&format!("DATA-{n}"));
                at = m.end();
            }
            out.push_str(&input[at..]);
            json!({ "input": out, "teacherTurn": p["teacherTurn"] })
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_turn_answers_as_in_typescript() {
    let mut seen_cases = 0;
    for line in CASES.iter().flat_map(|f| f.lines()) {
        let case: Value = js_compat::json::parse(line).unwrap();
        let name = text(&case["name"]);
        let a = &case["args"];
        let deps = Arc::new(Scripted::new(&case));
        let speak = (a["voice"] != "none").then(|| {
            Arc::new(Voice {
                rate: a["rate"].as_f64().unwrap_or(24000.0),
                fails: a["voiceFails"].as_str().map(str::to_owned),
                ..Voice::default()
            }) as Arc<dyn Speaker>
        });
        let t = start(a, Arc::clone(&deps), speak);
        let lines: Vec<String> = t
            .lines
            .map(|l| normal(&js_compat::json::stringify(&l).unwrap()))
            .collect()
            .await;
        t.done.await.unwrap();
        sleep(Duration::from_millis(case["settle"].as_u64().unwrap())).await;
        let out = &case["out"];
        let mut want: Vec<String> = arc_lines(&out["lines"])
            .iter()
            .map(|l| normal(l.as_str().unwrap()))
            .collect();
        // Listed difference: a panic of `on_offer` comes before the voice's task has written the sentence.
        if a["offerThrows"] == json!(true) {
            want.retain(|l| !l.starts_with(r#"{"kind":"say""#));
        }
        assert_eq!(lines, want, "{name}");
        let seen = lock(&deps.seen);
        assert_eq!(
            marks(&seen.brain),
            {
                let want = arc_lines(&out["brain"]);
                want.iter()
                    .map(|b| json!({ "input": b["input"], "teacherTurn": b["teacherTurn"] }))
                    .collect::<Vec<_>>()
            },
            "{name}"
        );
        assert_eq!(
            sorted(&seen.reads),
            sorted(&arc_lines(&out["reads"])),
            "{name}"
        );
        assert_eq!(
            sorted(&seen.remember),
            sorted(&arc_lines(&out["remember"])),
            "{name}"
        );
        // The classroom's voice writes its own warnings, not through the turn's log.
        let own: Vec<Value> = arc_lines(&out["logs"])
            .into_iter()
            .filter(|l| !text(&l[1]).starts_with("[classroom]"))
            .collect();
        assert_eq!(
            sorted(&without_the_race(&seen.logs)),
            sorted(&without_the_race(&own)),
            "{name}"
        );
        assert!(
            lock(&deps.resolves).is_empty(),
            "{name}: actions not resolved"
        );
        seen_cases += 1;
    }
    assert!(seen_cases > 100, "{seen_cases}");
}

fn page() -> Value {
    json!({ "href": "/", "kind": "explorer", "category": null, "subcategory": null, "filters": {}, "search": "",
        "total": 240, "cards": [], "summary": "Page: home" })
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_lines_the_voice_and_the_brain() {
    let say = |t: &str| json!({ "ev": { "kind": "say", "text": t } });
    let case = json!({ "answers": [[say("One."), { "delay": 500, "ev": { "kind": "say", "text": "Two." } }]],
        "reads": [], "out": { "resolve": [] } });
    let deps = Arc::new(Scripted::new(&case));
    let voice = Voice {
        rate: 24000.0,
        ..Voice::default()
    };
    let asked = Arc::clone(&voice.asked);
    let a = json!({ "transcript": "hello", "page": page() });
    let mut t = start(&a, Arc::clone(&deps), Some(Arc::new(voice)));
    while let Some(line) = t.lines.next().await {
        if matches!(line, ConciergeLine::Turn(TurnLine::PartEnd { .. })) {
            break;
        }
    }
    t.stop.stop();
    assert!(t.lines.next().await.is_none());
    t.done.await.unwrap();
    assert!(
        lock(&deps.seen)
            .cancels
            .iter()
            .all(CancellationToken::is_cancelled)
    );
    let asked = lock(&asked);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].1.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn the_looking_lines_take_turns() {
    let find = json!({ "ev": { "kind": "action", "action": { "kind": "find", "mode": "replace", "category": "teachers",
        "subcategory": "", "filters": [], "search": "", "target": "" } } });
    let mut said = Vec::new();
    for _ in 0..4 {
        let resolve = json!({ "action": find["ev"]["action"], "page": "/", "lang": "en", "ids": [],
            "result": { "kind": "browse", "href": "/?category=teachers", "label": "Teachers", "category": "teachers" } });
        let case = json!({ "answers": [[find]], "reads": [{ "fail": true }], "out": { "resolve": [resolve] } });
        let a = json!({ "transcript": "a teacher", "page": page() });
        let t = start(&a, Arc::new(Scripted::new(&case)), None);
        let lines: Vec<ConciergeLine> = t.lines.collect().await;
        said.extend(lines.iter().find_map(|l| match l {
            ConciergeLine::Turn(TurnLine::Say { text, .. }) => Some(text.clone()),
            _ => None,
        }));
    }
    let looking = &lines_for(SpokenLanguage::En).looking;
    assert!(looking.len() > 1 && said.iter().all(|s| looking.contains(s)));
    // The counter is the process's, and other tests draw from it too: never one line four times over.
    assert!(said.windows(2).any(|w| w[0] != w[1]), "{said:?}");
}

#[test]
fn the_padded_voice_keeps_the_speakers_own_limits() {
    let padded = Padded {
        inner: Arc::new(Voice::default()),
        pad: Arc::default(),
    };
    assert_eq!(
        (padded.ahead(), padded.turn_ms(), padded.vi_turn_ms()),
        (3, Some(7), Some(9))
    );
    assert!(padded.boxed());
}

#[test]
fn views_compare_as_in_typescript() {
    let pairs: Vec<(String, String, bool)> = serde_json::from_str(include_str!(
        "../tests/fixtures/area-concierge-6-views.json"
    ))
    .unwrap();
    assert!(pairs.len() > 200);
    for (a, b, same) in pairs {
        assert_eq!(same_view(&a, &b), same, "{a} {b}");
    }
}

/// Each word about teachers with one letter changed to one that some rule of case ties to it: `gia ſư` is no `gia sư`.
#[test]
fn letters_that_fold_make_a_teacher_turn_as_in_typescript() {
    let (mut seen, mut wrong) = (0, Vec::new());
    for line in include_str!("../tests/fixtures/area-concierge-6-teacher-letters.jsonl").lines() {
        let case: Value = js_compat::json::parse(line).unwrap();
        let s = case[0].as_str().unwrap();
        let own = teacher_words(s);
        if (own, own || is_teacher_talk_i18n(s)) != (case[1] == 1, case[2] == 1) {
            wrong.push(line);
        }
        seen += 1;
    }
    assert!(seen > 100, "{seen}");
    assert!(wrong.is_empty(), "{} of {seen}: {wrong:#?}", wrong.len());
}

/// The answers the script gives for the validator, against the validator itself.
#[test]
fn the_recorded_actions_are_what_the_validator_answers() {
    let mut seen = 0;
    for line in CASES.iter().flat_map(|f| f.lines()) {
        let case: Value = js_compat::json::parse(line).unwrap();
        let script = Scripted::new(&case);
        for r in arc_lines(&case["out"]["resolve"]) {
            // The recording names the page by its address only: it is the one of the call or one that was read.
            let page = std::iter::once(&case["args"]["page"])
                .cloned()
                .chain(arc_lines(&case["reads"]).iter().map(|r| r["state"].clone()))
                .find(|p| p["href"] == r["page"])
                .unwrap();
            let page: PageState = serde_json::from_value(page).unwrap();
            let action: ConciergeAction = serde_json::from_value(r["action"].clone()).unwrap();
            let lang = text(&r["lang"]);
            let ids: HashSet<String> = arc_lines(&r["ids"]).iter().map(text).collect();
            let want = script.resolve_action(&action, &page, &lang, &ids);
            let got = crate::actions::resolve_action(&action, &page, &lang, &ids);
            assert_eq!(format!("{got:?}"), format!("{want:?}"), "{}", case["name"]);
            seen += 1;
        }
    }
    assert!(seen > 80, "{seen}");
}
