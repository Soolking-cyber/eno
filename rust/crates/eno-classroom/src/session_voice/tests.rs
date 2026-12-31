//! The scripts and their answers come from `oracle/x.ts`: the TypeScript on a clock of its own, every call, log line and answer with its time.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::*;
use crate::voices::{Accent, Gender};

/// `VOICES` as the scripts need it; `voices.rs` belongs to another unit.
fn voice(id: &str) -> &'static Voice {
    static VOICES: [Voice; 6] = [
        of("Harper", "Grace"),
        of("Trevor", "Shane"),
        of("Zoey", "Sloane"),
        of("Imogen", "Imogen"),
        of("Maeve", "Freya"),
        of("Toby", "Freddie"),
    ];
    const fn of(id: &'static str, soniox: &'static str) -> Voice {
        Voice {
            id,
            name: id,
            accent: Accent::Us,
            gender: Gender::F,
            young_learners: false,
            soniox,
        }
    }
    VOICES.iter().find(|v| v.id == id).unwrap_or(&VOICES[0])
}

fn pace(name: &str) -> VoicePace {
    match name {
        "slowest" => VoicePace::Slowest,
        "gentle" => VoicePace::Gentle,
        "natural" => VoicePace::Natural,
        "quick" => VoicePace::Quick,
        _ => panic!("{name}"),
    }
}

fn pace_name(pace: VoicePace) -> &'static str {
    match pace {
        VoicePace::Slowest => "slowest",
        VoicePace::Gentle => "gentle",
        VoicePace::Natural => "natural",
        VoicePace::Quick => "quick",
    }
}

fn style(s: &Value) -> VoiceStyle {
    VoiceStyle {
        pace: pace(s["pace"].as_str().unwrap()),
        loud: s["loud"].as_bool().unwrap(),
        gap_ms: s["gapMs"].as_u64().unwrap() as u32,
        pause_ms: s["pauseMs"].as_u64().unwrap() as u32,
        language: s["lang"].as_str().map(str::to_owned),
    }
}

fn opts(o: &Value) -> BoxOpts {
    BoxOpts {
        busy_retry: o["busyRetry"].as_bool(),
        guide: o["guide"] == true,
        first: o["first"] == true,
    }
}

/// What has happened, with its time.
#[derive(Clone)]
struct Trace {
    start: Instant,
    seen: Arc<Mutex<Vec<Value>>>,
}

impl Trace {
    fn note(&self, mut what: Value) {
        what["t"] = json!(self.start.elapsed().as_millis() as u64);
        self.seen.lock().unwrap().push(what);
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
        self.note(Value::Object(fields.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// The two engines, as their settings say at the moment of a call.
struct Fakes {
    set: Mutex<Value>,
    trace: Trace,
}

impl Fakes {
    fn get(&self, name: &str) -> Value {
        self.set.lock().unwrap()[name].clone()
    }
}

/// `ms` null is never. False when stopped.
async fn wait(ms: &Value, cancel: &CancellationToken) -> bool {
    if cancel.is_cancelled() {
        return false;
    }
    let done = async {
        match ms.as_u64() {
            Some(0) => {}
            Some(ms) => sleep(Duration::from_millis(ms)).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! { biased; () = done => true, () = cancel.cancelled() => false }
}

async fn work(
    ms: &Value,
    budget: Duration,
    late: u16,
    cancel: &CancellationToken,
    stopped: u16,
) -> Result<(), SpeechError> {
    let budget = budget.as_millis() as u64;
    let cut = ms.as_u64().is_none_or(|ms| ms >= budget);
    let ms = if cut { json!(budget) } else { ms.clone() };
    if !wait(&ms, cancel).await {
        return Err(no_voice(stopped));
    }
    if cut { Err(no_voice(late)) } else { Ok(()) }
}

fn refusal(of: &Value) -> Result<(), SpeechError> {
    of.as_u64().map_or(Ok(()), |s| Err(no_voice(s as u16)))
}

/// Says when a box stream that was read is let go, by its end or by its reader.
struct Open(Option<Trace>);

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(trace) = &self.0 {
            trace.note(json!({ "closed": 1 }));
        }
    }
}

fn chunks(
    b: Value,
    cancel: CancellationToken,
    trace: Option<Trace>,
) -> futures_util::stream::BoxStream<'static, Result<Bytes, SpeechError>> {
    let n = b["n"].as_u64().unwrap();
    stream::unfold((0, None), move |(i, open)| {
        let (b, cancel, trace) = (b.clone(), cancel.clone(), trace.clone());
        async move {
            let open = open.unwrap_or_else(|| Open(trace));
            if i > n {
                return None;
            }
            if i < n {
                let ms = if i == 0 { &b["first"] } else { &b["gap"] };
                let chunk = Bytes::from(vec![0; i as usize + 1]);
                return wait(ms, &cancel)
                    .await
                    .then_some((Ok(chunk), (i + 1, Some(open))));
            }
            if n == 0 {
                wait(&b["first"], &cancel).await;
            }
            let e = refusal(&b["tail"]).err()?;
            Some((Err(e), (n + 1, Some(open))))
        }
    })
    .boxed()
}

impl Engines for Fakes {
    fn voice(&self, id: &str) -> &'static Voice {
        voice(id)
    }
    fn soniox_set_up(&self) -> bool {
        self.get("soniox") == true
    }
    fn box_config(&self) -> Option<LocalSpeechConfig> {
        (self.get("box") == true).then(|| LocalSpeechConfig {
            url: "http://box".to_owned(),
            key: "k".to_owned(),
        })
    }
    fn soniox_stream<'a>(
        &'a self,
        _: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        first_sound: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        Box::pin(async move {
            let (c, bad) = (self.get("ss"), self.get("bad"));
            let budget = first_sound.map(|d| d.as_millis() as u64);
            self.trace.note(json!({ "call": "ss", "voice": voice, "lang": lang_of(style), "pace": pace_name(style.pace), "budget": budget }));
            if cancel.is_cancelled() {
                return Err(no_voice(499));
            }
            let budget = first_sound.unwrap_or(soniox_tts::TTS_BUDGET);
            work(&c["ms"], budget, 504, &cancel, 499).await?;
            if bad["voice"] == voice {
                refusal(&bad["status"])?;
            }
            refusal(&c["fail"])?;
            Ok(VoiceStream {
                rate: 24_000.0,
                chunks: chunks(json!({ "first": 0, "n": 1 }), cancel, None),
                pause_ms: style.pause_ms,
                preroll_ms: None,
            })
        })
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        budget: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        Box::pin(async move {
            let (c, bad) = (self.get("sl"), self.get("bad"));
            self.trace.note(json!({ "call": "sl", "voice": voice, "lang": lang_of(style), "pace": pace_name(style.pace), "budget": budget.as_millis() as u64 }));
            work(&c["ms"], budget, 504, &CancellationToken::new(), 0).await?;
            if bad["voice"] == voice {
                refusal(&bad["status"])?;
            }
            refusal(&c["fail"])?;
            Ok(Bytes::from(format!("soniox:{voice}:{text}")))
        })
    }
    fn box_stream<'a>(
        &'a self,
        cfg: &'a LocalSpeechConfig,
        _: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        cancel: CancellationToken,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        Box::pin(async move {
            assert_eq!(cfg.url, "http://box");
            let c = self.get("bs");
            let lacks = self
                .get("lacks")
                .as_array()
                .unwrap()
                .contains(&json!(lang_of(style)));
            self.trace.note(json!({ "call": "bs", "voice": voice, "lang": lang_of(style), "pace": pace_name(style.pace), "retry": opts.busy_retry, "guide": opts.guide }));
            if cancel.is_cancelled() {
                return Err(no_voice(502));
            }
            work(&c["ms"], Duration::from_secs(10), 502, &cancel, 502).await?;
            if lacks {
                return Err(no_voice(404));
            }
            refusal(&c["fail"])?;
            Ok(VoiceStream {
                rate: 24_000.0,
                chunks: chunks(c, cancel, Some(self.trace.clone())),
                pause_ms: style.pause_ms,
                preroll_ms: None,
            })
        })
    }
    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        opts: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        Box::pin(async move {
            let c = self.get("bl");
            let lacks = self
                .get("lacks")
                .as_array()
                .unwrap()
                .contains(&json!(lang_of(style)));
            self.trace.note(json!({ "call": "bl", "voice": voice, "lang": lang_of(style), "pace": pace_name(style.pace), "retry": opts.busy_retry, "guide": opts.guide }));
            assert_ne!(c["fail"], "panic");
            let never = CancellationToken::new();
            work(&c["ms"], Duration::from_secs(10), 502, &never, 0).await?;
            if lacks {
                return Err(no_voice(404));
            }
            refusal(&c["fail"])?;
            Ok(Bytes::from(format!("box:{voice}:{text}")))
        })
    }
}

#[derive(Deserialize)]
struct Script {
    name: String,
    end: u64,
    steps: Vec<Value>,
    trace: Vec<Value>,
}

struct Scene {
    voices: SessionVoice,
    fakes: Arc<Fakes>,
    trace: Trace,
}

fn set_up() -> Scene {
    let trace = Trace {
        start: Instant::now(),
        seen: Arc::default(),
    };
    let set = json!({ "soniox": true, "box": true, "ss": { "ms": 0 }, "sl": { "ms": 0 }, "bs": { "ms": 0, "first": 0, "n": 2, "gap": 0 },
        "bl": { "ms": 0 }, "bad": null, "lacks": [] });
    let fakes = Arc::new(Fakes {
        set: Mutex::new(set),
        trace: trace.clone(),
    });
    Scene {
        voices: SessionVoice::with(fakes.clone()),
        fakes,
        trace,
    }
}

impl Fakes {
    fn change(&self, to: &Value) {
        let mut set = self.set.lock().unwrap();
        for (name, value) in to.as_object().unwrap() {
            set[name.as_str()] = value.clone();
        }
    }
}

/// Lets every task that can run do so.
async fn settle() {
    for _ in 0..40 {
        tokio::task::yield_now().await;
    }
}

async fn read(
    trace: &Trace,
    id: &Value,
    voiced: Result<VoiceStream, SpeechFail>,
    limit: Option<u64>,
) {
    let mut v = match voiced {
        Ok(v) => v,
        Err(e) => return trace.note(json!({ "op": id, "err": e.status })),
    };
    trace.note(
        json!({ "op": id, "rate": v.rate as u64, "pause": v.pause_ms, "hold": v.preroll_ms }),
    );
    let mut got = Vec::new();
    while limit.is_none_or(|limit| (got.len() as u64) < limit) {
        match v.chunks.next().await {
            Some(Ok(chunk)) => got.push(chunk.len()),
            Some(Err(e)) => {
                drop(v);
                return trace.note(json!({ "op": id, "read": got, "err": e.status }));
            }
            None => break,
        }
    }
    drop(v);
    trace.note(json!({ "op": id, "read": got }));
}

async fn play(script: &Script) -> Vec<Value> {
    let Scene {
        voices,
        fakes,
        trace,
    } = set_up();
    let log = tracing::subscriber::set_default(trace.clone());
    let mut speakers: HashMap<String, Arc<dyn Speaker>> = HashMap::new();
    let mut styles: HashMap<String, Arc<Mutex<VoiceStyle>>> = HashMap::new();
    let start = trace.start;
    for step in script.steps.clone() {
        tokio::time::sleep_until(start + Duration::from_millis(step["at"].as_u64().unwrap())).await;
        let sp = step["sp"].as_str().unwrap_or_default().to_owned();
        let tutor = step["voice"]["stock"].as_str().map(|stock| TutorVoice {
            stock: stock.to_owned(),
            own: step["voice"]["own"].as_str().map(str::to_owned),
        });
        let who = match &tutor {
            Some(tutor) => VoiceRef::Tutor(tutor),
            None => VoiceRef::Id(step["voice"].as_str().unwrap_or_default()),
        };
        let text = step["text"].as_str().unwrap_or_default();
        match step["do"].as_str().unwrap() {
            "set" => fakes.change(&step["set"]),
            "style" => *styles[&sp].lock().unwrap() = style(&step["style"]),
            "speaker" => {
                let now = Arc::new(Mutex::new(style(&step["style"])));
                styles.insert(sp.clone(), now.clone());
                let read: StyleFn = Arc::new(move || now.lock().unwrap().clone());
                let got = voices.speaker_for(who, read, opts(&step["opts"]));
                let waits = got.as_ref().map(|got| [got.turn_ms(), got.vi_turn_ms()]);
                trace.note(json!({ "speaker": sp, "got": waits }));
                match got {
                    Some(got) => speakers.insert(sp, got),
                    None => speakers.remove(&sp),
                };
            }
            "ahead" => {
                let ahead = speakers.get(&sp).map(|sp| sp.ahead());
                trace.note(json!({ "sp": sp, "ahead": ahead }));
            }
            "say" => {
                let Some(speaker) = speakers.get(&sp) else {
                    continue;
                };
                let (cancel, stop) = (CancellationToken::new(), step["stop"].as_u64());
                match stop {
                    Some(0) => cancel.cancel(),
                    Some(ms) => {
                        let cancel = cancel.clone();
                        tokio::spawn(async move {
                            sleep(Duration::from_millis(ms)).await;
                            cancel.cancel();
                        });
                    }
                    None => {}
                }
                let o = SpeakOpts {
                    ahead: step["o"]["ahead"] == true,
                    boxed: step["o"]["box"] == true,
                    vi: step["o"]["lang"] == "vi",
                };
                let voiced = speaker.speak(text.to_owned(), cancel, o);
                let trace = trace.clone();
                tokio::spawn(async move {
                    read(&trace, &step["id"], voiced.await, step["read"].as_u64()).await;
                });
            }
            "line" => {
                let (voices, trace, step) = (voices.clone(), trace.clone(), step.clone());
                let (tutor, text) = (tutor.clone(), text.to_owned());
                tokio::spawn(async move {
                    let who = match &tutor {
                        Some(tutor) => VoiceRef::Tutor(tutor),
                        None => VoiceRef::Id(step["voice"].as_str().unwrap()),
                    };
                    let wait = Duration::from_millis(step["wait"].as_u64().unwrap_or(LINE_MAKE_MS));
                    let (style, opts) = (style(&step["style"]), opts(&step["opts"]));
                    let line = voices.speak_line(&text, who, &style, wait, opts).await;
                    trace.note(match line {
                        Ok(audio) => json!({ "op": step["id"], "audio": audio }),
                        Err(e) => json!({ "op": step["id"], "err": e.status }),
                    });
                });
            }
            "warm" => voices.warm_line(text, who, &style(&step["style"]), opts(&step["opts"])),
            "forget" => voices.forget_voice_lines(step["own"].as_str().unwrap()),
            other => panic!("{other}"),
        }
        settle().await;
    }
    tokio::time::sleep_until(start + Duration::from_millis(script.end)).await;
    settle().await;
    drop(log);
    trace.seen.lock().unwrap().clone()
}

/// By time, then by text: two waiters of one line may be told in either order within a millisecond.
fn in_order(mut trace: Vec<Value>) -> Vec<Value> {
    trace.sort_by_cached_key(|e| (e["t"].as_u64(), sorted(e).to_string()));
    trace.iter().map(sorted).collect()
}

fn sorted(e: &Value) -> Value {
    let mut fields: Vec<_> = e.as_object().unwrap().clone().into_iter().collect();
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    Value::Object(fields.into_iter().collect())
}

/// The names of the scripts that went another way.
fn compare(scripts: &str) -> usize {
    let mut seen = 0;
    let mut wrong = Vec::new();
    for line in scripts.lines() {
        let script: Script = serde_json::from_str(line).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let ours = in_order(runtime.block_on(play(&script)));
        let theirs = in_order(script.trace.clone());
        if ours != theirs {
            let at = ours.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
            wrong.push(format!(
                "{}: ours {:?}\n  theirs {:?}",
                script.name,
                ours.get(at).map(Value::to_string),
                theirs.get(at).map(Value::to_string)
            ));
        }
        seen += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {seen}:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(12)].join("\n")
    );
    seen
}

#[test]
fn speaks_as_the_typescript_does() {
    let files = [
        include_str!("../../tests/fixtures/session_voice_1.jsonl"),
        include_str!("../../tests/fixtures/session_voice_2.jsonl"),
        include_str!("../../tests/fixtures/session_voice_3.jsonl"),
    ];
    assert_eq!(files.map(compare).iter().sum::<usize>(), 50);
}

#[test]
fn speaks_as_the_typescript_does_in_random_sessions() {
    assert!(compare(include_str!("../../tests/fixtures/session_voice_4.jsonl")) > 10);
}

/// The full recording: `gzip -dc oracle/full/session_voice.jsonl.gz > x && SESSION_VOICE_FULL=x cargo test … -- --ignored`.
#[test]
#[ignore = "needs the full recording"]
fn speaks_as_the_typescript_does_in_the_full_recording() {
    let file = std::env::var("SESSION_VOICE_FULL").expect("SESSION_VOICE_FULL names the recording");
    assert!(compare(&std::fs::read_to_string(file).unwrap()) > 1_000);
}

fn natural() -> VoiceStyle {
    VoiceStyle {
        pace: VoicePace::Natural,
        loud: false,
        gap_ms: 120,
        pause_ms: 0,
        language: None,
    }
}

fn calls(trace: &Trace) -> Vec<String> {
    let seen = trace.seen.lock().unwrap();
    let named = seen
        .iter()
        .filter_map(|e| Some((e["call"].as_str()?, e["voice"].as_str()?)));
    named
        .map(|(call, voice)| format!("{call}:{voice}"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_caller_who_leaves_does_not_stop_the_count_of_a_failure() {
    let Scene {
        voices,
        fakes,
        trace,
    } = set_up();
    fakes.change(&json!({ "ss": { "ms": 100, "fail": 402 }, "sl": { "ms": 100, "fail": 402 } }));
    let speaker = voices
        .speaker_for(
            VoiceRef::Id("Harper"),
            Arc::new(natural),
            BoxOpts::default(),
        )
        .unwrap();
    // Never even polled: a line starts with the call.
    drop(speaker.speak(
        "Hi.".to_owned(),
        CancellationToken::new(),
        SpeakOpts::default(),
    ));
    sleep(Duration::from_millis(200)).await;
    assert_eq!(calls(&trace), ["ss:Grace", "bs:Harper"]);
    assert_eq!(speaker.ahead(), 0);

    sleep(SONIOX_REST).await;
    assert_eq!(speaker.ahead(), SONIOX_AHEAD);
    let style = natural();
    let line = voices.speak_line(
        "Hi.",
        VoiceRef::Id("Harper"),
        &style,
        LINE_MAKE,
        BoxOpts::default(),
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), line)
            .await
            .is_err()
    );
    sleep(Duration::from_millis(100)).await;
    assert_eq!(speaker.ahead(), 0);
    assert_eq!(calls(&trace)[2..], ["sl:Grace", "bl:Harper"]);
}

#[tokio::test(start_paused = true)]
async fn an_engine_that_panics_is_a_failure_and_its_line_is_not_kept() {
    let Scene {
        voices,
        fakes,
        trace,
    } = set_up();
    fakes.change(&json!({ "soniox": false, "bl": { "ms": 0, "fail": "panic" } }));
    let first = BoxOpts {
        busy_retry: Some(false),
        guide: false,
        first: true,
    };
    let (style, wait) = (natural(), Duration::from_millis(2_500));
    let line = voices.speak_line("Hi.", VoiceRef::Id("Zoey"), &style, wait, first);
    assert_eq!(line.await, Err(no_voice(503)));
    fakes.change(&json!({ "bl": { "ms": 0 } }));
    sleep(BOX_REST).await;
    let line = voices.speak_line("Hi.", VoiceRef::Id("Zoey"), &style, wait, first);
    assert_eq!(line.await.unwrap(), "Ym94OlpvZXk6SGku");
    assert_eq!(calls(&trace), ["bl:Zoey", "bl:Zoey"]);
}

/// Words of a learner do not stay in memory after their time, asked for again or not.
#[tokio::test(start_paused = true)]
async fn a_line_is_let_go_after_ten_minutes() {
    let Scene { voices, .. } = set_up();
    let style = natural();
    voices.warm_line("Hi.", VoiceRef::Id("Harper"), &style, BoxOpts::default());
    sleep(LINE_KEEP - Duration::from_millis(5)).await;
    assert_eq!(voices.state().lines.len(), 1);
    sleep(Duration::from_millis(10)).await;
    assert_eq!(voices.state().lines.len(), 0);
}

/// What a call has done when it returns, before any task runs; `oracle/at_call.ts` prints the same of the TypeScript.
#[tokio::test(start_paused = true)]
async fn a_line_starts_inside_the_call() {
    let Scene {
        voices,
        fakes,
        trace,
    } = set_up();
    let say = |speaker: &Arc<dyn Speaker>, opts| {
        drop(speaker.speak("Hi.".to_owned(), CancellationToken::new(), opts));
    };
    let asked = |trace: &Trace| {
        let seen = std::mem::take(&mut *trace.seen.lock().unwrap());
        let calls = seen.iter().filter(|e| e["call"].is_string());
        calls
            .map(|e| ["call", "voice", "pace"].map(|k| e[k].as_str().unwrap().to_owned()))
            .map(|call| call.join(":"))
            .collect::<Vec<_>>()
    };

    // Two sentences ahead: asked for in their order, each in the style of its moment.
    let now = Arc::new(Mutex::new(natural()));
    let read = now.clone();
    let lesson = voices.speaker_for(
        VoiceRef::Id("Harper"),
        Arc::new(move || read.lock().unwrap().clone()),
        BoxOpts::default(),
    );
    let lesson = lesson.unwrap();
    let ahead = SpeakOpts {
        ahead: true,
        ..SpeakOpts::default()
    };
    say(&lesson, ahead);
    now.lock().unwrap().pace = VoicePace::Gentle;
    say(&lesson, ahead);
    assert_eq!(asked(&trace), ["ss:Grace:natural", "ss:Grace:gentle"]);

    let first = BoxOpts {
        busy_retry: None,
        guide: false,
        first: true,
    };
    voices.warm_line(
        "Hi.",
        VoiceRef::Id("Harper"),
        &natural(),
        BoxOpts::default(),
    );
    voices.warm_line("Hi.", VoiceRef::Id("Zoey"), &natural(), first);
    assert_eq!(asked(&trace), ["sl:Grace:natural", "bl:Zoey:natural"]);

    // The box is down and rests: the next reply is on Soniox from its first line on, and its next lines are made ahead.
    fakes.change(&json!({ "bs": { "ms": 0, "fail": 502 } }));
    let guide = || {
        let speaker = voices.speaker_for(VoiceRef::Id("Zoey"), Arc::new(natural), first);
        speaker.unwrap()
    };
    say(&guide(), SpeakOpts::default());
    settle().await;
    asked(&trace);
    let guide = guide();
    assert_eq!(guide.ahead(), 0);
    say(&guide, SpeakOpts::default());
    assert_eq!(guide.ahead(), SONIOX_AHEAD);
    assert_eq!(asked(&trace), ["ss:Sloane:natural"]);
}

/// The mascot's voice: Soniox first in Vietnamese too, the box behind it, and slow lines of the guide rest nothing for the lessons.
#[tokio::test(start_paused = true)]
async fn the_guide_is_soniox_first_with_the_box_behind() {
    let Scene {
        voices,
        fakes,
        trace,
    } = set_up();
    let guide = BoxOpts {
        busy_retry: Some(false),
        guide: true,
        first: false,
    };
    let mascot = VoiceRef::Voice(&crate::voices::MASCOT_VOICE);
    let vi = || VoiceStyle {
        language: Some("vi".to_owned()),
        ..natural()
    };
    let say = async || {
        let speaker = voices.speaker_for(mascot, Arc::new(vi), guide).unwrap();
        speaker
            .speak(
                "Chào.".to_owned(),
                CancellationToken::new(),
                SpeakOpts::default(),
            )
            .await
    };
    assert_eq!(say().await.unwrap().preroll_ms, None);
    assert_eq!(calls(&trace), ["ss:Rina"]);
    fakes.change(&json!({ "ss": { "ms": 0, "fail": 504 } }));
    for _ in 0..3 {
        assert_eq!(say().await.unwrap().preroll_ms, Some(VI_PREROLL_MS));
    }
    assert!(voices.soniox_up());
    // One voice an answer: the box said a sentence, so it says the rest of that reply; the next reply is Rina's again.
    let one = |speaker: &Arc<dyn Speaker>, opts: SpeakOpts| {
        speaker.speak("Chào.".to_owned(), CancellationToken::new(), opts)
    };
    let reply = voices.speaker_for(mascot, Arc::new(vi), guide).unwrap();
    assert_eq!((reply.ahead(), reply.boxed()), (SONIOX_AHEAD, false));
    let first = one(&reply, SpeakOpts::default()).await.unwrap();
    assert!(!reply.boxed(), "not a sound yet");
    assert!(first.chunks.count().await > 0);
    fakes.change(&json!({ "ss": { "ms": 0 } }));
    assert_eq!((reply.ahead(), reply.boxed()), (0, true));
    let rest = one(&reply, SpeakOpts::default()).await.unwrap();
    assert_eq!(rest.preroll_ms, Some(VI_PREROLL_MS));
    let ahead = SpeakOpts {
        ahead: true,
        ..SpeakOpts::default()
    };
    assert!(one(&reply, ahead).await.is_err());
    assert_eq!(say().await.unwrap().preroll_ms, None);
    // A lesson's Vietnamese still has no box.
    fakes.change(&json!({ "ss": { "ms": 0, "fail": 504 } }));
    let lesson = voices.speaker_for(mascot, Arc::new(vi), BoxOpts::default());
    let line = lesson.unwrap().speak(
        "Chào.".to_owned(),
        CancellationToken::new(),
        SpeakOpts::default(),
    );
    assert!(line.await.is_err());
}
