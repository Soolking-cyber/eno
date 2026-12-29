//! Expected values from `oracle/run.ts`: the TypeScript loop with the real `mail.ts`, a scripted job and clock, and a stand-in for Resend.
//! `TEACHERS_4_RUN_FULL=<file>` takes the full recording. The loop with the real jobs: `cron_teacher_message_emails_tests.rs` and
//! `cron_reply_reminders_tests.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};

use eno_core::cx::Config;
use eno_fetch::{Fetch, HangUp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

/// 2026-10-12T08:00:00Z.
const START: i64 = 1_791_792_000_000;
const KEPT: &str = include_str!("../tests/fixtures/shared-lib_teachers-4-run.jsonl");

#[derive(Default)]
pub(crate) struct World {
    pub(crate) clock: i64,
    pub(crate) events: Vec<Value>,
    pub(crate) answers: std::vec::IntoIter<Value>,
}

#[derive(Clone, Default)]
pub(crate) struct Script(Arc<Mutex<World>>);

impl Script {
    pub(crate) fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap()
    }

    fn say(&self, event: Value) {
        self.world().events.push(event);
    }
}

impl Clock for Script {
    fn now(&self) -> DbTime {
        DbTime::from_millis(self.world().clock).unwrap()
    }

    fn sleep(&self, time: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let ms = i64::try_from(time.as_millis()).unwrap();
        self.say(json!(["wait", ms]));
        self.world().clock += ms;
        Box::pin(std::future::ready(()))
    }
}

/// An entry of the recording: address, claim (0 done, 1 lost, 2 fails), whether render and release fail, how long the claim takes.
pub(crate) struct Entry {
    n: u32,
    script: Value,
}

fn broke(what: &str, e: &Entry) -> Error {
    Error::Other(format!("{what} {} broke", e.n))
}

impl MessageEmailJob for Script {
    type Entry = Entry;
    type Claimed = u32;

    fn name(&self) -> &str {
        "job"
    }
    fn list(&self) -> &str {
        "some-list"
    }
    fn key_prefix(&self) -> &str {
        "some/key"
    }
    fn profile_id(&self, e: &Entry) -> Uuid {
        format!("00000000-0000-4000-8000-{:012}", e.n)
            .parse()
            .unwrap()
    }
    fn address_of(&self, e: &Entry) -> Option<String> {
        e.script[0].as_str().map(str::to_owned)
    }
    async fn claim(&self, e: &Entry, at: DbTime) -> Result<Option<u32>, Error> {
        self.say(json!(["claim", e.n, at.millis() - START]));
        self.world().clock += e.script[4].as_i64().unwrap();
        match e.script[1].as_u64().unwrap() {
            0 => Ok(Some(e.n * 7)),
            1 => Ok(None),
            _ => Err(broke("claim", e)),
        }
    }
    async fn release(&self, e: &Entry, at: DbTime, claimed: &u32) -> Result<(), Error> {
        self.say(json!(["release", e.n, at.millis() - START, claimed]));
        if e.script[3] == 0 {
            Ok(())
        } else {
            Err(broke("release", e))
        }
    }
    fn render(&self, e: &Entry, claimed: &u32, url: &str) -> Result<Rendered, Error> {
        self.say(json!(["render", e.n, claimed, url]));
        if e.script[2] != 0 {
            return Err(broke("render", e));
        }
        Ok(Rendered {
            subject: format!("Subject {} é", e.n),
            html: format!(r#"<a href="{url}">{claimed}</a>"#),
            text: format!("{url}\n{claimed}"),
        })
    }
}

/// The lines of the job, among the events.
#[derive(Default)]
struct Line {
    message: String,
    error: Option<String>,
}

impl tracing::field::Visit for Line {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let value = format!("{value:?}");
        match field.name() {
            "message" => self.message = value,
            // The first digits, never the whole id: whose line it is, the last claim says.
            "person" => assert_eq!(value, "00000000***"),
            "error" => self.error = Some(value),
            other => panic!("a field nobody expects: {other}"),
        }
    }
}

struct Log(Script);

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().contains("message_email_run")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = Line::default();
        event.record(&mut line);
        assert_eq!(*event.metadata().level(), tracing::Level::ERROR);
        let message = line.message.strip_prefix("[job] ").unwrap();
        let claimed = |e: &&Value| e[0] == "claim";
        let person = self.0.world().events.iter().rev().find(claimed).unwrap()[1].clone();
        self.0.say(json!(["log", message, person, line.error]));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn request(stream: &mut TcpStream) -> String {
    let (mut request, mut buffer) = (Vec::new(), [0; 8192]);
    loop {
        let n = stream.read(&mut buffer).unwrap();
        assert!(n > 0, "a request without an end");
        request.extend_from_slice(&buffer[..n]);
        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
        let size = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "));
        if request.len() - end - 4 >= size.unwrap().parse::<usize>().unwrap() {
            return String::from_utf8(request).unwrap();
        }
    }
}

/// Resend as the recording scripted it: status, name of the error, `retry-after`, how long it takes.
pub(crate) fn stand_in(listener: TcpListener, script: Script) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let request = request(&mut stream);
            let (head, body) = request.split_once("\r\n\r\n").unwrap();
            let key = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("idempotency-key")
                    .then_some(value)
            });
            let b: Value = serde_json::from_str(body).unwrap();
            let mut headers: Vec<_> = b["headers"].as_object().unwrap().iter().collect();
            headers.sort_by_key(|(name, _)| *name);
            let mail = json!([
                b["to"],
                b["from"],
                b["subject"],
                b["html"],
                b["text"],
                headers
            ]);
            let hash = Sha256::digest(js_compat::json::stringify(&mail).unwrap());
            let hash: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
            let now = script.world().clock - START;
            script.say(json!(["send", hash, key, now]));
            let answer = script.world().answers.next().unwrap_or(json!([0]));
            script.world().clock += answer[3].as_i64().unwrap_or(0);
            if answer[0] == 3 {
                // Dropped without a word.
                continue;
            }
            let (status, body) = match answer[0].as_u64().unwrap() {
                0 => (200, r#"{"id":"x"}"#.to_owned()),
                1 => (200, "{}".to_owned()),
                2 => (502, "<html>".to_owned()),
                status => {
                    let mut body = json!({ "statusCode": status, "message": "m" });
                    if !answer[1].is_null() {
                        body["name"] = answer[1].clone();
                    }
                    (status, body.to_string())
                }
            };
            let after = answer[2].as_str();
            let after = after.map_or_else(String::new, |after| format!("retry-after: {after}\r\n"));
            let answer = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n{after}connection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
}

#[tokio::test]
async fn every_run_as_typescript() {
    let text = std::env::var("TEACHERS_4_RUN_FULL").map_or_else(
        |_| KEPT.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let script = Script::default();
    let _log = tracing::subscriber::set_default(Log(script.clone()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let resend = format!("http://{}", listener.local_addr().unwrap());
    stand_in(listener, script.clone());
    let settings = [("RESEND_API_KEY", "re_test"), ("RESEND_BASE_URL", &resend)];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let fetch = Fetch::inside(HangUp::Fails, &[&resend]).unwrap();
    let mailer = Mailer::new(&Config::new(settings), fetch, "eno.vn");
    let tokens = UnsubscribeKey::from_env(|name| (name == "CRON_SECRET").then_some("cron-secret"));
    let mut n = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = &case["name"];
        let begin = START + case["at"].as_i64().unwrap_or(0);
        *script.world() = World {
            clock: begin,
            events: Vec::new(),
            answers: case["answers"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter(),
        };
        let plan = case["plan"].as_array().unwrap().iter().zip(1..);
        let plan: Vec<Entry> = plan
            .map(|(script, n)| Entry {
                n,
                script: script.clone(),
            })
            .collect();
        let deps = RunDeps {
            mailer: &mailer,
            tokens: tokens.as_ref().filter(|_| case["secret"] != false),
            origin: "https://eno.vn",
            max_sends: u32::try_from(case["max"].as_u64().unwrap_or(200)).unwrap(),
            clock: &script,
        };
        let began = DbTime::from_millis(begin + case["began"].as_i64().unwrap_or(0)).unwrap();
        let run = send_message_emails(&plan, &script, began, &deps).await;
        let run = json!({
            "sent": run.sent, "failed": run.failed, "invalid": run.invalid, "unknown": run.unknown,
            "skipped": run.skipped, "stopped": run.stopped, "left": run.left,
        });
        assert_eq!(run, case["run"], "{name}");
        let world = script.world();
        assert_eq!(Value::from(world.events.clone()), case["events"], "{name}");
        assert_eq!(world.clock - begin, case["took"], "{name}");
        n += 1;
    }
    assert!(n >= 60, "{n}");
}
