//! Expected values from `oracle/pure.ts` (the query) and `oracle/db.ts` (the route on a throwaway database, with this [`Script`] in the
//! place of the send loop).
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use sha2::{Digest, Sha256};

use super::*;
use crate::message_email_run;
use crate::read_unanswered::tests::{NOW, Tables, claim_time, cx, left, list, run as sql, tables};

const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";

#[test]
fn reads_the_dry_run_as_the_typescript_does() {
    let cases: Vec<(String, Option<bool>)> = serde_json::from_str(include_str!(
        "../../tests/fixtures/area-cron-reply-reminders-1-dry.json"
    ))
    .unwrap();
    assert!(cases.len() > 300);
    for (query, want) in cases {
        assert_eq!(read_dry_run(&query), want, "{query:?}");
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, secret: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = secret {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Whatever starts a run fails on its first question: there is no database.
#[tokio::test]
async fn who_may_start_a_run() {
    let word = Some("Bearer word");
    let mail = [("CRON_SECRET", "word"), ("RESEND_API_KEY", "none")];
    let with_mail = cx(NO_DATABASE, &mail);
    let without_mail = cx(NO_DATABASE, &mail[..1]);
    let without_secret = cx(NO_DATABASE, &mail[1..]);
    let forbidden = (401, r#"{"error":"forbidden"}"#);
    let started = (500, r#"{"error":"internal_error"}"#);
    let bad = (400, r#"{"error":"bad_request"}"#);
    let disabled = (200, r#"{"ok":true,"mail":"disabled"}"#);
    for (cx, method, query, secret, want) in [
        (&with_mail, Method::GET, "?dryRun=1", None, forbidden),
        (
            &with_mail,
            Method::GET,
            "?dry=x",
            Some("Bearer no"),
            forbidden,
        ),
        (&with_mail, Method::GET, "", Some("word"), forbidden),
        (&without_secret, Method::GET, "", Some("Bearer "), forbidden),
        (&with_mail, Method::GET, "?dry=x", word, bad),
        (&without_mail, Method::GET, "?dry=x", word, bad),
        (&with_mail, Method::GET, "", word, started),
        (&without_mail, Method::GET, "", word, disabled),
        (&without_mail, Method::GET, "?dryRun=0", word, disabled),
        // A dry run does not ask whether there is mail.
        (&without_mail, Method::GET, "?dryRun=1", word, started),
        (&with_mail, Method::HEAD, "", word, (405, "")),
        (&with_mail, Method::HEAD, "", None, (405, "")),
        (&with_mail, Method::OPTIONS, "", word, (204, "")),
        (&with_mail, Method::POST, "", word, (405, "")),
        (&with_mail, Method::PUT, "", word, (405, "")),
        (&with_mail, Method::PATCH, "", word, (405, "")),
        (&with_mail, Method::DELETE, "", word, (405, "")),
    ] {
        let (status, body) = ask(cx, method.clone(), query, secret).await;
        assert_eq!((status, body.as_str()), want, "{method} {query} {secret:?}");
    }
}

/// `sendMessageEmails` of `oracle/db.ts`: claims, renders, releases what the script says, and answers what the script says.
struct Script {
    runs: Mutex<VecDeque<Value>>,
    calls: Mutex<Vec<Value>>,
}

impl Post for Script {
    async fn send<J: MessageEmailJob>(
        &self,
        plan: &[J::Entry],
        job: &J,
        started_at: DbTime,
    ) -> MessageEmailRun {
        let script = self.runs.lock().unwrap().pop_front().unwrap();
        let mut mails = Vec::new();
        for (i, entry) in plan.iter().enumerate() {
            let to = job.address_of(entry);
            let id = job.profile_id(entry);
            let mut mail = None;
            if to.as_ref().is_some_and(|to| !to.is_empty())
                && let Some(claimed) = job.claim(entry, claim_time()).await.unwrap()
            {
                let link = format!("https://eno.vn/unsubscribe?token={id}&list={}", job.list());
                let text = job.render(entry, &claimed, &link).unwrap();
                let hash = Sha256::digest(format!("{}\0{}", text.html, text.text));
                let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
                mail = Some(json!([text.subject, hash]));
                if list(&script["release"]).contains(&json!(i)) {
                    job.release(entry, claim_time(), &claimed).await.unwrap();
                }
            }
            mails.push(json!([id, to, mail]));
        }
        let started = started_at.millis() - NOW;
        let call = json!([job.name(), job.list(), job.key_prefix(), started, mails]);
        self.calls.lock().unwrap().push(call);
        let count = |name: &str| script["run"][name].as_u64().unwrap();
        let small = |name: &str| u32::try_from(count(name)).unwrap();
        MessageEmailRun {
            sent: small("sent"),
            failed: small("failed"),
            invalid: small("invalid"),
            unknown: small("unknown"),
            skipped: small("skipped"),
            stopped: script["run"]["stopped"].as_str().map(str::to_owned),
            left: usize::try_from(count("left")).unwrap(),
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_runs_as_the_typescript() {
    let Tables {
        _turn,
        cx,
        mut admin,
        worlds,
    } = tables().await;
    let (mut mails, mut n) = (0, 0);
    for world in &worlds {
        for recorded in list(&world["runs"]) {
            sql(&mut admin, &world["data"]).await;
            let post = Script {
                runs: Mutex::new(list(&recorded["plan"]).iter().cloned().collect()),
                calls: Mutex::default(),
            };
            let now = NOW + recorded["shift"].as_i64().unwrap();
            let now = DbTime::from_millis(now).unwrap();
            let query = recorded["query"].as_str().unwrap().trim_start_matches('?');
            let dry = read_dry_run(query).unwrap();
            let (status, body) = run(cx.clone(), &post, now, dry).await.unwrap();
            assert_eq!(status.as_u16(), recorded["status"], "{n} {query}");
            assert_eq!(body.to_string(), recorded["body"], "{n} {query}");
            let calls = Value::from(post.calls.into_inner().unwrap());
            assert_eq!(calls, recorded["calls"], "{n} {query}");
            assert_eq!(left(&mut admin).await, recorded["left"], "{n} {query}");
            for call in list(&calls) {
                mails += list(&call[4]).iter().filter(|m| !m[2].is_null()).count();
            }
        }
        // Through the router, by the real clock: the made-up threads are long past.
        let (status, body) = ask(&cx, Method::GET, "?dryRun=1", Some("Bearer word")).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.starts_with(r#"{"ok":true,"dryRun":true,"unread":"#));
        assert!(body.ends_with(r#","tokens":true}"#) && body.len() < 200);
        n += 1;
    }
    assert!(mails > 10, "{mails}");
}

/// The real loop and mailer. Only the clock is the recording's.
struct Mails {
    resend: Resend,
    clock: message_email_run::tests::Script,
}

impl Post for Mails {
    async fn send<J: MessageEmailJob>(
        &self,
        plan: &[J::Entry],
        job: &J,
        started_at: DbTime,
    ) -> MessageEmailRun {
        let deps = RunDeps {
            mailer: &self.resend.mailer,
            tokens: self.resend.tokens.as_ref(),
            origin: &self.resend.origin,
            max_sends: MAX_SENDS_PER_RUN,
            clock: &self.clock,
        };
        send_message_emails(plan, job, started_at, &deps).await
    }
}

/// `oracle/reminders.ts` of `shared-lib_teachers-4`: every email with its headers and key, every pause, and the rows after it.
/// `TEACHERS_4_REMINDERS_FULL=<file>` takes the full recording.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_runs_with_the_real_loop() {
    let Tables {
        _turn,
        cx: known,
        mut admin,
        worlds,
    } = tables().await;
    let full = std::env::var("TEACHERS_4_REMINDERS_FULL").ok();
    let full = full.map(|file| std::fs::read_to_string(file).unwrap());
    let few = include_str!("../../tests/fixtures/shared-lib_teachers-4-reminders.jsonl");
    let clock = message_email_run::tests::Script::default();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let resend = format!("http://{}", listener.local_addr().unwrap());
    message_email_run::tests::stand_in(listener, clock.clone());
    let settings = [
        ("CRON_SECRET", "cron-secret"),
        ("RESEND_API_KEY", "re_test"),
        ("RESEND_BASE_URL", &resend),
    ];
    let cx = Cx {
        db: known.db.clone(),
        fetch: eno_fetch::Fetch::inside(eno_fetch::HangUp::Fails, &[&resend]).unwrap(),
        ..cx(NO_DATABASE, &settings)
    };
    let post = Mails {
        resend: Resend::of(&cx),
        clock: clock.clone(),
    };
    let (mut mails, mut n) = (0, 0);
    for line in full.as_deref().unwrap_or(few).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (name, world) = (&case["name"], case["world"].as_u64().unwrap());
        sql(&mut admin, &worlds[usize::try_from(world).unwrap()]["data"]).await;
        let now = NOW + case["shift"].as_i64().unwrap();
        *clock.world() = message_email_run::tests::World {
            clock: now,
            events: Vec::new(),
            answers: list(&case["answers"]).to_vec().into_iter(),
        };
        let started = DbTime::from_millis(now).unwrap();
        let (status, body) = run(cx.clone(), &post, started, false).await.unwrap();
        assert_eq!(status.as_u16(), case["status"], "{world} {name}");
        assert_eq!(body.to_string(), case["body"], "{world} {name}");
        let (events, took) = {
            let world = clock.world();
            (Value::from(world.events.clone()), world.clock - now)
        };
        mails += list(&events).iter().filter(|e| e[0] == "send").count();
        assert_eq!(events, case["events"], "{world} {name}");
        assert_eq!(took, case["took"], "{world} {name}");
        assert_eq!(left(&mut admin).await, case["left"], "{world} {name}");
        n += 1;
    }
    assert!(n >= 30 && mails > 80, "{n} {mails}");
}
