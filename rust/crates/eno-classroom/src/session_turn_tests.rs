//! The scenarios of `oracle/turns.ts`, recorded from the TypeScript on equal rows, played on a throwaway database; `stt_grant.rs` is in them,
//! too. The brain, the voice, Azure and the alert mail are stand-ins, Soniox is a server on this machine.
//!
//! `CLASSROOM_5_DB="$(fleetdb area-classroom-5)"`: it is emptied. One test at a time: `--test-threads=1`. `CLASSROOM_5_FULL`: the file of the
//! whole recording in place of the kept part. `CLASSROOM_5_APP_DB`: the address with the login of the service.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::VecDeque;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use futures_util::stream;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::azure_speech::{SpeechError, Stage};
use crate::pace::PaceChange;
use crate::soniox::SonioxConfig;
use crate::soniox_tts::VoiceStream;
use crate::stt_grant;
use crate::turn_stream::{SpeakOpts, SpeechFail};
use crate::tutor_ai::TutorReply;
use crate::wav::encode_wav;

/// The log is caught here.
static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// The message of an error holds Prisma's own words in TypeScript: only that there was one is compared, and its context.
pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
    LOG.lock().unwrap().push(json!(["error", context]));
}

pub(crate) fn log_warn(said: &str, context: Map<String, Value>) {
    LOG.lock().unwrap().push(json!(["warn", said, context]));
}

type Kept = Arc<Mutex<Vec<Value>>>;

/// A server on this machine that gives `answer` and keeps every question.
pub(crate) async fn server(answer: Arc<Mutex<(u64, String)>>) -> (String, Kept) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Kept::default();
    let keep = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut heard = Vec::new();
            let ask = loop {
                assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
                let text = String::from_utf8_lossy(&heard).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let mut lines = head.lines();
                let mut first = lines.next().unwrap().split(' ');
                let mut ask = Map::new();
                ask.insert("method".into(), json!(first.next()));
                ask.insert("path".into(), json!(first.next()));
                for line in lines {
                    let (name, value) = line.split_once(": ").unwrap();
                    ask.insert(name.to_lowercase(), json!(value));
                }
                let size = ask["content-length"].as_str().unwrap();
                if body.len() >= size.parse().unwrap() {
                    ask.insert("body".into(), json!(body));
                    break ask;
                }
            };
            keep.lock().unwrap().push(Value::Object(ask));
            let (status, body) = answer.lock().unwrap().clone();
            let size = body.len();
            let away = if (300..400).contains(&status) {
                "location: http://127.0.0.1:9/\r\n"
            } else {
                ""
            };
            let answer = format!(
                "HTTP/1.1 {status} X\r\n{away}content-length: {size}\r\nconnection: close\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (url, asked)
}

fn url() -> String {
    let url = std::env::var("CLASSROOM_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

async fn raw(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

fn cx(server: &str, set: &[(&str, &str)]) -> Cx {
    let config = match std::env::var("CLASSROOM_5_APP_DB") {
        Ok(app) => {
            assert!(app.contains("@127.0.0.1:5571/eno_gate_u_"));
            DbConfig::new(&app).unwrap()
        }
        Err(_) => DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off),
    };
    let set = set.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[server]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(set)),
    }
}

/// What the stand-ins were asked, under the names of the recording.
#[derive(Default)]
struct Seen {
    scored: Vec<Value>,
    alerts: Vec<Value>,
    voices: Vec<Value>,
    spoken: Vec<Value>,
    ctx: Option<Value>,
}

#[derive(Clone)]
struct Fake {
    step: Arc<Value>,
    seen: Arc<Mutex<Seen>>,
    /// With `hold` in the step, no voice sounds before this.
    let_go: CancellationToken,
}

impl Fake {
    fn new(step: &Value) -> Self {
        Self {
            step: Arc::new(step.clone()),
            seen: Arc::default(),
            let_go: CancellationToken::new(),
        }
    }
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn change_of(value: &Value) -> Option<PaceChange> {
    serde_json::from_value(value.clone()).unwrap()
}

fn event_of(e: &Value) -> TutorEvent {
    match e["kind"].as_str().unwrap() {
        "safety" => TutorEvent::Safety {
            harm: e["harm"] == true,
        },
        "pace" => TutorEvent::Pace {
            change: change_of(&e["change"]).unwrap(),
        },
        "say" => TutorEvent::Say {
            text: text_of(&e["text"]),
            vi: e.get("lang").is_some(),
            help: e.get("help").is_some(),
        },
        "spoken" => TutorEvent::Spoken {
            expect: e["expect"].as_str().map(str::to_owned),
        },
        _ => {
            let r = &e["reply"];
            TutorEvent::Final {
                reply: TutorReply {
                    reply: text_of(&r["reply"]),
                    support: r.get("support").map(text_of),
                    hint: text_of(&r["hint"]),
                    hint_vi: text_of(&r["hintVi"]),
                    expect: r["expect"].as_str().map(str::to_owned),
                    heard_as: heard_as(&r["heardAs"]),
                    safety: r["safety"] == true,
                    pace: change_of(&r["pace"]),
                },
                model: text_of(&e["model"]),
                calls: e["calls"].as_u64().unwrap() as u32,
            }
        }
    }
}

fn band_word(band: AgeBand) -> &'static str {
    match band {
        AgeBand::ChildYoung => "child-young",
        AgeBand::Child => "child",
        AgeBand::Teen => "teen",
        AgeBand::Adult => "adult",
    }
}

fn context_as_json(c: &TutorContext) -> Value {
    let line = |l: &HistoryLine| {
        let who = match l.who {
            Who::Learner => "learner",
            Who::Avatar => "avatar",
        };
        let mut line = json!({ "who": who, "text": l.text });
        if let Some(support) = &l.support {
            line["support"] = json!(support);
        }
        line
    };
    let f = &c.focus;
    let focus = json!({ "goals": f.goals, "focusWords": f.focus_words, "recycle": f.recycle, "drill": f.drill });
    json!({
        "avatarName": c.avatar_name, "persona": c.persona, "level": c.level, "band": band_word(c.band),
        "strictness": c.strictness.as_str(), "focusNote": c.focus_note, "plan": { "brief": c.plan_brief, "focus": focus },
        "workingOn": c.working_on, "history": c.history.iter().map(line).collect::<Vec<_>>(), "learnerText": c.learner_text,
        "secondsLeft": c.seconds_left, "drillLeft": c.drill_left,
        "pace": { "now": c.pace.now, "slower": c.pace.slower, "faster": c.pace.faster },
    })
}

fn failed(status: Option<u16>, calls: Option<u32>, safety: bool) -> BrainError {
    BrainError {
        message: "x",
        calls,
        safety,
        status,
    }
}

fn status_of(value: &Value) -> Option<u16> {
    value.as_u64().map(|status| status as u16)
}

async fn next_event(
    e: &Value,
    cancel: &CancellationToken,
) -> Option<Result<TutorEvent, BrainError>> {
    // As a brain that takes its time: the voice and the page act on one event before the next.
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    if let Some(sql) = e.get("sql") {
        let mut admin = PgConnection::connect(&url()).await.unwrap();
        raw(&mut admin, sql.as_str().unwrap()).await;
        return None;
    }
    if e.get("wait").is_some() {
        cancel.cancelled().await;
        return Some(Err(failed(Some(504), Some(1), false)));
    }
    if let Some(t) = e.get("throws") {
        let calls = t.get("calls").and_then(Value::as_u64);
        let calls = calls.map(|calls| calls as u32);
        let safety = t.get("safety").is_some();
        return Some(Err(failed(status_of(&t["status"]), calls, safety)));
    }
    Some(Ok(event_of(e)))
}

struct Mouth {
    fake: Fake,
    style: StyleFn,
}

impl Speaker for Mouth {
    fn speak(
        &self,
        text: String,
        _: CancellationToken,
        _: SpeakOpts,
    ) -> BoxFuture<'static, Result<VoiceStream, SpeechFail>> {
        let spoken = json!([text, (self.style)()]);
        self.fake.seen.lock().unwrap().spoken.push(spoken);
        let silent = self.fake.step.get("failVoice").and_then(Value::as_array);
        let fails = silent.is_some_and(|texts| texts.iter().any(|t| *t == text));
        let held = self.fake.step.get("hold").is_some();
        let let_go = self.fake.let_go.clone();
        Box::pin(async move {
            if held {
                let_go.cancelled().await;
            }
            // So that a page that leaves at the words has left before the sound.
            for _ in 0..5 {
                tokio::task::yield_now().await;
            }
            if fails {
                return Err(SpeechFail { status: Some(502) });
            }
            let sound = Ok::<_, SpeechError>(Bytes::from_static(&[0; 4]));
            Ok(VoiceStream {
                rate: 24_000.0,
                chunks: stream::iter([sound]).boxed(),
                pause_ms: 0,
                preroll_ms: None,
            })
        })
    }
}

impl Outside for Fake {
    fn brain(&self) -> Option<Brain> {
        if self.step.get("noBrain").is_some() {
            return None;
        }
        let events = self.step.get("brain").and_then(Value::as_array).cloned();
        let events = VecDeque::from(events.unwrap_or_default());
        let (seen, stops) = (self.seen.clone(), self.step.get("stop").is_some());
        Some(Box::new(move |context, cancel| {
            seen.lock().unwrap().ctx = Some(context_as_json(&context));
            stream::unfold((events, cancel), move |(mut events, cancel)| async move {
                loop {
                    let event = events.pop_front()?;
                    if let Some(event) = next_event(&event, &cancel).await {
                        assert!(stops || !cancel.is_cancelled(), "the brain was stopped");
                        if event.is_err() {
                            events.clear();
                        }
                        return Some((event, (events, cancel)));
                    }
                }
            })
            .boxed()
        }))
    }

    fn speaker(&self, voice: &TutorVoice, style: StyleFn) -> Option<Arc<dyn Speaker>> {
        let asked = json!([{ "stock": voice.stock, "own": voice.own }, style()]);
        self.seen.lock().unwrap().voices.push(asked);
        if self.step.get("noVoice").is_some() {
            return None;
        }
        let fake = self.clone();
        Some(Arc::new(Mouth { fake, style }))
    }

    fn scorer(&self) -> Option<SpeechConfig> {
        self.step["azure"].is_object().then(|| SpeechConfig {
            key: "k".into(),
            region: "r".into(),
        })
    }

    fn score(
        &self,
        _: SpeechConfig,
        clip: Bytes,
        reference: String,
    ) -> BoxFuture<'static, Result<PronResult, Option<u16>>> {
        let asked = json!([reference, clip.len()]);
        self.seen.lock().unwrap().scored.push(asked);
        let azure = &self.step["azure"];
        let scored = match azure.get("status") {
            Some(status) => Err(status_of(status)),
            None => Ok(serde_json::from_value(azure.clone()).unwrap()),
        };
        Box::pin(async move { scored })
    }

    fn alert(&self, session_id: String) -> BoxFuture<'static, ()> {
        // When it is run, not when it is made.
        let seen = self.seen.clone();
        Box::pin(async move { seen.lock().unwrap().alerts.push(json!(session_id)) })
    }
}

struct Bench {
    admin: PgConnection,
    head: Value,
    start: DbTime,
    soniox: Arc<Mutex<(u64, String)>>,
    asked: Kept,
    server: &'static str,
}

/// `@n`: n ms after the start.
fn dated(value: &Value, start: DbTime) -> Value {
    let ms = value.as_str().and_then(|text| text.strip_prefix('@'));
    match ms.and_then(|ms| ms.parse::<i64>().ok()) {
        Some(ms) => json!(
            DbTime::from_millis(start.millis() + ms)
                .unwrap()
                .to_string()
        ),
        None => value.clone(),
    }
}

impl Bench {
    async fn new(head: &str) -> Self {
        let soniox = Arc::new(Mutex::new((200, String::new())));
        let (server, asked) = server(soniox.clone()).await;
        Self {
            admin: PgConnection::connect(&url()).await.unwrap(),
            head: js_compat::json::parse(head).unwrap(),
            start: DbTime::now(),
            soniox,
            asked,
            server: server.leak(),
        }
    }

    async fn fill(&mut self, scenario: &Value) {
        self.start = DbTime::now();
        raw(&mut self.admin, "SET session_replication_role = replica").await;
        let clear = text_of(&self.head["clear"]);
        raw(&mut self.admin, &clear).await;
        let base = self.head["base"].as_object().unwrap().clone();
        for (table, rows) in &base {
            let rows = match scenario["rows"].get(table) {
                None => rows.as_array().unwrap().clone(),
                Some(Value::Null) => Vec::new(),
                Some(Value::Array(rows)) => rows.clone(),
                Some(change) => {
                    let mut row = rows[0].clone();
                    for (name, value) in change.as_object().unwrap() {
                        row[name] = value.clone();
                    }
                    vec![row]
                }
            };
            for row in rows {
                let row = row.as_object().unwrap();
                let columns: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let row = row
                    .iter()
                    .map(|(name, value)| (name.clone(), dated(value, self.start)));
                let row = Value::Object(row.collect());
                let sql = format!(
                    "INSERT INTO \"{table}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{table}\", $1::jsonb)"
                );
                let fill = sqlx::query(AssertSqlSafe(sql)).bind(row);
                fill.execute(&mut self.admin).await.unwrap();
            }
        }
        let mut config = self.head["config"].clone();
        if let Some(change) = scenario.get("config") {
            for (name, value) in change.as_object().unwrap() {
                config[name] = value.clone();
            }
        }
        let cohort: Vec<Uuid> = serde_json::from_value(config["cohort"].clone()).unwrap();
        sqlx::query(
            "INSERT INTO classroom_config (id, mode, cohort, swept_at) VALUES (1, $1, $2, now() - make_interval(secs => $3))",
        )
        .bind(config["mode"].as_str())
        .bind(cohort)
        .bind(config["swept"].as_f64())
        .execute(&mut self.admin)
        .await
        .unwrap();
        if let Some(sql) = scenario.get("sql") {
            raw(&mut self.admin, sql.as_str().unwrap()).await;
        }
        raw(&mut self.admin, "SET session_replication_role = origin").await;
    }

    /// The turn `t1` as it is once it is reserved, for one step of it alone.
    async fn turn(&self, cx: &Cx, outside: Fake) -> Turn<Fake> {
        let owner = self.who(&json!({}));
        let session = session_of_caller(cx, "se", owner, self.start).await;
        Turn {
            db: cx.db.clone(),
            outside,
            session: session.map_err(ApiError::from).unwrap(),
            id: "t1".into(),
            seq: 1,
            words: "Hello".into(),
            learner_ms: 0,
            clip: None,
            first_pace: VoicePace::Natural,
        }
    }

    async fn left(&mut self) -> Value {
        let since = DbTime::from_millis(self.start.millis() - 1000).unwrap();
        let sql = text_of(&self.head["left"]).replace("$1", &format!("'{since}'"));
        let left = sqlx::query_scalar(AssertSqlSafe(sql));
        left.fetch_one(&mut self.admin).await.unwrap()
    }

    fn asked_of(&self, step: &Value) -> Result<Asked, ApiError> {
        let word = |name: &str, usual: &str| {
            let word = step.get(name).and_then(Value::as_str);
            word.unwrap_or(usual).to_owned()
        };
        let clip = step.get("wav").map(|wav| match wav.as_u64() {
            Some(ms) => Bytes::from(encode_wav(&vec![0; ms as usize * 16], SAMPLE_RATE)),
            None => Bytes::from_static(b"RIFF nothing"),
        });
        let said = step.get("live").cloned().unwrap_or(json!({}));
        let live = said.is_object().then(|| LiveHeard {
            text: said["text"]
                .as_str()
                .unwrap_or("I went to school")
                .to_owned(),
            ms: said["ms"].as_f64().unwrap_or(1400.0),
            pace: said["pace"].as_str().and_then(VoicePace::of),
        });
        checked(
            word("session", "se"),
            self.who(step),
            word("id", "turn-0001"),
            clip,
            self.now(step),
            live,
        )
    }

    fn who(&self, step: &Value) -> Uuid {
        let who = step.get("as").and_then(Value::as_str).unwrap_or("parent");
        self.head["who"][who].as_str().unwrap().parse().unwrap()
    }

    fn now(&self, step: &Value) -> DbTime {
        let after = step.get("now").and_then(Value::as_i64).unwrap_or(0);
        DbTime::from_millis(self.start.millis() + after).unwrap()
    }

    /// `want`: what is recorded, for the seconds that a slow computer may lose.
    async fn play(&mut self, step: &Value, want: &Value) -> Value {
        LOG.lock().unwrap().clear();
        let cx = cx(self.server, &[]);
        let fake = Fake::new(step);
        let said = match step.get("do").and_then(Value::as_str) {
            None => self.speak(&cx, &fake, step, want).await,
            Some(what) => self.listen(&cx, what, step).await,
        };
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        let mut out = match said {
            Ok(out) => out,
            Err(error) => {
                let code = format!("{:?}", error.code);
                json!({ "error": [code.split('"').nth(1), error.status.as_u16()] })
            }
        };
        let seen = std::mem::take(&mut *fake.seen.lock().unwrap());
        let asked = std::mem::take(&mut *self.asked.lock().unwrap());
        let asked = asked.iter().map(|ask| {
            let body: Value = serde_json::from_str(ask["body"].as_str().unwrap()).unwrap();
            json!([ask["method"], ask["path"], ask["authorization"], body])
        });
        let lists = [
            ("logs", std::mem::take(&mut *LOG.lock().unwrap())),
            ("asked", asked.collect()),
            ("scored", seen.scored),
            ("alerts", seen.alerts),
            ("voices", seen.voices),
            ("spoken", seen.spoken),
        ];
        for (name, list) in lists {
            if !list.is_empty() {
                out[name] = list.into();
            }
        }
        if let Some(ctx) = seen.ctx {
            out["ctx"] = ctx;
        }
        // The numbers as JavaScript writes them.
        js_compat::json::parse(&js_compat::json::stringify(&out).unwrap()).unwrap()
    }

    async fn listen(&self, cx: &Cx, what: &str, step: &Value) -> Result<Value, ApiError> {
        let session = step.get("session").and_then(Value::as_str).unwrap_or("se");
        let (who, now) = (self.who(step), self.now(step));
        if what == "allowed" {
            let heard = stt_grant::stt_allowed(cx, session, who, now).await?;
            let left = heard.ends_at.millis() - self.start.millis();
            return Ok(json!({ "allowed": left }));
        }
        let ears = step.get("soniox").map(|answer| {
            let body = match &answer[1] {
                Value::String(body) => body.clone(),
                body => body.to_string(),
            };
            *self.soniox.lock().unwrap() = (answer[0].as_u64().unwrap(), body);
            SonioxConfig {
                key: "account".into(),
                rest: self.server,
                ws: "wss://ears.test",
                model: "stt".into(),
                tts: "",
                tts_model: String::new(),
            }
        });
        let granted = stt_grant::grant(cx, ears, session, who, now).await?;
        assert_eq!(format!("{granted:?}"), "SttGrant { .. }");
        Ok(json!({ "granted": js_compat::json::stringify(&granted).unwrap() }))
    }

    async fn speak(
        &self,
        cx: &Cx,
        fake: &Fake,
        step: &Value,
        want: &Value,
    ) -> Result<Value, ApiError> {
        let asked = self.asked_of(step)?;
        let TurnResult::Answer(mut answer) = turn(cx, fake.clone(), asked).await? else {
            return Ok(json!({ "silence": true }));
        };
        let stop_at = step.get("stop").map(|kind| format!("{{\"kind\":{kind},"));
        let mut lines = Vec::new();
        while let Some(line) = answer.lines.next().await {
            let line = js_compat::json::stringify(&line).unwrap();
            let stops = stop_at.as_ref().is_some_and(|at| line.starts_with(at));
            lines.push(json!(same_second(
                line,
                want["lines"].get(lines.len()).and_then(Value::as_str)
            )));
            if stops {
                answer.stop.stop();
                // What was in the pipe already may still come.
                while answer.lines.next().await.is_some() {}
            }
        }
        answer.done.await.unwrap();
        Ok(json!({ "lines": lines }))
    }
}

/// The line with the recorded `secondsLeft`, if ours is at most ten seconds behind it.
fn same_second(line: String, want: Option<&str>) -> String {
    const NAME: &str = "\"secondsLeft\":";
    let number = |line: &str| {
        let (_, rest) = line.split_once(NAME)?;
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        rest[..digits].parse::<i64>().ok()
    };
    let (Some(ours), Some(theirs)) = (number(&line), want.and_then(number)) else {
        return line;
    };
    if !(0..=10).contains(&(theirs - ours)) {
        return line;
    }
    line.replacen(&format!("{NAME}{ours}"), &format!("{NAME}{theirs}"), 1)
}

const PARTS: [&str; 4] = [
    include_str!("../tests/fixtures/area-classroom-5-turns-1.jsonl"),
    include_str!("../tests/fixtures/area-classroom-5-turns-2.jsonl"),
    include_str!("../tests/fixtures/area-classroom-5-turns-3.jsonl"),
    include_str!("../tests/fixtures/area-classroom-5-turns-4.jsonl"),
];

fn recorded() -> Vec<String> {
    let all = match std::env::var("CLASSROOM_5_FULL") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => PARTS.concat(),
    };
    all.lines().map(str::to_owned).collect()
}

/// The lines up to the one at which the page left: what comes after it depends on the moment.
fn until_the_page_left(mut out: Value, step: &Value) -> Value {
    if let (Some(stop), Some(lines)) = (step.get("stop"), out["lines"].as_array_mut()) {
        let at = format!("{{\"kind\":{stop},");
        let left = lines
            .iter()
            .position(|l| l.as_str().unwrap().starts_with(&at));
        lines.truncate(left.unwrap() + 1);
    }
    out
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn turns_and_keys_are_as_in_typescript() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    let mut wrong = Vec::new();
    for line in &lines[1..] {
        let case: Value = js_compat::json::parse(line).unwrap();
        bench.fill(&case).await;
        let steps = case["steps"].as_array().unwrap();
        let mut told = String::new();
        for (step, want) in steps.iter().zip(case["out"].as_array().unwrap()) {
            let ours = until_the_page_left(bench.play(step, want).await, step);
            let want = until_the_page_left(want.clone(), step);
            if ours != want {
                told += &format!("\n ours {ours}\n want {want}");
            }
        }
        let left = bench.left().await;
        if left != case["left"] {
            told += &format!("\n ours {left}\n want {}", case["left"]);
        }
        if !told.is_empty() {
            wrong.push(format!("{} {}{told}", case["rows"], case["steps"]));
        }
    }
    let first = wrong.iter().take(6).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        first.join("\n\n")
    );
    assert!(lines.len() > 140, "{}", lines.len());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_reply_at_a_time_and_never_more_than_the_cap() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    bench.fill(&json!({ "rows": {} })).await;
    let cx = cx(bench.server, &[]);
    let brain = json!([{ "wait": true }]);
    let at_once = (0..4).map(|n| {
        let step = json!({ "id": format!("at-once-{n}"), "brain": brain, "stop": "heard" });
        let (asked, fake) = (bench.asked_of(&step).unwrap(), Fake::new(&step));
        turn(&cx, fake, asked)
    });
    let mut answers = Vec::new();
    for one in futures_util::future::join_all(at_once).await {
        match one.map_err(ApiError::from) {
            Ok(TurnResult::Answer(answer)) => answers.push(answer),
            Ok(TurnResult::Silence) => panic!("silence"),
            Err(error) => assert_eq!(error, conflict(code!("turn_in_progress"))),
        }
    }
    assert_eq!(answers.len(), 1);
    let answer = answers.pop().unwrap();
    answer.stop.stop();
    answer.done.await.unwrap();
    let left = bench.left().await;
    assert_eq!(left["turns"].as_array().unwrap().len(), 1);
    assert_eq!(left["turns"][0]["status"], "failed");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_drill_is_taken_back_and_a_row_that_is_gone_is_logged() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    let row = json!({ "id": "t1", "sessionId": "se", "seq": 1, "clientTurnId": "old-turn-1", "status": "ok",
        "learnerText": "a", "expectText": "Say it." });
    bench
        .fill(&json!({ "rows": { "ClassroomTurn": [row] } }))
        .await;
    let cx = cx(bench.server, &[]);
    let turn = bench.turn(&cx, Fake::new(&json!({}))).await;
    LOG.lock().unwrap().clear();
    turn.clone().drop_drill().await;
    assert_eq!(bench.left().await["turns"][0]["expectText"], Value::Null);
    assert!(LOG.lock().unwrap().is_empty());
    let gone = Turn {
        id: "gone".into(),
        ..turn
    };
    gone.drop_drill().await;
    let logged = json!(["error", { "op": "classroom.turn.drop-drill" }]);
    assert_eq!(*LOG.lock().unwrap(), [logged]);
}

/// The lock that a turn shares with the session's end and with the sweep, by its name: a session that is being closed takes no turn.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_turn_waits_for_the_end_of_its_session() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    bench.fill(&json!({ "rows": {} })).await;
    let cx = cx(bench.server, &[]);
    raw(
        &mut bench.admin,
        "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('eno-classroom-session:se', 0))",
    )
    .await;
    let step = json!({ "brain": [{ "throws": { "status": 502 } }] });
    let (asked, fake, app) = (bench.asked_of(&step).unwrap(), Fake::new(&step), cx.clone());
    let seen = fake.seen.clone();
    let late = tokio::spawn(async move {
        let taken = turn(&app, fake, asked).await;
        taken.map(|_| ()).map_err(ApiError::from)
    });
    sleep(Duration::from_millis(700)).await;
    assert!(!late.is_finished(), "the turn did not wait");
    raw(
        &mut bench.admin,
        r#"UPDATE "ClassroomSession" SET status = 'ended', "endedAt" = now() AT TIME ZONE 'UTC', "endReason" = 'learner'; COMMIT"#,
    )
    .await;
    assert_eq!(late.await.unwrap(), Err(conflict(code!("session_over"))));
    assert_eq!(bench.left().await["turns"], json!([]));
    assert!(seen.lock().unwrap().ctx.is_none(), "the brain was asked");
}

/// A write that hangs holds the end of the answer for three seconds; it is still made.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_slow_database_holds_the_answer_for_three_seconds() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    let row = json!({ "id": "t1", "sessionId": "se", "seq": 1, "clientTurnId": "old-turn-1", "status": "ok",
        "learnerText": "a", "expectText": "Say it." });
    bench
        .fill(&json!({ "rows": { "ClassroomTurn": [row] } }))
        .await;
    let cx = cx(bench.server, &[]);
    let turn = bench.turn(&cx, Fake::new(&json!({}))).await;
    LOG.lock().unwrap().clear();
    raw(
        &mut bench.admin,
        r#"BEGIN; SELECT 1 FROM "ClassroomTurn" WHERE id = 't1' FOR UPDATE"#,
    )
    .await;
    let start = std::time::Instant::now();
    turn.drop_drill().await;
    let took = start.elapsed().as_secs_f64();
    assert!((2.9..6.0).contains(&took), "{took}");
    raw(&mut bench.admin, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    assert_eq!(bench.left().await["turns"][0]["expectText"], Value::Null);
    assert!(LOG.lock().unwrap().is_empty());
}

/// Neither Azure nor the alert starts before the answer is over; both start at once when the page has left.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_score_and_the_alert_wait_for_the_end() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    let azure = json!({ "accuracy": 70, "fluency": 80, "completeness": null, "prosody": null, "words": [] });
    for (page_leaves, safety) in [(false, false), (false, true), (true, false), (true, true)] {
        let row = json!({ "id": "t1", "sessionId": "se", "seq": 1, "clientTurnId": "turn-0001", "status": "processing" });
        bench
            .fill(&json!({ "rows": { "ClassroomTurn": [row] } }))
            .await;
        let cx = cx(bench.server, &[]);
        let fake = Fake::new(&json!({ "azure": azure }));
        let turn = Turn {
            clip: Some(Bytes::from_static(b"clip")),
            ..bench.turn(&cx, fake.clone()).await
        };
        let after = After {
            answered: CancellationToken::new(),
            gone: CancellationToken::new(),
        };
        let answer = Answer {
            reply: TutorReply {
                reply: "Well done.".into(),
                support: None,
                hint: String::new(),
                hint_vi: String::new(),
                expect: None,
                heard_as: Vec::new(),
                safety,
                pace: None,
            },
            model: "m".into(),
            calls: 1,
        };
        let pace = PaceNow {
            pace: VoicePace::Natural,
            moved: false,
        };
        let scored = fake.scorer().map(|cfg| (cfg, "Say it.".to_owned()));
        let saved = turn.save(answer, pace, scored, after.clone()).await;
        assert!(saved.is_some());
        let begun = || {
            let seen = fake.seen.lock().unwrap();
            (seen.scored.clone(), seen.alerts.clone())
        };
        sleep(Duration::from_millis(300)).await;
        assert_eq!(begun(), (Vec::new(), Vec::new()));
        if page_leaves {
            after.gone.cancel();
        } else {
            after.answered.cancel();
        }
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        let (score, alert, status) = if safety {
            (vec![], vec![json!("se")], "skipped")
        } else {
            (vec![json!(["Say it.", 4])], vec![], "done")
        };
        assert_eq!(begun(), (score, alert));
        assert_eq!(bench.left().await["turns"][0]["assessStatus"], status);
    }
}

/// The same through a whole turn: the flag is saved while our own words are still being said, a person is told after the last line.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_alert_comes_after_the_last_line() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    bench.fill(&json!({ "rows": {} })).await;
    let cx = cx(bench.server, &[]);
    let step = json!({ "hold": true, "brain": [{ "kind": "safety", "harm": true }, { "throws": { "status": 504 } }] });
    let fake = Fake::new(&step);
    let asked = bench.asked_of(&step).unwrap();
    let taken = turn(&cx, fake.clone(), asked).await;
    let TurnResult::Answer(mut answer) = taken.map_err(ApiError::from).unwrap() else {
        panic!("silence");
    };
    while let Some(line) = answer.lines.next().await {
        if js_compat::json::stringify(&line)
            .unwrap()
            .contains(r#""kind":"say""#)
        {
            break;
        }
    }
    sleep(Duration::from_millis(300)).await;
    assert_eq!(bench.left().await["turns"][0]["flag"], "harm");
    assert!(fake.seen.lock().unwrap().alerts.is_empty());
    fake.let_go.cancel();
    while answer.lines.next().await.is_some() {}
    answer.done.await.unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    assert_eq!(fake.seen.lock().unwrap().alerts, [json!("se")]);
}

/// The brain and the alert mail as they are in life, with a server on this machine for `OpenAI` and one for Resend.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_flagged_turn_through_the_real_wiring() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    bench.fill(&json!({ "rows": {} })).await;
    let reply = json!({ "safety": "harm", "pace": "same", "reply": "Please tell a grown-up you trust.", "expect": "",
        "hint": "", "hintVi": "", "heardAs": [] });
    let said = json!({ "type": "response.output_text.delta", "delta": reply.to_string() });
    let end = json!({ "type": "response.completed" });
    let answer = format!("data: {said}\n\ndata: {end}\n\n");
    let (open_ai, questions) = server(Arc::new(Mutex::new((200, answer)))).await;
    let sent = Arc::new(Mutex::new((200, r#"{"id":"1"}"#.to_owned())));
    let (resend, mails) = server(sent).await;
    let key = format!("sk-{}", "a".repeat(24));
    let cx = cx(
        &resend,
        &[
            ("OPENAI_API_KEY", &key),
            ("CLASSROOM_TUTOR_STANDIN_URL", &open_ai),
            ("RESEND_API_KEY", "kkkkkkkkkkkkkkkkkkkk"),
            ("RESEND_BASE_URL", &resend),
            ("ADMIN_EMAILS", "admin@example.test"),
        ],
    );
    let voices = SessionVoice::new(cx.clone());
    let live = LiveHeard {
        text: "Hello".into(),
        ms: 900.0,
        pace: None,
    };
    let (me, id, turn_id) = (
        bench.who(&json!({})),
        "se".to_owned(),
        "turn-0001".to_owned(),
    );
    let taken = process_turn(&cx, &voices, id, me, turn_id, None, bench.start, Some(live)).await;
    let TurnResult::Answer(mut answer) = taken.unwrap() else {
        panic!("silence");
    };
    while answer.lines.next().await.is_some() {}
    answer.done.await.unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    let turn = &bench.left().await["turns"][0];
    assert_eq!(
        (&turn["status"], &turn["flag"]),
        (&json!("ok"), &json!("harm"))
    );
    let questions = questions.lock().unwrap();
    assert_eq!(
        (questions.len(), &questions[0]["path"]),
        (1, &json!("/v1/responses"))
    );
    assert!(questions[0]["body"].as_str().unwrap().contains("Hello"));
    let mails = mails.lock().unwrap();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0]["idempotency-key"], "classroom-safety-se-0");
    assert!(
        mails[0]["body"]
            .as_str()
            .unwrap()
            .contains("admin@example.test")
    );
}

/// The services as they are in life, with none of them set up.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_a_brain_the_turn_is_given_back() {
    let lines = recorded();
    let mut bench = Bench::new(&lines[0]).await;
    bench.fill(&json!({ "rows": {} })).await;
    let cx = cx(bench.server, &[]);
    let me = bench.who(&json!({}));
    let voices = SessionVoice::new(cx.clone());
    let live = LiveHeard {
        text: "Hello".into(),
        ms: 900.0,
        pace: None,
    };
    assert!(!format!("{live:?}").contains("Hello"));
    let (id, turn_id) = ("se".to_owned(), "turn-0001".to_owned());
    let answer = process_turn(&cx, &voices, id, me, turn_id, None, bench.start, Some(live)).await;
    assert_eq!(answer.err(), Some(no_tutor()));
    assert_eq!(bench.left().await["turns"][0]["status"], "failed");
    let key = stt_grant::stt_grant(&cx, "se", me, bench.start).await;
    let code = code!("speech_unavailable");
    let refused = ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(key.err(), Some(refused));
}

#[tokio::test(start_paused = true)]
async fn the_brain_has_its_budget_and_ends_with_the_page() {
    let stop = CancellationToken::new();
    let (cancel, guard) = within_budget(&stop);
    sleep(TUTOR_BUDGET - Duration::from_millis(5)).await;
    assert!(!cancel.is_cancelled());
    sleep(Duration::from_millis(10)).await;
    assert!(cancel.is_cancelled() && !stop.is_cancelled());
    drop(guard);

    let (cancel, _guard) = within_budget(&stop);
    stop.cancel();
    assert!(cancel.is_cancelled());
}

#[test]
fn what_the_log_names() {
    let refused = Stop::from(no_tutor());
    assert_eq!(refused.status(), Some(503));
    assert_eq!(Stop::from(sqlx::Error::RowNotFound).status(), None);
    let azure = SpeechError {
        status: 401,
        stage: Stage::Assess,
    };
    assert_eq!(
        crate::azure_speech::AssessError::from(azure).status(),
        Some(401)
    );
}

#[test]
fn a_stored_pair_of_another_shape_is_left_out() {
    let stored = json!([{ "heard": "chip", "meant": "ship" }, { "heard": 1 }, null, "x"]);
    assert_eq!(heard_as(&stored).len(), 1);
    assert!(heard_as(&json!({ "heard": "a", "meant": "b" })).is_empty());
}
