//! The three call routes against `oracle/calls.ts`. What `lib/calls/server` does is played by a script in both languages: each case says
//! what the helpers answer, and the log says what they were asked, in their order. The limiter and the store of the "once a day" are real.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck, sqlx};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::{
    super::{conversations_id_call_consent, conversations_id_call_request},
    *,
};

/// The helpers of `lib/calls/server`. A test has a thread of its own, with all of its tasks, so the script is the thread's.
#[allow(
    clippy::unused_async,
    clippy::needless_pass_by_value,
    clippy::trivially_copy_pass_by_ref
)]
pub(in super::super) mod stand_ins {
    use std::cell::RefCell;

    use eno_base::calls_types::CallState;
    use eno_db::sqlx;

    use super::*;
    use crate::{
        server_config::{CallsConfig, CallsMode},
        server_eligibility::Refusal,
        server_http::{PeerCard, RelayForClient},
        server_relay::RelayGrant,
        server_session::{CallSessionRow, EndedCallRow},
    };

    #[derive(Default)]
    pub(super) struct Played {
        pub(super) script: Value,
        pub(super) me: Option<Uuid>,
        pub(super) log: Vec<String>,
        /// After the answer.
        pub(super) after: Vec<String>,
    }

    thread_local! {
        pub(super) static PLAYED: RefCell<Played> = RefCell::default();
    }

    /// `P01` stands for the person 01.
    pub(super) fn short(text: &str) -> String {
        text.replace("00000000-0000-4000-8000-0000000000", "P")
    }

    pub(super) fn person(n: usize) -> Uuid {
        format!("00000000-0000-4000-8000-0000000000{n:02}")
            .parse()
            .unwrap()
    }

    fn say(line: String) {
        PLAYED.with_borrow_mut(|played| played.log.push(short(&line)));
    }

    fn later(line: String) {
        PLAYED.with_borrow_mut(|played| played.after.push(short(&line)));
    }

    fn script(key: &str) -> Value {
        PLAYED.with_borrow(|played| played.script[key].clone())
    }

    fn down() -> DbError {
        DbError::from(sqlx::Error::PoolClosed)
    }

    fn fails(key: &str) -> Result<Value, DbError> {
        match script(key) {
            Value::String(text) if text == "!" => Err(down()),
            other => Ok(other),
        }
    }

    fn refusal(code: &Value) -> Refusal {
        let error: CallRefusalCode = serde_json::from_value(code.clone()).unwrap();
        let many = matches!(
            error,
            CallRefusalCode::RateLimited | CallRefusalCode::CallsCooldown
        );
        let status = if many {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            StatusCode::FORBIDDEN
        };
        Refusal { error, status }
    }

    pub(in super::super::super) fn counterpart_of(
        thread: &ConversationForCall,
        me: Uuid,
    ) -> Option<Uuid> {
        if thread.buyer_profile_id == me {
            thread.seller_profile_id
        } else if thread.seller_profile_id == Some(me) {
            Some(thread.buyer_profile_id)
        } else {
            None
        }
    }

    pub(in super::super::super) async fn load_conversation_for_call(
        _: &Db,
        id: &str,
    ) -> Result<Option<ConversationForCall>, DbError> {
        say(format!("load {id}"));
        if fails("thread")? == "none" {
            return Ok(None);
        }
        let side = |key, usual| {
            let known = PLAYED.with_borrow(|played| played.script.get(key).cloned());
            match known {
                Some(Value::String(id)) => Some(id.parse().unwrap()),
                Some(_) => None,
                None => Some(person(usual)),
            }
        };
        Ok(Some(ConversationForCall {
            id: id.to_owned(),
            buyer_profile_id: side("buyer", 1).unwrap(),
            seller_profile_id: side("seller", 2),
            seller_id: "s".to_owned(),
            listing_id: Some("L".to_owned()),
            visa_application_id: None,
            listing_type: Some("sell".to_owned()),
        }))
    }

    pub(in super::super::super) async fn call_permit(
        _: &Cx,
        thread: &ConversationForCall,
        me: Uuid,
        media: CallMedia,
        _: DbTime,
    ) -> Result<Result<Permit, Refusal>, Error> {
        say(format!("permit {me} {}", media.as_str()));
        let answer = fails(media.as_str())?;
        if answer.is_string() {
            return Ok(Err(refusal(&answer)));
        }
        Ok(Ok(Permit {
            callee_id: counterpart_of(thread, me).unwrap_or(person(3)),
            teacher_thread: false,
            config: Arc::new(CallsConfig {
                mode: CallsMode::All,
                cohort: std::collections::HashSet::new(),
                video: true,
                relay: RelayProvider::Cloudflare,
                read_ok: true,
            }),
        }))
    }

    pub(in super::super::super) async fn thread_permit_refusal(
        _: &Cx,
        _: &ConversationForCall,
        me: Uuid,
    ) -> Result<Option<Refusal>, Error> {
        say(format!("thread {me}"));
        let answer = fails("permit")?;
        Ok(answer.is_string().then(|| refusal(&answer)))
    }

    pub(in super::super::super) async fn has_call_consent(
        _: &Cx,
        thread: &str,
        from: Uuid,
        to: Uuid,
    ) -> Result<bool, DbError> {
        say(format!("consent {thread} {from} {to}"));
        let last = |id: Uuid| id.to_string().split_off(35);
        let asked = json!(format!("{}>{}", last(from), last(to)));
        let given = fails("consent")?;
        Ok(given.as_array().is_some_and(|given| given.contains(&asked)))
    }

    pub(in super::super::super) async fn set_call_consent(
        _: &Cx,
        thread: &str,
        from: Uuid,
        to: Uuid,
        allow: bool,
        words: &str,
    ) -> Result<(), DbError> {
        say(format!("set {thread} {from} {to} {allow} {words}"));
        fails("set").map(drop)
    }

    pub(in super::super::super) async fn call_limit_refusal(
        _: &Cx,
        me: Uuid,
        callee: Uuid,
        _: DbTime,
    ) -> Result<Option<Refusal>, DbError> {
        say(format!("limit {me} {callee}"));
        let answer = fails("limit")?;
        Ok(answer.is_string().then(|| refusal(&answer)))
    }

    pub(in super::super::super) async fn write_call_request(
        _: &Cx,
        thread: &str,
        me: Uuid,
        callee: Uuid,
    ) -> Result<bool, Error> {
        say(format!("card {thread} {me} {callee}"));
        Ok(fails("card")? != false)
    }

    pub(in super::super) fn relay_configured(_: &Config, _: &RelayProvider) -> bool {
        say("configured cloudflare".to_owned());
        script("configured") != false
    }

    pub(in super::super) async fn mint_relay_credential(
        _: &Cx,
        _: &RelayProvider,
        _: DbTime,
    ) -> Option<RelayGrant> {
        say("mint cloudflare".to_owned());
        (script("mint") != false).then(|| RelayGrant {
            provider: RelayProvider::Cloudflare,
            ice_servers: vec![json!({
                "urls": ["turn:turn.example.test:3478?transport=udp"], "username": "u1", "credential": "c \"1\""
            })],
            handle: "u1".to_owned(),
            expires_at: 1_766_000_000_123.0,
        })
    }

    pub(in super::super) async fn revoke_relay_credential(
        _: &Cx,
        _: &RelayProvider,
        handle: Option<&str>,
    ) {
        later(format!("revoke cloudflare {}", handle.unwrap_or("-")));
    }

    pub(in super::super) fn relay_for_client(grant: &RelayGrant) -> RelayForClient {
        RelayForClient {
            provider: grant.provider,
            ice_servers: grant.ice_servers.clone(),
            ice_transport_policy: "relay",
            expires_at: grant.expires_at,
        }
    }

    pub(in super::super) async fn peer_card(
        _: &Db,
        peer: Option<Uuid>,
        buyer: Option<Uuid>,
    ) -> Result<PeerCard, Error> {
        say(format!("peer {} {}", peer.unwrap(), buyer.unwrap()));
        fails("peer")?;
        Ok(PeerCard {
            name: Some("Trần \"A\"".to_owned()),
            avatar_url: None,
            verified: true,
            member_since: Some("2026-01-01T00:00:00.000Z".to_owned()),
            side: Some(if buyer == peer { "buyer" } else { "seller" }.to_owned()),
        })
    }

    fn call(id: Uuid) -> EndedCallRow {
        EndedCallRow {
            row: CallSessionRow {
                id,
                conversation_id: String::new(),
                caller_id: None,
                callee_id: None,
                media: CallMedia::Audio,
                state: CallState::Ended,
                end_reason: None,
                protocol_version: 2,
                relay_provider: RelayProvider::Cloudflare,
                caller_tab: String::new(),
                callee_tab: None,
                caller_hold: None,
                caller_hold_seq: None,
                callee_hold: None,
                callee_hold_seq: None,
                caller_relay_user: None,
                callee_relay_user: None,
                caller_caps: None,
                callee_caps: None,
                ringing_at: DbTime::now(),
                accepted_at: None,
                connected_at: None,
                ended_at: None,
            },
            connected_secs: None,
        }
    }

    fn ended(reasons: &Value, first: usize) -> Vec<Ended> {
        let reasons = reasons.as_array().into_iter().flatten();
        let ended = reasons.enumerate().map(|(i, reason)| Ended {
            call: call(person(first + i)),
            reason: reason.as_str().unwrap().parse().unwrap(),
        });
        ended.collect()
    }

    pub(in super::super) async fn abandon_start(
        _: &Cx,
        thread: &str,
        me: Uuid,
        start_id: &str,
    ) -> Result<Vec<Ended>, Error> {
        say(format!("abandon {thread} {me} {start_id}"));
        Ok(ended(&fails("given")?, 90))
    }

    pub(in super::super) async fn sweep_stale(
        _: &Cx,
        options: SweepOptions,
    ) -> Result<Vec<Ended>, Error> {
        assert!(!options.kill_all && options.only_call.is_none());
        let person = options.only_profile.unwrap();
        say(format!("sweep {person} {} - -", options.limit.unwrap()));
        let me = PLAYED.with_borrow(|played| played.me);
        let stale = fails("stale")?;
        Ok(ended(&stale[usize::from(me != Some(person))], 80))
    }

    pub(in super::super) async fn start_call(_: &Cx, i: StartInput) -> Result<StartResult, Error> {
        assert_eq!(i.relay, RelayProvider::Cloudflare);
        say(format!(
            "start {} {} {} {} {} cloudflare {} {} {} {}",
            i.conversation_id,
            i.caller_id,
            i.callee_id,
            i.media.as_str(),
            i.protocol_version,
            i.caller_tab,
            js_compat::json::stringify(&i.caller_caps).unwrap(),
            i.caller_relay_user,
            i.start_id
        ));
        let call_id = person(77);
        let kind = fails("start")?;
        Ok(match kind.as_str().unwrap_or("ringing") {
            "ringing" => StartResult::Ringing { call_id },
            "merge" => StartResult::Merge { call_id },
            "unavailable" => StartResult::Unavailable(Box::new(call(call_id))),
            "busy_self" => StartResult::BusySelf,
            "blocked" => StartResult::Blocked,
            "consent_required" => StartResult::ConsentRequired,
            _ => StartResult::Abandoned,
        })
    }

    pub(in super::super) async fn after_call_ended(
        _: &Cx,
        before: EndedCallRow,
        reason: CallEndReason,
    ) {
        later(format!("ended {} {}", before.row.id, reason.as_str()));
    }

    pub(in super::super) async fn send_ring_push(_: &Cx, ring: RingRow) {
        later(format!(
            "ring {} {} {} {} {}",
            ring.id,
            ring.conversation_id,
            ring.caller_id.unwrap(),
            ring.callee_id.unwrap(),
            ring.media.as_str()
        ));
    }
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-conversations-1-calls-1.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-1-calls-2.jsonl"),
);

/// A stand-in for the auth server, which no request here needs: the token is not judged by it.
fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut one = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                got.push(one[0]);
            }
            let body = json!({ "id": stand_ins::person(1) }).to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub }));
    format!("{}.{claims}.c2ln", part(json!({ "alg": "HS256" })))
}

#[derive(Debug, Default, Deserialize)]
struct Step {
    r: String,
    who: Option<String>,
    id: Option<String>,
    body: Option<String>,
    times: Option<usize>,
    sql: Option<String>,
    /// Decisions 21 and 27.
    own: Option<(u16, String)>,
}

/// `<<x*9>>` is nine times x.
fn long(text: &str) -> String {
    let mut parts = text.split("<<");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (packed, rest) = part.split_once(">>").unwrap();
        let (one, times) = packed.rsplit_once('*').unwrap();
        out += &one.repeat(times.parse().unwrap());
        out += rest;
    }
    out
}

fn path_of(step: &Step) -> String {
    let id = step.id.as_deref().unwrap_or("k1");
    let id: String = id.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let route = match &*step.r {
        "consent" | "allow" => "call-consent",
        "ask" => "call-request",
        _ => "call",
    };
    format!("/api/conversations/{id}/{route}")
}

async fn send(cx: &Cx, method: Method, step: &Step) -> (u16, String, Option<String>, String) {
    let mut request = Request::builder().method(method).uri(path_of(step));
    if let Some(who) = &step.who {
        request = request.header("authorization", format!("Bearer {}", token(who)));
    }
    let body = step.body.as_deref().map(long);
    let request = request
        .body(body.map_or_else(Body::empty, Body::from))
        .unwrap();
    let all = routes()
        .merge(conversations_id_call_consent::routes())
        .merge(conversations_id_call_request::routes());
    let service = any_service(all.with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let header = |name| head.headers.get(name).map(|value| value.to_str().unwrap());
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let mut body = String::from_utf8(body.to_vec()).unwrap();
    let kind = (!body.is_empty()).then_some(JSON_CONTENT_TYPE);
    assert_eq!(header(header::CONTENT_TYPE), kind);
    if let Some((before, wait)) = body.split_once(r#""retryAfterSeconds":"#) {
        assert_eq!(header(header::RETRY_AFTER), wait.strip_suffix('}'));
        body = format!(r#"{before}"retryAfterSeconds":0}}"#);
    }
    let wait = header(header::RETRY_AFTER).map(|_| "wait".to_owned());
    let allow = header(header::ALLOW).unwrap_or_default().to_owned();
    (head.status.as_u16(), body, wait, allow)
}

fn method_of(step: &Step) -> Method {
    match &*step.r {
        "button" | "consent" => Method::GET,
        "abandon" => Method::DELETE,
        _ => Method::POST,
    }
}

#[tokio::test]
async fn the_methods_next_answers_itself() {
    let cx = cx(NOWHERE, &auth_server());
    for (route, allow, other) in [
        ("button", "DELETE, GET, HEAD, OPTIONS, POST", Method::PUT),
        ("consent", "GET, HEAD, OPTIONS, POST", Method::DELETE),
        ("ask", "OPTIONS, POST", Method::GET),
    ] {
        let step = Step {
            r: route.to_owned(),
            ..Step::default()
        };
        let (status, body, _, allowed) = send(&cx, Method::OPTIONS, &step).await;
        assert_eq!((status, &*body, &*allowed), (204, "", allow));
        let (status, body, ..) = send(&cx, other, &step).await;
        assert_eq!((status, &*body), (405, ""));
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    script: Value,
    steps: Vec<Step>,
    /// The store is away, and this brings it back.
    undo: Option<String>,
    answers: Vec<Answer>,
}

/// Status, body, whether there is a `Retry-After`, what the helpers were asked, the work after the answer, the store.
type Answer = (
    u16,
    String,
    Option<String>,
    Vec<String>,
    Vec<String>,
    String,
);

const STORE: &str = "SELECT coalesce(string_agg(key || ' ' || value::text || ' ' || round(extract(epoch FROM expires_at - now()) / 100), chr(10) ORDER BY key), '') FROM kv_store WHERE expires_at > now()";

async fn run(on: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(on).await.unwrap();
}

/// `AREA_CONVERSATIONS_1_CALLS_DB` is `W/bin/fleetdb area-conversations-1-calls`; two of its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_questions_as_typescript() {
    let url = std::env::var("AREA_CONVERSATIONS_1_CALLS_DB").unwrap();
    let throwaway = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(throwaway, "not the throwaway database");
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let auth = auth_server();
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in CASES.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, "DELETE FROM rl_window; DELETE FROM kv_store").await;
        if case.undo.is_some() {
            let away = "ALTER FUNCTION kv_set(text, jsonb, integer, boolean) RENAME TO kv_away";
            run(&mut owner, away).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, mut expected) in case.steps.iter().zip(case.answers) {
            if let Some(sql) = &step.sql {
                run(&mut owner, sql).await;
            }
            let cx = cx(&url, &auth);
            let play = || {
                stand_ins::PLAYED.set(stand_ins::Played {
                    script: case.script.clone(),
                    me: step.who.as_deref().map(|who| who.parse().unwrap()),
                    ..stand_ins::Played::default()
                });
            };
            for _ in 1..step.times.unwrap_or(1) {
                play();
                send(&cx, method_of(step), step).await;
            }
            // Of the last one alone.
            tokio::task::yield_now().await;
            play();
            let (status, body, wait, _) = send(&cx, method_of(step), step).await;
            assert!(cx.db.shutdown(Duration::from_secs(10)).await);
            let played = stand_ins::PLAYED.take();
            let store: String = sqlx::query_scalar(STORE)
                .fetch_one(&mut owner)
                .await
                .unwrap();
            let mut got: Answer = (
                status,
                body,
                wait,
                played.log,
                played.after,
                stand_ins::short(&store),
            );
            // Decision 21: half of a surrogate pair.
            let read = |line: &String| long(line).replace(r"\ud800", "\u{fffd}");
            expected.3 = expected.3.iter().map(read).collect();
            // Of two questions asked at once, the second is not asked when the first has failed.
            if status == 500 && expected.3.starts_with(&got.3) {
                expected.3.truncate(got.3.len());
            }
            if let Some((status, body)) = &step.own {
                (expected.0, expected.1) = (*status, body.clone());
                (expected.3, expected.4, expected.5) = <_>::default();
                (got.3, got.4) = <_>::default();
            }
            if got != expected {
                let name = &case.name;
                wrong.push(format!("{name}: {step:?}\n{got:?}\nnot\n{expected:?}"));
            }
            steps += 1;
        }
        if let Some(undo) = &case.undo {
            run(&mut owner, undo).await;
        }
    }
    println!("{steps} steps, {} wrong", wrong.len());
    wrong.truncate(15);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 400, "{steps}");
}
