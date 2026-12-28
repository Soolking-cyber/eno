//! The scenarios and what came of them are recorded by `oracle/x.ts`: the TypeScript on a clock of its own, every line, ask, stop, log and
//! save with its time. The first line of a file holds what the rules of other files answer on the texts in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum::body::Bytes;
use js_compat::json;
use serde_json::{Map, Value, json};
use tokio::time::{Instant, sleep, sleep_until};

use super::*;
use crate::azure_speech::{SpeechError, Stage};

const FILES: [&str; 3] = [
    include_str!("../../tests/fixtures/turn-stream-hand-1.jsonl"),
    include_str!("../../tests/fixtures/turn-stream-hand-2.jsonl"),
    include_str!("../../tests/fixtures/turn-stream-random.jsonl"),
];

thread_local! {
    /// The answers for the files of the test that runs on this thread.
    static RECORDED: RefCell<Value> = const { RefCell::new(Value::Null) };
}

fn recorded(rule: &str, text: &str) -> Value {
    RECORDED.with_borrow(|all| {
        let answer = all[rule].get(text).cloned();
        answer.unwrap_or_else(|| panic!("{rule} was not recorded for {text:?}"))
    })
}

const RECORDED_RULES: Rules = Rules {
    reply_parts: |text| serde_json::from_value(recorded("parts", text)).unwrap(),
    may_be_spoken: |said, next| {
        assert!(said.is_empty());
        recorded("spoken", next).as_bool().unwrap()
    },
    vietnamese_sentence: |text| recorded("vi", text).as_bool().unwrap(),
};

/// What happened, with its time: the page's lines, the asks and the rest each in their own order.
#[derive(Clone)]
struct Trace {
    start: Instant,
    seen: Arc<Mutex<Vec<(u64, Value)>>>,
}

impl Trace {
    fn note(&self, what: Value) {
        let at = self.start.elapsed().as_millis() as u64;
        self.seen.lock().unwrap().push((at, what));
    }
}

struct Fields(Map<String, Value>);

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
        let name = if f.name() == "message" {
            "log"
        } else {
            f.name()
        };
        self.0.insert(name.to_owned(), json!(format!("{v:?}")));
    }
    fn record_str(&mut self, f: &tracing::field::Field, v: &str) {
        self.0.insert(f.name().to_owned(), json!(v));
    }
    fn record_u64(&mut self, f: &tracing::field::Field, v: u64) {
        self.0.insert(f.name().to_owned(), json!(v));
    }
}

impl tracing::Subscriber for Trace {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        *m.level() <= tracing::Level::WARN
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut fields = Fields(Map::new());
        event.record(&mut fields);
        assert_eq!(*event.metadata().level(), tracing::Level::WARN);
        if let Some(Value::String(log)) = fields.0.get_mut("log") {
            log.insert_str(0, "WARNING ");
        }
        self.note(Value::Object(fields.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// Things at the same moment have an order only among their own kind; stops are heard in any order.
fn lanes(seen: &[(u64, Value)]) -> BTreeMap<&'static str, Vec<(u64, Value)>> {
    let mut lanes = BTreeMap::<_, Vec<_>>::from([("stops", Vec::new())]);
    for (at, what) in seen {
        let has = |key: &str| what.get(key).is_some();
        let lane = if has("line") || has("over") {
            "lines"
        } else if has("ask") {
            "asks"
        } else if has("stopped") || has("stopBrain") {
            "stops"
        } else {
            "rest"
        };
        lanes.entry(lane).or_default().push((*at, what.clone()));
    }
    let stops = lanes.entry("stops").or_default();
    stops.sort_by_key(|(at, what)| (*at, what.to_string()));
    lanes
}

fn owned(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

async fn wait(ms: &Value) {
    let ms = ms.as_u64().unwrap_or(0);
    if ms > 0 {
        sleep(Duration::from_millis(ms)).await;
    }
}

struct Fake {
    plan: Value,
    trace: Trace,
}

impl Speaker for Fake {
    fn speak(
        &self,
        text: String,
        cancel: CancellationToken,
        o: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        assert!(!(o.ahead && o.boxed));
        let how = match (o.boxed, o.ahead) {
            (true, _) => "box",
            (_, true) => "ahead",
            _ => "own",
        };
        let mut ask = json!({ "ask": text, "how": how });
        if o.vi {
            ask["lang"] = json!("vi");
        }
        self.trace.note(ask);
        if !cancel.is_cancelled() {
            let (trace, cancel) = (self.trace.clone(), cancel.clone());
            let id = format!("{text}/{how}");
            tokio::spawn(async move {
                cancel.cancelled().await;
                trace.note(json!({ "stopped": id }));
            });
        }
        let line = &self.plan["lines"][&text];
        let plan = line
            .get(how)
            .or_else(|| line.get("own"))
            .cloned()
            .unwrap_or_else(|| json!({ "start": 1, "chunks": [[0, 10]] }));
        let rate = self.plan["rate"].as_f64().unwrap();
        let pause_ms = self.plan["pauseMs"].as_u64().unwrap_or(0) as u32;
        let preroll_ms = self.plan["prerollMs"].as_u64().map(|ms| ms as u32);
        let made = tokio::spawn(async move {
            let obeys = plan["obeys"] == json!(true);
            let start = async {
                match &plan["start"] {
                    Value::Null => std::future::pending().await,
                    ms => wait(ms).await,
                }
            };
            tokio::select! {
                biased;
                () = cancel.cancelled(), if obeys => return Err(SpeechFail { status: Some(499) }),
                () = start => {}
            }
            if let Some(status) = plan.get("fail") {
                let status = status.as_u64().map(|s| s as u16);
                return Err(SpeechFail { status });
            }
            Ok(VoiceStream {
                rate,
                chunks: chunks(plan, cancel, obeys),
                pause_ms,
                preroll_ms,
            })
        });
        Box::pin(async move { made.await.unwrap() })
    }

    fn ahead(&self) -> usize {
        self.plan["ahead"].as_u64().unwrap_or(0) as usize
    }
    fn turn_ms(&self) -> Option<u64> {
        self.plan["turnMs"].as_u64()
    }
    fn vi_turn_ms(&self) -> Option<u64> {
        self.plan["viTurnMs"].as_u64()
    }
}

fn chunks(
    plan: Value,
    cancel: CancellationToken,
    obeys: bool,
) -> BoxStream<'static, Result<Bytes, SpeechError>> {
    stream::unfold(Some(0), move |i| {
        let (plan, cancel) = (plan.clone(), cancel.clone());
        async move {
            let i: usize = i?;
            let Some(chunk) = plan["chunks"].get(i) else {
                let status = plan.get("breaks")?.as_u64().unwrap() as u16;
                let stage = Stage::Tts;
                return Some((Err(SpeechError { status, stage }), None));
            };
            wait(&chunk[0]).await;
            if obeys && cancel.is_cancelled() {
                return None;
            }
            let size = chunk[1].as_u64().unwrap() as usize;
            let sound = vec![65 + (i % 26) as u8; size];
            Some((Ok(Bytes::from(sound)), Some(i + 1)))
        }
    })
    .boxed()
}

fn change(v: &Value) -> Option<PaceChange> {
    v.as_str().map(|s| match s {
        "slower" => PaceChange::Slower,
        "faster" => PaceChange::Faster,
        _ => panic!("{s}"),
    })
}

fn pace(v: &Value) -> Option<VoicePace> {
    v.as_str().map(|s| match s {
        "gentle" => VoicePace::Gentle,
        "quick" => VoicePace::Quick,
        _ => panic!("{s}"),
    })
}

fn heard_as(v: &Value) -> Vec<HeardAs> {
    let items = v.as_array().unwrap().iter();
    items
        .map(|h| HeardAs {
            heard: owned(&h["heard"]).unwrap(),
            meant: owned(&h["meant"]).unwrap(),
        })
        .collect()
}

fn event(ev: &Value) -> TutorEvent {
    match ev["kind"].as_str().unwrap() {
        "safety" => TutorEvent::Safety {
            harm: ev["harm"].as_bool().unwrap(),
        },
        "pace" => TutorEvent::Pace {
            change: change(&ev["change"]).unwrap(),
        },
        "say" => TutorEvent::Say {
            text: owned(&ev["text"]).unwrap(),
            vi: ev["lang"] == json!("vi"),
            help: ev["help"] == json!(true),
        },
        "spoken" => TutorEvent::Spoken {
            expect: owned(&ev["expect"]),
        },
        "final" => {
            let r = &ev["reply"];
            TutorEvent::Final {
                reply: TutorReply {
                    reply: owned(&r["reply"]).unwrap(),
                    support: owned(&r["support"]),
                    hint: owned(&r["hint"]).unwrap(),
                    hint_vi: owned(&r["hintVi"]).unwrap(),
                    expect: owned(&r["expect"]),
                    heard_as: heard_as(&r["heardAs"]),
                    safety: r["safety"].as_bool().unwrap(),
                    pace: change(&r["pace"]),
                },
                model: owned(&ev["model"]).unwrap(),
                calls: ev["calls"].as_u64().unwrap() as u32,
            }
        }
        kind => panic!("{kind}"),
    }
}

fn error(e: &Value) -> BrainError {
    BrainError {
        message: "x",
        calls: e["calls"].as_u64().map(|n| n as u32),
        safety: e["safety"] == json!(true),
        status: e["status"].as_u64().map(|n| n as u16),
    }
}

fn brain(
    script: &Value,
    stop: Option<CancellationToken>,
) -> BoxStream<'static, Result<TutorEvent, BrainError>> {
    let mut steps: VecDeque<_> = script["events"].as_array().unwrap().clone().into();
    let mut throws = script.get("throws").map(error);
    stream::unfold(false, move |over| {
        let step = steps.pop_front();
        let throws = if step.is_none() { throws.take() } else { None };
        let stop = stop.clone();
        async move {
            if over {
                return None;
            }
            let Some(step) = step else {
                return throws.map(|e| (Err(e), true));
            };
            match stop {
                None => wait(&step[0]).await,
                Some(stop) => {
                    let _ = stop.run_until_cancelled(wait(&step[0])).await;
                    if stop.is_cancelled() {
                        return Some((Err(error(&json!({ "status": 504 }))), true));
                    }
                }
            }
            Some((Ok(event(&step[1])), false))
        }
    })
    .boxed()
}

fn answer_json(a: &Answer) -> Value {
    let r = &a.reply;
    let mut reply = json!({
        "reply": r.reply, "hint": r.hint, "hintVi": r.hint_vi, "expect": r.expect,
        "heardAs": r.heard_as, "safety": r.safety, "pace": r.pace,
    });
    if let Some(support) = &r.support {
        reply["support"] = json!(support);
    }
    json!({ "reply": reply, "model": a.model, "calls": a.calls })
}

/// The lines of the concierge are its own; those of a turn go through it.
#[derive(Serialize)]
#[serde(untagged)]
enum Line {
    Turn(TurnLine),
    Other(Value),
}

impl From<TurnLine> for Line {
    fn from(line: TurnLine) -> Self {
        Self::Turn(line)
    }
}

/// The line as it goes out; long sound as its bytes and how often each comes.
fn wire(line: &Line) -> String {
    let Line::Turn(TurnLine::Pcm { part, rate, data }) = line else {
        return json::stringify(line).unwrap();
    };
    let sound = base64::decode_lenient(data);
    assert_eq!(*data, base64::encode(&sound));
    let data = if sound.len() <= 12 {
        data.clone()
    } else {
        let runs = sound.chunk_by(|a, b| a == b);
        let runs: Vec<_> = runs.map(|r| format!("{}x{}", r[0], r.len())).collect();
        runs.join(" ")
    };
    json::stringify(&TurnLine::Pcm {
        part: *part,
        rate: *rate,
        data,
    })
    .unwrap()
}

struct Running {
    lines: BoxStream<'static, Line>,
    stop: Arc<dyn Fn() + Send + Sync>,
    done: JoinHandle<()>,
}

impl From<TurnStream> for Running {
    fn from(t: TurnStream) -> Self {
        Self {
            lines: t.lines.map(Line::Turn).boxed(),
            stop: Arc::new(move || t.stop.stop()),
            done: t.done,
        }
    }
}

/// The voice alone, as the concierge uses it.
fn voice_alone(script: &Value, speak: Option<Arc<dyn Speaker>>, trace: &Trace) -> Running {
    let (q, lines) = line_queue::<Line>();
    let gone = CancellationToken::new();
    let stop = {
        let (q, gone) = (q.clone(), gone.clone());
        Arc::new(move || {
            gone.cancel();
            q.close();
        })
    };
    let (steps, trace) = (script["voice"].clone(), trace.clone());
    let done = tokio::spawn(async move {
        let voice = VoiceOf::new(q.clone(), speak, gone);
        for step in steps.as_array().unwrap() {
            wait(&step[0]).await;
            match step[1].as_str().unwrap() {
                "say" => {
                    let (vi, help) = (step[3] == json!(true), step[4] == json!(true));
                    let mut said = Said::from(step[2].as_str().unwrap());
                    (said.vi, said.help) = (vi, help);
                    voice.say(said);
                }
                "close" => voice.close(owned(&step[2])),
                "done" => {
                    voice.done().await;
                    trace.note(json!({ "done": [voice.reply_failed(), voice.drilled()] }));
                }
                "finish" => voice.finish().await,
                "end" => voice.end(),
                "push" => q.push(Line::Other(step[2].clone())),
                op => panic!("{op}"),
            }
        }
        q.close();
    });
    Running { lines, stop, done }
}

fn saved(r: &Value) -> SavedReply {
    SavedReply {
        seq: r["seq"].as_i64().unwrap() as i32,
        learner_text: owned(&r["learnerText"]).unwrap(),
        reply: owned(&r["reply"]).unwrap(),
        support: owned(&r["support"]),
        hint: owned(&r["hint"]).unwrap(),
        hint_vi: owned(&r["hintVi"]).unwrap(),
        expect: owned(&r["expect"]),
        heard_as: heard_as(&r["heardAs"]),
        seconds_left: r["secondsLeft"].as_i64().unwrap(),
        pace: pace(&r["pace"]),
    }
}

fn turn(
    rules: Rules,
    script: &Value,
    speak: Option<Arc<dyn Speaker>>,
    trace: &Trace,
) -> TurnStream {
    let stop_brain = (script["brainObeys"] == json!(true)).then(CancellationToken::new);
    if let Some(stop) = stop_brain.clone() {
        let trace = trace.clone();
        tokio::spawn(async move {
            stop.cancelled().await;
            trace.note(json!({ "stopBrain": true }));
        });
    }
    let stop_now = Arc::new(OnceLock::<StopHandle>::new());
    let save: Save = {
        let (script, trace, stop_now) = (script.clone(), trace.clone(), stop_now.clone());
        Box::new(move |a, gone| {
            async move {
                let how = &script["save"];
                trace.note(json!({ "save": answer_json(&a), "gone": gone.is_cancelled() }));
                if how["stops"] == json!(true) {
                    stop_now.get().unwrap().stop();
                }
                wait(&how["ms"]).await;
                let fails = how["fails"] == json!(true);
                trace.note(json!({ "saved": !fails, "gone": gone.is_cancelled() }));
                (!fails).then(|| SavedReply {
                    seq: 4,
                    learner_text: owned(&script["learner"]).unwrap(),
                    reply: a.reply.reply,
                    support: a.reply.support,
                    hint: a.reply.hint,
                    hint_vi: a.reply.hint_vi,
                    expect: owned(&how["expect"]).or(a.reply.expect),
                    heard_as: a.reply.heard_as,
                    seconds_left: 300,
                    pace: pace(&how["pace"]),
                })
            }
            .boxed()
        })
    };
    let give_up: GiveUp = {
        let (ms, trace) = (script["giveUpMs"].clone(), trace.clone());
        Box::new(move |e| {
            async move {
                trace.note(json!({ "giveUp": e.message }));
                wait(&ms).await;
            }
            .boxed()
        })
    };
    let drop_drill = script.get("dropMs").cloned().map(|ms| {
        let trace = trace.clone();
        let drop: DropDrill = Box::new(move || {
            async move {
                trace.note(json!({ "dropDrill": true }));
                wait(&ms).await;
            }
            .boxed()
        });
        drop
    });
    let on_pace = (script["noPace"] != json!(true)).then(|| {
        let trace = trace.clone();
        let told: OnPace = Box::new(move |change| trace.note(json!({ "pace": change })));
        told
    });
    let t = stream_with(
        rules,
        StreamTurnArgs {
            learner_text: owned(&script["learner"]).unwrap(),
            events: brain(script, stop_brain.clone()),
            speak,
            save,
            give_up,
            safety_line: owned(&script["safetyLine"]).unwrap(),
            safety_support: owned(&script["safetySupport"]),
            stop_brain,
            drop_drill,
            on_pace,
        },
    );
    stop_now.set(t.stop.clone()).unwrap();
    t
}

async fn play(rules: Rules, script: &Value) -> Vec<(u64, Value)> {
    let trace = Trace {
        start: Instant::now(),
        seen: Arc::default(),
    };
    let _log = tracing::subscriber::set_default(trace.clone());
    let speak = script["speaker"].is_object().then(|| {
        let speaker: Arc<dyn Speaker> = Arc::new(Fake {
            plan: script["speaker"].clone(),
            trace: trace.clone(),
        });
        speaker
    });
    let t: Running = if script["voice"].is_array() {
        voice_alone(script, speak, &trace)
    } else if script["replay"].is_object() {
        replay_with(rules, saved(&script["replay"]), speak).into()
    } else {
        turn(rules, script, speak, &trace).into()
    };
    let Running {
        mut lines,
        stop,
        done,
    } = t;
    let halt = {
        let trace = trace.clone();
        move || {
            trace.note(json!({ "stop": true }));
            stop();
        }
    };
    let (seen, stop_on, stop) = (trace.clone(), script["stopOn"].clone(), halt.clone());
    tokio::spawn(async move {
        while let Some(line) = lines.next().await {
            let line = wire(&line);
            seen.note(json!({ "line": line }));
            let line: Value = serde_json::from_str(&line).unwrap();
            if stop_on.is_object()
                && line["kind"] == stop_on["kind"]
                && line["part"] == stop_on["part"]
            {
                stop();
            }
        }
        seen.note(json!({ "over": true }));
    });
    let seen = trace.clone();
    tokio::spawn(async move {
        done.await.unwrap();
        seen.note(json!({ "finished": true }));
    });
    if let Some(at) = script["stopAt"].as_u64() {
        sleep_until(trace.start + Duration::from_millis(at)).await;
        halt();
    }
    // Longer than any scenario: the clock jumps.
    sleep(Duration::from_secs(3_600)).await;
    let seen = trace.seen.lock().unwrap();
    seen.clone()
}

async fn compare<'a>(rules: Rules, files: impl IntoIterator<Item = &'a str>) -> usize {
    let mut table = json!({ "parts": {}, "vi": {}, "spoken": {} });
    let mut scripts = Vec::new();
    for file in files {
        let mut lines = file
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap());
        for (rule, texts) in lines.next().unwrap().as_object().unwrap() {
            let into = table[rule].as_object_mut().unwrap();
            into.extend(texts.as_object().unwrap().clone());
        }
        scripts.extend(lines);
    }
    RECORDED.set(table);
    let mut wrong = Vec::new();
    for (n, script) in scripts.iter().enumerate() {
        let want: Vec<(u64, Value)> = serde_json::from_value(script["out"].clone()).unwrap();
        let (want, got) = (lanes(&want), lanes(&play(rules, &script["in"]).await));
        for lane in ["lines", "asks", "stops", "rest"] {
            let (got, want) = (json!(got.get(lane)), json!(want.get(lane)));
            if got != want {
                wrong.push(format!(
                    "{n} {lane}\n got {got}\nwant {want}\n  in {}",
                    script["in"]
                ));
            }
        }
    }
    let first = wrong.iter().take(3).cloned().collect::<Vec<_>>().join("\n");
    assert!(
        wrong.is_empty(),
        "{} wrong in {}: {first}",
        wrong.len(),
        scripts.len()
    );
    scripts.len()
}

#[tokio::test(start_paused = true)]
async fn answers_as_the_typescript_does() {
    assert!(compare(RECORDED_RULES, FILES).await > 80);
}

/// The first whole run with the rules of the other files, instead of their recorded answers.
#[tokio::test(start_paused = true)]
#[ignore = "needs reply_parts (shared:lib/classroom#4) and may_be_spoken (#1)"]
async fn answers_as_the_typescript_does_with_the_real_rules() {
    assert!(compare(RULES, FILES).await > 80);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs TURN_STREAM_FULL, the unpacked full recording of oracle/x.ts"]
async fn answers_as_the_typescript_does_in_the_full_recording() {
    let file = std::env::var("TURN_STREAM_FULL").expect("TURN_STREAM_FULL");
    let file = std::fs::read_to_string(file).unwrap();
    assert!(compare(RECORDED_RULES, [file.as_str()]).await > 5_000);
}

/// A turn that falls over still ends its lines and `done`, so no answer stays open.
#[tokio::test]
async fn a_turn_that_panics_still_ends() {
    let rules = Rules {
        reply_parts: |_| panic!("on purpose"),
        ..RECORDED_RULES
    };
    let reply = json!({
        "seq": 1, "learnerText": "a", "reply": "B.", "hint": "", "hintVi": "", "expect": null,
        "heardAs": [], "secondsLeft": 1,
    });
    let trace = Trace {
        start: Instant::now(),
        seen: Arc::default(),
    };
    let speak: Arc<dyn Speaker> = Arc::new(Fake {
        plan: json!({}),
        trace,
    });
    let t = replay_with(rules, saved(&reply), Some(speak));
    let lines: Vec<TurnLine> = t.lines.collect().await;
    assert!(matches!(lines[..], [TurnLine::Heard { .. }]));
    let _ = t.done.await;
}
