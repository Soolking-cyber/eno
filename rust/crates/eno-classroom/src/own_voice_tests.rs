//! The scenarios of `oracle/own.ts`, recorded from the TypeScript on equal rows, played on a throwaway database. Soniox's voices are a
//! server on this machine; the ears and the mouth are closures.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::azure_speech::SpeechError;
use crate::pace::VoiceStyle;
use crate::session_voice::{BoxOpts, Engines, VoiceRef};
use crate::soniox_tts::VoiceStream;
use crate::speech_local::{LocalSpeechConfig, SynthOpts};
use crate::voices::{Voice, voice_by_id};

/// The log is caught here.
pub(super) mod stand_in {
    use super::*;

    pub(super) static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    /// The message of an error holds Prisma's own words in TypeScript: only that there was one is compared, and its context.
    pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
        LOG.lock().unwrap().push(json!(["error", context]));
    }

    pub(crate) fn log_warn(said: &str, context: Map<String, Value>) {
        LOG.lock().unwrap().push(json!(["warn", said, context]));
    }
}

/// Makes any line at once and remembers in which voices it was asked to.
#[derive(Default)]
struct Mouth {
    made: Mutex<Vec<String>>,
}

impl Engines for Mouth {
    fn voice(&self, id: &str) -> &'static Voice {
        voice_by_id(id).unwrap()
    }

    fn soniox_set_up(&self) -> bool {
        true
    }

    fn box_config(&self) -> Option<LocalSpeechConfig> {
        None
    }

    fn soniox_stream<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("only whole lines")
    }

    fn soniox_line<'a>(
        &'a self,
        _: &'a str,
        voice: &'a str,
        _: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        self.made.lock().unwrap().push(voice.to_owned());
        Box::pin(async { Ok(Bytes::from_static(b"mp3")) })
    }

    fn box_stream<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("no box")
    }

    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        panic!("no box")
    }
}

const PARTS: [&str; 2] = [
    include_str!("../tests/fixtures/shared-lib_classroom-4-own-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_classroom-4-own-2.jsonl"),
];

/// Soniox as `oracle/own.ts` plays it.
#[derive(Default)]
struct World {
    set: Map<String, Value>,
    voices: Vec<(String, String, Value)>,
    made: u32,
    calls: Vec<Value>,
}

type Shared = Arc<Mutex<World>>;

fn lock(world: &Shared) -> std::sync::MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

impl World {
    fn new(set: &Value) -> Self {
        let set = set.as_object().cloned().unwrap_or_default();
        let voices = set.get("voices").and_then(Value::as_array);
        let voices = voices
            .into_iter()
            .flatten()
            .map(|v| {
                let text = |name: &str| v[name].as_str().unwrap().to_owned();
                (text("id"), text("name"), v["status"].clone())
            })
            .collect();
        Self {
            set,
            voices,
            ..Self::default()
        }
    }

    fn number(&self, name: &str) -> Option<u64> {
        self.set.get(name).and_then(Value::as_u64)
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.set.get(name).and_then(Value::as_str)
    }
}

fn told((id, name, status): &(String, String, Value)) -> Value {
    let models = if status.is_null() {
        json!([])
    } else {
        json!([{ "model": "tts-rt-v2", "status": status }])
    };
    json!({ "id": id, "name": name, "created_at": "2026-01-01T00:00:00Z", "models": models })
}

/// The status and body of one answer, and how long to wait before it.
fn answer(world: &Shared, method: &str, path: &str, body: &str) -> (u64, Value, u64) {
    let mut w = lock(world);
    let path = path.split('?').next().unwrap();
    let rest = path
        .strip_prefix("/v1/voices")
        .unwrap()
        .trim_start_matches('/');
    let (id, verb) = rest.split_once('/').unwrap_or((rest, ""));
    let refused = |status: Option<u64>| status.map(|status| (status, json!({}), 0));
    match (method, id, verb) {
        ("GET", "", _) => {
            w.calls.push(json!(["list"]));
            if let Some(answer) = refused(w.number("listFail")) {
                return answer;
            }
            let voices: Vec<Value> = w
                .voices
                .iter()
                .filter(|v| v.1.starts_with("eno-cv-"))
                .map(told)
                .collect();
            (200, json!({ "voices": voices }), 0)
        }
        ("POST", "", _) => {
            let name = body.split_once("name=\"name\"\r\n\r\n").unwrap().1;
            let name = name.split("\r\n").next().unwrap().to_owned();
            w.calls.push(json!(["create", name]));
            let create = w.set.get("create").cloned().unwrap_or(json!({}));
            let wait = create["ms"].as_u64().unwrap_or(1500);
            let id = create["id"].as_str().map_or_else(
                || {
                    w.made += 1;
                    format!("00000000-0000-4000-8000-{:012}", w.made)
                },
                str::to_owned,
            );
            let voice = (
                id,
                name,
                create.get("voice").cloned().unwrap_or(json!("ready")),
            );
            let status = create["status"].as_u64();
            if status.is_none() || create["anyway"] == true {
                w.voices.push(voice.clone());
            }
            match status {
                Some(status) => (status, json!({}), wait),
                None => (201, told(&voice), wait),
            }
        }
        ("GET", id, "") => {
            w.calls.push(json!(["get", id]));
            if let Some(answer) = refused(w.number("getFail")) {
                return answer;
            }
            let ready = w.set.get("readyOnGet") == Some(&json!(true));
            match w.voices.iter_mut().find(|v| v.0 == id) {
                Some(voice) => {
                    if ready {
                        voice.2 = json!("ready");
                    }
                    (200, told(voice), 0)
                }
                None => (404, json!({}), 0),
            }
        }
        ("POST", id, "recompute") => {
            w.calls.push(json!(["recompute", id]));
            if let Some(answer) = refused(w.number("recomputeFail")) {
                return answer;
            }
            let to = w.set.get("recomputed").cloned().unwrap_or(json!("ready"));
            if let Some(voice) = w.voices.iter_mut().find(|v| v.0 == id) {
                voice.2 = to;
            }
            (200, json!({}), 0)
        }
        ("DELETE", id, "") => {
            w.calls.push(json!(["delete", id]));
            let wait = w.number("deleteMs").unwrap_or(0);
            let status = w.set.get("deleteFail").and_then(|f| f[id].as_u64());
            if let Some(status) = status.or_else(|| w.number("deleteFailAll")) {
                return (status, json!({}), wait);
            }
            w.voices.retain(|v| v.0 != id);
            (200, json!({}), wait)
        }
        _ => panic!("{method} {path}"),
    }
}

async fn serve(mut stream: TcpStream, world: Shared) {
    let mut heard = Vec::new();
    let (line, body) = loop {
        assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
        let Some(end) = heard.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&heard[..end]).into_owned();
        let size = head.lines().find_map(|l| {
            let (name, value) = l.split_once(": ")?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.parse::<usize>().unwrap())
        });
        if heard.len() - end - 4 >= size.unwrap_or(0) {
            let body = String::from_utf8_lossy(&heard[end + 4..]).into_owned();
            break (head.lines().next().unwrap().to_owned(), body);
        }
    };
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let (status, answer, wait) = answer(&world, method, path, &body);
    tokio::time::sleep(Duration::from_millis(wait)).await;
    let answer = answer.to_string();
    let reply = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
        answer.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
}

async fn stand_in(world: Shared) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, world.clone()));
        }
    });
    url
}

fn outside(cx: Cx, url: &str, world: &Shared) -> Outside {
    let soniox = (lock(world).set.get("cfg") != Some(&json!(false))).then(|| SonioxConfig {
        key: "k".repeat(40),
        rest: Box::leak(url.to_owned().into_boxed_str()),
        ws: "",
        model: String::new(),
        tts: "",
        tts_model: "tts-rt-v2".into(),
    });
    let (ears, db, mouth) = (world.clone(), cx.db.clone(), world.clone());
    Outside {
        cx,
        soniox,
        hear: Arc::new(move |_, pcm| {
            let (world, db) = (ears.clone(), db.clone());
            Box::pin(async move {
                let heard = {
                    let mut w = lock(&world);
                    w.calls.push(json!(["hear", pcm.len()]));
                    if let Some(status) = w.number("hearFail") {
                        return Err(u16::try_from(status).unwrap());
                    }
                    w.text("heard").map(str::to_owned)
                };
                if let Some(heard) = heard {
                    return Ok(heard);
                }
                let script: String = sqlx::query_scalar(
                    r#"SELECT script FROM "ClassroomVoice" WHERE status = 'checking' LIMIT 1"#,
                )
                .fetch_one(&db)
                .await
                .unwrap();
                Ok(script_of(&script).unwrap().join(" "))
            })
        }),
        speak: Arc::new(move |voice| {
            let mut w = lock(&mouth);
            w.calls.push(json!(["speak", voice]));
            let line = match w.number("speakFail") {
                Some(status) => Err(u16::try_from(status).unwrap()),
                None => Ok(w.number("sampleBytes").map_or_else(
                    || format!("mp3:{voice}").into_bytes(),
                    |size| vec![b'a'; usize::try_from(size).unwrap()],
                )),
            };
            Box::pin(async move { line })
        }),
    }
}

fn wav(op: &Value) -> Bytes {
    if op["bad"] == true {
        return Bytes::from(vec![0; 100]);
    }
    let seconds = op["seconds"].as_f64().unwrap_or(21.0);
    let peak = i16::try_from(op["peak"].as_i64().unwrap_or(1000)).unwrap();
    let mut samples = vec![0_i16; (seconds * 24_000.0).round() as usize];
    samples[0] = peak;
    crate::wav::encode_wav(&samples, 24_000).into()
}

fn refusal(error: ApiError) -> Value {
    let code = format!("{:?}", error.code);
    let code = code.split('"').nth(1).unwrap();
    json!({ "threw": [code, error.status.as_u16()] })
}

/// A script's sentences as their number, its end as minutes from now.
fn view(view: &VoiceView) -> Value {
    let mut out = serde_json::to_value(view).unwrap();
    if let VoiceView::Script {
        sentences,
        expires_at,
        ..
    } = view
    {
        let end = eno_db::sqlx::types::time::OffsetDateTime::parse(
            expires_at,
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let left = DbTime::from(end).millis() - DbTime::now().millis();
        out["sentences"] = json!(sentences.len());
        out["expiresAt"] = json!((left as f64 / 60_000.0).round() as i64);
    }
    out
}

const PEOPLE: [(&str, &str); 3] = [
    ("tp1", "00000000-0000-4000-9000-000000000001"),
    ("tp2", "00000000-0000-4000-9000-000000000002"),
    ("tp3", "00000000-0000-4000-9000-000000000003"),
];

struct Run {
    outside: Outside,
    world: Shared,
    admin: PgConnection,
    lines: SessionVoice,
    mouth: Arc<Mouth>,
    /// The own voices in which `lines` holds a line.
    kept: BTreeSet<String>,
    making: Vec<oneshot::Receiver<()>>,
}

impl Run {
    /// Asks for one line in an own voice. True when it had to be made, false when it was kept.
    async fn says(&self, own: &str) -> bool {
        let before = self.mouth.made.lock().unwrap().len();
        let tutor = TutorVoice {
            stock: "Harper".to_owned(),
            own: Some(own.to_owned()),
        };
        let (who, wait) = (VoiceRef::Tutor(&tutor), Duration::from_secs(5));
        let line = self
            .lines
            .speak_line("Hello.", who, &NATURAL_VOICE, wait, BoxOpts::default());
        line.await.unwrap();
        self.mouth.made.lock().unwrap()[before..].contains(&tutor.own.unwrap())
    }

    /// Keeps a line in every own voice that a row holds.
    async fn keep_lines(&mut self) {
        let held: Vec<String> = sqlx::query_scalar(
            r#"SELECT "sonioxVoiceId" FROM "ClassroomVoice" WHERE "sonioxVoiceId" IS NOT NULL ORDER BY id"#,
        )
        .fetch_all(&mut self.admin)
        .await
        .unwrap();
        for own in held {
            if self.kept.insert(own.clone()) {
                assert!(self.says(&own).await);
                assert!(!self.says(&own).await);
            }
        }
    }

    /// The own voices whose line is gone.
    async fn forgotten(&mut self) -> Vec<String> {
        let mut gone = Vec::new();
        for own in self.kept.clone() {
            if self.says(&own).await {
                self.kept.remove(&own);
                gone.push(own);
            }
        }
        gone
    }

    async fn newest(&mut self, teacher: &str) -> String {
        sqlx::query_scalar(r#"SELECT id FROM "ClassroomVoice" WHERE "teacherProfileId" = $1"#)
            .bind(teacher)
            .fetch_optional(&mut self.admin)
            .await
            .unwrap()
            .unwrap_or_else(|| "none".to_owned())
    }

    async fn op(&mut self, op: &Value) -> Value {
        let teacher = op["teacher"].as_str().unwrap_or("tp1");
        let (_, profile) = PEOPLE.into_iter().find(|p| p.0 == teacher).unwrap();
        let profile_id: Uuid = profile.parse().unwrap();
        let after = |ms: i64| DbTime::from_millis(DbTime::now().millis() + ms).unwrap();
        let at = op["at"].as_i64().unwrap_or(0);
        let outside = self.outside.clone();
        let db = outside.cx.db.clone();
        // Without a key nothing is asked of Soniox: then the functions the routes call run themselves.
        let bare = outside.soniox.is_none();
        match op["op"].as_str().unwrap() {
            "open" => json!(voice_open_for(&outside.cx, profile_id).await.unwrap()),
            "view" if bare => view(&voice_view(&outside.cx, teacher, after(at)).await.unwrap()),
            "view" => view(&outside.view(teacher, after(at)).await.unwrap()),
            "issue" => {
                let lock = format!("eno-classroom-teacher:{teacher}");
                match outside.issue(lock, teacher, after(at)).await {
                    Ok(v) => view(&v),
                    Err(e) => refusal(e),
                }
            }
            "submit" => {
                let row = match op["row"].as_str() {
                    Some(row) => row.to_owned(),
                    None => self.newest(teacher).await,
                };
                if bare {
                    let (version, own) = (op["version"].as_str(), op["own"].as_bool());
                    let made = submit_recording(
                        &outside.cx,
                        teacher,
                        profile_id,
                        &row,
                        wav(op),
                        version.unwrap_or("2026-11-09"),
                        own.unwrap_or(true),
                        after(at),
                        Duration::ZERO,
                    );
                    return made.await.map_or_else(refusal, |v| view(&v));
                }
                let take = Take {
                    teacher_id: teacher,
                    profile_id,
                    row_id: &row,
                    version: op["version"].as_str().unwrap_or("2026-11-09"),
                    own_voice: op["own"].as_bool().unwrap_or(true),
                    now: after(at),
                    wait: Duration::from_millis(op["wait"].as_u64().unwrap_or(0)),
                };
                let out = match outside.submit(take, wav(op)).await {
                    Ok((v, making)) => {
                        self.making.push(making);
                        view(&v)
                    }
                    Err(e) => refusal(e),
                };
                tokio::time::sleep(Duration::from_millis(60)).await;
                out
            }
            "wait" => {
                for task in self.making.drain(..) {
                    task.await.unwrap();
                }
                Value::Null
            }
            "delete" => {
                let by = match op["by"].as_str() {
                    Some("admin") => DeletedBy::Admin {
                        actor: op["actor"].as_str().unwrap().to_owned(),
                    },
                    _ => DeletedBy::Teacher,
                };
                if bare {
                    let gone = delete_own_voice(&outside.cx, &self.lines, teacher, profile, by);
                    return json!(gone.await.unwrap());
                }
                json!(
                    outside
                        .delete(&self.lines, teacher, profile, by)
                        .await
                        .unwrap()
                )
            }
            "ready" => json!(ready_voice_id(&db, teacher).await.unwrap()),
            "tutor" => {
                let row = match op["voice"].as_str() {
                    Some("@row") => Some(self.newest(teacher).await),
                    other => other.map(str::to_owned),
                };
                let v = tutor_voice(&db, "Harper", row.as_deref(), teacher).await;
                json!({ "stock": v.stock, "own": v.own })
            }
            "reconcile" => {
                let budget = op["budget"]
                    .as_u64()
                    .map_or(QUEUE_BUDGET, Duration::from_millis);
                if bare {
                    let swept = reconcile_voices(&outside.cx, after(at * 60_000), budget);
                    return json!(swept.await.unwrap());
                }
                json!(outside.reconcile(after(at * 60_000), budget).await.unwrap())
            }
            "pending" => json!(pending_voice_deletions(&db).await.unwrap()),
            "world" => {
                let mut w = lock(&self.world);
                for (name, value) in op["set"].as_object().unwrap() {
                    w.set.insert(name.clone(), value.clone());
                }
                Value::Null
            }
            "sql" => {
                self.sql(op["sql"].as_str().unwrap()).await;
                Value::Null
            }
            other => panic!("{other}"),
        }
    }

    async fn sql(&mut self, sql: &str) {
        eno_db::sqlx::raw_sql(eno_db::sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut self.admin)
            .await
            .unwrap();
    }
}

/// New rows' ids as `R1`, `R2` in the order they are first seen.
fn named(value: &Value, names: &mut HashMap<String, String>) -> Value {
    let text = value.to_string();
    let bytes = text.as_bytes();
    let (mut out, mut from, mut at) = (String::new(), 0, 0);
    while at + 25 <= bytes.len() {
        let is_id = bytes[at] == b'c'
            && bytes[at + 1..at + 25]
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !is_id {
            at += 1;
            continue;
        }
        let next = format!("R{}", names.len() + 1);
        out.push_str(&text[from..at]);
        out.push_str(names.entry(text[at..at + 25].to_owned()).or_insert(next));
        at += 25;
        from = at;
    }
    out.push_str(&text[from..]);
    serde_json::from_str(&out).unwrap()
}

/// `CLASSROOM_4_DB`: the database of `fleetdb shared-lib_classroom-4`, which is emptied. `CLASSROOM_4_APP_DB`: the same database with the
/// login the code itself uses, `oracle/role.sh`; without it the owner's. `CLASSROOM_4_CASES`: another recording than the kept one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_own_voice_lives_as_in_typescript() {
    let url = std::env::var("CLASSROOM_4_DB").unwrap();
    let app = std::env::var("CLASSROOM_4_APP_DB").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:5571/"),
            "not the throwaway database"
        );
    }
    let db = Db::open(&DbConfig::new(&app).unwrap().role_check(RoleCheck::Off)).unwrap();
    let full = std::env::var("CLASSROOM_4_CASES").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let parts: Vec<&str> = full
        .as_deref()
        .map_or_else(|| PARTS.to_vec(), |all| vec![all]);
    let mut lines = parts
        .iter()
        .flat_map(|part| part.lines())
        .map(|line| js_compat::json::parse(line).unwrap());
    let head = lines.next().unwrap();
    let (base, state) = (
        head["base"].as_array().unwrap(),
        head["state"].as_str().unwrap(),
    );
    let (mut scenarios, mut steps, mut wrong) = (0, 0, Vec::new());
    for case in lines {
        let name = case["name"].as_str().unwrap().to_owned();
        let world: Shared = Arc::new(Mutex::new(World::new(&case["world"])));
        let server = stand_in(world.clone()).await;
        let settings = [("ADMIN_EMAILS".to_owned(), "Staff@Example.test".to_owned())];
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::inside(HangUp::Fails, &[&server]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        };
        let mouth = Arc::new(Mouth::default());
        let mut run = Run {
            lines: SessionVoice::with(mouth.clone()),
            mouth,
            kept: BTreeSet::new(),
            outside: outside(cx, &server, &world),
            world,
            admin: PgConnection::connect(&url).await.unwrap(),
            making: Vec::new(),
        };
        let seeds = case["seed"].as_array().unwrap();
        let replica = json!("SET session_replication_role = replica");
        let origin = json!("SET session_replication_role = origin");
        for sql in base.iter().chain([&replica]).chain(seeds).chain([&origin]) {
            run.sql(sql.as_str().unwrap()).await;
        }
        let mut names = HashMap::new();
        for (op, want) in case["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["results"].as_array().unwrap())
        {
            run.keep_lines().await;
            lock(&run.world).calls.clear();
            stand_in::LOG.lock().unwrap().clear();
            let out = run.op(op).await;
            let rows: String =
                eno_db::sqlx::query_scalar(eno_db::sqlx::AssertSqlSafe(state.to_owned()))
                    .fetch_one(&mut run.admin)
                    .await
                    .unwrap();
            let rows: Value = js_compat::json::parse(&rows).unwrap();
            let calls = std::mem::take(&mut lock(&run.world).calls);
            let logs = std::mem::take(&mut *stand_in::LOG.lock().unwrap());
            let forgot = run.forgotten().await;
            let ours = named(
                &json!({ "out": out, "state": rows, "calls": calls, "forgot": forgot, "logs": logs }),
                &mut names,
            );
            for part in ["out", "state", "calls", "forgot", "logs"] {
                // The recording leaves out an empty list of the last two.
                let none = json!([]);
                let want = match part {
                    "forgot" | "logs" => want.get(part).unwrap_or(&none),
                    _ => &want[part],
                };
                if ours[part] != *want {
                    wrong.push(format!(
                        "{name} / {op} / {part}:\n  ours {}\n  want {}",
                        ours[part], want
                    ));
                }
            }
            steps += 1;
        }
        for task in run.making.drain(..) {
            task.await.unwrap();
        }
        scenarios += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {steps} differ\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(scenarios > 35 && steps > 150, "{scenarios} {steps}");
}
