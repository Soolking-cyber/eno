//! Answers, effects and rows recorded from TypeScript by `oracle/routes.ts`, for all ten routes. There the caller was mocked; here a token
//! names the same person and a stand-in auth server accepts it.

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, Executor, PgConnection},
};
use eno_fetch::Fetch;
use js_compat::base64;
use regress::{Match, Regex};
use serde::Deserialize;
use serde_json::json;

use super::*;
use script::{World, effects, set_world};

/// What decides, or reaches a relay or a push service, played from the script of a step, as the recorder does in TypeScript. What was asked
/// of it is written down.
pub(super) mod script {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use eno_base::calls_types::CallEndReason::{
        Cancelled, Declined, Hangup, Lost, MediaFailed, ProtocolMismatch,
    };

    use super::*;
    use crate::{
        sdp_guard::Relays,
        server_config::{CallsConfig, CallsMode, RelayProvider},
        server_eligibility::{ConversationForCall, Permit, Refusal},
        server_relay::RelayGrant,
        server_session::{EndInput, end_call},
    };

    #[derive(Clone, Deserialize)]
    #[serde(default)]
    pub(crate) struct World {
        permit: String,
        convo: bool,
        live: String,
        mint: Option<String>,
        /// `true`, `false` or `"throw"`.
        enabled: Value,
        video: bool,
        relay: bool,
        pub(crate) real: bool,
    }

    impl Default for World {
        fn default() -> Self {
            Self {
                permit: "ok".to_owned(),
                convo: true,
                live: String::new(),
                mint: Some("h-1".to_owned()),
                enabled: json!(true),
                video: true,
                relay: true,
                real: false,
            }
        }
    }

    static WORLD: Mutex<Option<World>> = Mutex::new(None);
    static EFFECTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub(crate) fn effects() -> MutexGuard<'static, Vec<String>> {
        EFFECTS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_world(world: World) {
        *WORLD.lock().unwrap() = Some(world);
    }

    fn world() -> World {
        WORLD.lock().unwrap().clone().unwrap_or_default()
    }

    fn say(what: String) {
        effects().push(what);
    }

    fn id(person: Option<Uuid>) -> String {
        person.map_or_else(String::new, |id| id.to_string())
    }

    fn thrown() -> Error {
        Error::Other("x".to_owned())
    }

    pub(crate) async fn calls_enabled_for(
        _: &Cx,
        person: Uuid,
    ) -> Result<(bool, Arc<CallsConfig>), DbError> {
        say(format!("enabled {person}"));
        let world = world();
        let enabled = world
            .enabled
            .as_bool()
            .ok_or(DbError::from(eno_db::sqlx::Error::PoolTimedOut))?;
        Ok((enabled, config(&world)))
    }

    fn config(world: &World) -> Arc<CallsConfig> {
        Arc::new(CallsConfig {
            mode: CallsMode::All,
            cohort: [].into(),
            video: world.video,
            relay: RelayProvider::Cloudflare,
            read_ok: true,
        })
    }

    pub(crate) fn relay_configured(_: &Cx, _: RelayProvider) -> bool {
        world().relay
    }

    pub(crate) fn relay_allow_list(_: &Cx, provider: RelayProvider) -> Relays {
        Relays::new((provider == RelayProvider::Cloudflare).then_some("104.30.0.0/16"))
    }

    pub(crate) async fn load_conversation_for_call(
        _: &Db,
        id: &str,
    ) -> Result<Option<ConversationForCall>, DbError> {
        Ok(world().convo.then(|| ConversationForCall {
            id: id.to_owned(),
            buyer_profile_id: Uuid::nil(),
            seller_profile_id: None,
            seller_id: String::new(),
            listing_id: None,
            visa_application_id: None,
            listing_type: None,
        }))
    }

    pub(crate) async fn call_permit(
        _: &Cx,
        convo: &ConversationForCall,
        caller: Uuid,
        media: CallMedia,
        _: DbTime,
    ) -> Result<Result<Permit, Refusal>, Error> {
        say(format!("permit {} {caller} {}", convo.id, media.as_str()));
        Ok(match &*world().permit {
            "throw" => return Err(thrown()),
            "ok" => Ok(Permit {
                callee_id: Uuid::nil(),
                teacher_thread: false,
                config: config(&world()),
            }),
            refusal => Err(Refusal {
                error: serde_json::from_value(json!(refusal)).unwrap(),
                status: StatusCode::FORBIDDEN,
            }),
        })
    }

    pub(crate) async fn live_call_refusal(
        _: &Cx,
        caller: Option<Uuid>,
        callee: Option<Uuid>,
        media: CallMedia,
    ) -> Result<Option<CallEndReason>, Error> {
        say(format!(
            "live {} {} {}",
            id(caller),
            id(callee),
            media.as_str()
        ));
        match &*world().live {
            "throw" => Err(thrown()),
            "" => Ok(None),
            reason => Ok(Some(reason.parse().unwrap())),
        }
    }

    pub(crate) async fn mint_relay_credential(
        _: &Cx,
        provider: RelayProvider,
        _: DbTime,
    ) -> Option<RelayGrant> {
        say(format!("mint {}", provider.as_str()));
        world().mint.map(|handle| RelayGrant {
            provider,
            ice_servers: vec![json!({ "urls": ["turn:x"], "username": "u", "credential": "c" })],
            handle,
            expires_at: 1_790_000_000_123.0,
        })
    }

    pub(crate) async fn revoke_relay_credential(
        _: &Cx,
        provider: RelayProvider,
        handle: Option<&str>,
    ) {
        say(format!("revoke {} {}", provider.as_str(), handle.unwrap()));
    }

    pub(crate) async fn after_call_ended(_: &Cx, before: EndedCallRow, reason: CallEndReason) {
        let row = before.row;
        let relay = row.caller_relay_user.unwrap();
        let (state, reason) = (row.state.as_str(), reason.as_str());
        say(format!("ended {} {state} {relay} {reason}", row.id));
    }

    pub(crate) async fn replace_ring_push(_: &Cx, row: &CallSessionRow, text: &str, named: bool) {
        say(format!(
            "push {} {} {text} {named}",
            row.id,
            row.state.as_str()
        ));
    }

    /// Whom it was asked about.
    pub(crate) async fn peer_card(
        _: &Db,
        peer: Option<Uuid>,
        buyer: Option<Uuid>,
    ) -> Result<PeerCard, Error> {
        Ok(PeerCard {
            name: peer.map(|id| id.to_string()),
            avatar_url: buyer.map(|id| id.to_string()),
            verified: false,
            member_since: None,
            side: None,
        })
    }

    /// The rules of `server_http::end_by_participant`, but what is owed goes to the script. [`super::a_phone_that_leaves`] runs the real one.
    pub(crate) async fn end_by_participant(
        cx: &Cx,
        row: &CallSessionRow,
        role: CallRole,
        person: Uuid,
        tab: &str,
        claimed: CallEndReason,
    ) -> Result<Option<EndedCallRow>, ApiError> {
        if world().real {
            return crate::server_http::end_by_participant(cx, row, role, person, tab, claimed)
                .await;
        }
        let wrong_tab = ApiError::new(code!("wrong_tab"), StatusCode::CONFLICT);
        if row.state == CallState::Ended {
            return Ok(None);
        }
        if role == CallRole::Caller && tab != row.caller_tab {
            return Err(wrong_tab);
        }
        let (reason, from_states): (_, &'static [CallState]) = if row.state == CallState::Ringing {
            let caller = role == CallRole::Caller;
            (
                if caller { Cancelled } else { Declined },
                &[CallState::Ringing],
            )
        } else {
            if role == CallRole::Callee && Some(tab) != row.callee_tab.as_deref() {
                return Err(wrong_tab);
            }
            let own = [Hangup, Lost, MediaFailed, ProtocolMismatch].contains(&claimed);
            (
                if own { claimed } else { Hangup },
                &[CallState::Accepted, CallState::Ready, CallState::Connected],
            )
        };
        let input = EndInput {
            call_id: row.id,
            reason,
            from_states: Some(from_states),
            profile_id: Some(person),
        };
        let ended = end_call(cx, input).await?;
        if let Some(call) = ended.clone() {
            owe_after_end(cx, call, reason);
        }
        Ok(ended)
    }
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const ME: &str = "00000000-0000-4000-8000-000000000001";
const CALL: &str = "c1111111-1111-4111-8111-11111111111a";

/// A server on this machine that knows everybody.
fn auth_server() -> String {
    let body = json!({ "id": ME, "email": "me@example.test" }).to_string();
    let size = body.len();
    let answer =
        format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}");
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
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, settings: &[(&str, &str)]) -> Cx {
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn signed_in_cx(database: &str, auth: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    cx(database, &settings)
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub }));
    format!("{head}.{claims}.c2ln")
}

fn all_routes() -> Router<Cx> {
    use crate::routes as r;
    [
        r::config::routes,
        r::ringing::routes,
        r::id::routes,
        r::id_state::routes,
        r::id_accept::routes,
        r::id_decline::routes,
        r::id_end::routes,
        r::id_heartbeat::routes,
        r::id_signal::routes,
        r::id_telemetry::routes,
    ]
    .iter()
    .fold(Router::new(), |all, routes| all.merge(routes()))
}

async fn send(
    cx: &Cx,
    method: Method,
    path: &str,
    who: Option<&str>,
    length: Option<&str>,
    body: impl Into<Body>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/calls/{path}"));
    if let Some(who) = who {
        request = request.header("authorization", format!("Bearer {}", token(who)));
    }
    if let Some(length) = length {
        request = request.header(header::CONTENT_LENGTH, length);
    }
    let request = request.body(body.into()).unwrap();
    let service = any_service(all_routes().with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let known = signed_in_cx(NOWHERE, &auth_server());
    let call = |rest: &str| format!("{CALL}{rest}");
    for (path, allow) in [
        ("config".to_owned(), "GET, HEAD, OPTIONS"),
        ("ringing".to_owned(), "GET, HEAD, OPTIONS"),
        (call(""), "GET, HEAD, OPTIONS"),
        (call("/state"), "GET, HEAD, OPTIONS"),
        (call("/accept"), "OPTIONS, POST"),
        (call("/decline"), "OPTIONS, POST"),
        (call("/end"), "OPTIONS, POST"),
        (call("/heartbeat"), "OPTIONS, POST"),
        (call("/signal"), "OPTIONS, POST"),
        (call("/telemetry"), "OPTIONS, POST"),
    ] {
        let ask = async |method: Method, who| send(&known, method, &path, who, None, "{").await;
        let (status, head, _) = ask(Method::OPTIONS, None).await;
        assert_eq!(
            (status, &head[header::ALLOW]),
            (204, &allow.parse().unwrap())
        );
        let (own, other) = if allow.contains("GET") {
            (Method::GET, Method::POST)
        } else {
            (Method::POST, Method::GET)
        };
        for method in [other, Method::PUT, Method::PATCH, Method::DELETE] {
            let (status, _, body) = ask(method, Some(ME)).await;
            assert_eq!((status, &*body), (405, ""), "{path}");
        }
        if path != "config" {
            // Before the limit, which cannot be asked here, and before the body.
            let (status, _, body) = ask(own.clone(), None).await;
            assert_eq!((status, &*body), (401, r#"{"error":"auth_required"}"#));
            // The limiter lets a person pass when it fails. Then a broken body is refused, or the call cannot be read.
            let expected = if own == Method::GET { 500 } else { 400 };
            assert_eq!(ask(own.clone(), Some(ME)).await.0, expected, "{path}");
            assert_eq!(ask(own.clone(), Some("nobody")).await.0, 500, "{path}");
        }
        // Settings without a sign-in service: TypeScript throws.
        let unset = cx(NOWHERE, &[]);
        let (status, _, body) = send(&unset, own, &path, Some(ME), None, "{").await;
        assert_eq!((status, &*body), (500, r#"{"error":"internal_error"}"#));
    }
    let (status, head, body) = send(&known, Method::GET, "config", None, None, "").await;
    assert_eq!(status, 200);
    assert_eq!(head[header::CACHE_CONTROL], "no-store");
    let off = r#"{"enabled":false,"video":false,"protocolVersion":2,"userId":null}"#;
    assert_eq!(body, off);
}

/// Every limit is the one of the contract.
#[test]
fn the_limits_of_the_contract() {
    let contract = include_str!("../../../../contract/rate-limits.json");
    let contract: Value = serde_json::from_str(contract).unwrap();
    let own = contract["sites"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|limit| {
            let file = limit["file"].as_str().unwrap();
            file.starts_with("src/app/api/calls/")
        });
    let own: Vec<String> = own
        .map(|limit| {
            assert_eq!(
                (&limit["window"], &limit["strict"]),
                (&json!("1 m"), &json!(false))
            );
            format!("per_minute({}, {})", limit["bucket"], limit["limit"])
        })
        .collect();
    assert_eq!(own.len(), 9);
    let sources = [
        include_str!("id.rs"),
        include_str!("ringing.rs"),
        include_str!("id_state.rs"),
        include_str!("id_accept.rs"),
        include_str!("id_decline.rs"),
        include_str!("id_end.rs"),
        include_str!("id_heartbeat.rs"),
        include_str!("id_signal.rs"),
        include_str!("id_telemetry.rs"),
    ]
    .concat();
    for limit in own {
        assert!(sources.contains(&limit), "{limit}");
    }
}

#[derive(Deserialize)]
struct Head {
    once: String,
    seeds: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Step {
    who: Option<String>,
    m: Option<String>,
    p: String,
    b: Option<String>,
    #[serde(default)]
    w: World,
    pre: Option<String>,
    post: Option<String>,
    times: Option<usize>,
    cl: Option<String>,
}

type Expected = (String, Vec<String>, String);
type Scenario = (String, Vec<Step>, Vec<Expected>);

const SEEDS: &str = include_str!("../../tests/fixtures/area-calls-1-seeds.json");
const RESET: &str = include_str!("../../tests/fixtures/shared-lib_calls_server-2-reset.sql");
const DUMP: &str = include_str!("../../tests/fixtures/shared-lib_calls_server-2-dump.sql");
/// The age of a call with a fixed date grows every ten seconds.
const OLD_AND_SHORT: &str =
    r#"SELECT left(md5(regexp_replace($1, '"ringing_at": \d{5,}', '"ringing_at": "old"')), 10)"#;
const SDP: &str = include_str!("../../tests/fixtures/area-calls-3-signal.json");

struct Replay {
    cx: Cx,
    admin: PgConnection,
    head: Head,
    texts: Vec<String>,
}

impl Replay {
    async fn open() -> Self {
        let url = std::env::var("ENO_CALLS_ROUTES_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let head: Head = serde_json::from_str(SEEDS).unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        admin.execute(RESET).await.unwrap();
        let once = AssertSqlSafe(head.once.clone());
        admin.execute(sqlx::raw_sql(once)).await.unwrap();
        let sdp: Value = serde_json::from_str(SDP).unwrap();
        Self {
            cx: signed_in_cx(&url, &auth_server()),
            admin,
            head,
            texts: serde_json::from_value(sdp["texts"].clone()).unwrap(),
        }
    }

    async fn sql(&mut self, sql: &str) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
        self.admin.execute(sql).await.unwrap();
    }

    /// The marks of the recorder: `@S0@` a description, `@X100@` a hundred x, `@N100@` a hundred levels.
    fn unfold(&self, body: &str) -> String {
        let marks = Regex::new("@([SXN])(\\d+)@").unwrap();
        replace(&marks, body, |mark, body| {
            let n: usize = body[mark.group(2).unwrap()].parse().unwrap();
            match &body[mark.group(1).unwrap()] {
                "S" => {
                    let text = js_compat::json::stringify(&self.texts[n]).unwrap();
                    text[1..text.len() - 1].to_owned()
                }
                "X" => "x".repeat(n),
                _ => "[".repeat(n) + &"]".repeat(n),
            }
        })
    }

    async fn ask(&self, step: &Step) -> (u16, HeaderMap, String) {
        let who = step.who.as_deref().map(|name| match name {
            "" => String::new(),
            name => format!(
                "00000000-0000-4000-8000-00000000000{}",
                "abcd".find(name).unwrap() + 1
            ),
        });
        let method = step.m.as_deref().unwrap_or("GET").parse().unwrap();
        let body = self.unfold(step.b.as_deref().unwrap_or_default());
        let length = step.cl.as_deref();
        send(&self.cx, method, &step.p, who.as_deref(), length, body).await
    }

    /// The first step that differs.
    async fn scenario(&mut self, seed: &str, steps: &[Step], all: &[Expected]) -> Option<String> {
        self.sql(&format!("{RESET}; TRUNCATE rl_window;")).await;
        let seed = self.head.seeds[seed].clone();
        self.sql(&seed).await;
        effects().clear();
        for (step, (answer, effects_then, rows)) in steps.iter().zip(all) {
            set_world(step.w.clone());
            if let Some(sql) = &step.pre {
                self.sql(sql).await;
            }
            for _ in 1..step.times.unwrap_or(1) {
                self.ask(step).await;
            }
            if step.times.is_some() {
                // What is started after an answer comes a little later.
                tokio::time::sleep(Duration::from_millis(50)).await;
                effects().clear();
            }
            let (status, head, body) = self.ask(step).await;
            let logged = |effect: &&String| !effect.starts_with("log ");
            let expected: Vec<&String> = effects_then.iter().filter(logged).collect();
            let began = Instant::now();
            while effects().len() < expected.len() && began.elapsed() < Duration::from_secs(5) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let mut got = std::mem::take(&mut *effects());
            got.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            if let Some(sql) = &step.post {
                self.sql(sql).await;
            }
            let cache = head
                .get(header::CACHE_CONTROL)
                .map_or("-", |value| value.to_str().unwrap());
            let said = format!("{status} {cache} {}", mask(&body));
            let dump: String = sqlx::query_scalar(DUMP)
                .bind(Vec::<Uuid>::new())
                .bind(js_compat::json::stringify(&said).unwrap())
                .fetch_one(&mut self.admin)
                .await
                .unwrap();
            let short: String = sqlx::query_scalar(OLD_AND_SHORT)
                .bind(&dump)
                .fetch_one(&mut self.admin)
                .await
                .unwrap();
            if said != *answer || got.iter().collect::<Vec<_>>() != expected || short != *rows {
                let body = step.b.as_deref().unwrap_or_default();
                let body: String = body.chars().take(300).collect();
                return Some(format!(
                    "{:?} {} {body}\n  answer   {said}\n  expected {answer}\n  effects  {got:?}\n  expected {expected:?}\n  rows {short}, expected {rows}\n  {dump}",
                    step.who, step.p
                ));
            }
        }
        None
    }

    /// How many scenarios and steps there were.
    async fn all(&mut self, lines: impl Iterator<Item = &str>) -> (usize, usize) {
        let (mut scenarios, mut count) = (0, 0);
        let mut differences = Vec::new();
        for (at, line) in lines.enumerate() {
            let (seed, steps, all): Scenario = serde_json::from_str(line).unwrap();
            assert_eq!(steps.len(), all.len());
            // Ages are rounded, so a scenario that a busy computer stretched to seconds says nothing.
            let mut tries = 0;
            loop {
                let began = Instant::now();
                let differs = self.scenario(&seed, &steps, &all).await;
                let Some(difference) = differs else { break };
                tries += 1;
                // A limit starts anew with the minute, in the middle of a scenario that fills it.
                let slow = began.elapsed() > Duration::from_secs(3)
                    || steps.iter().any(|step| step.times.is_some());
                if !slow || tries == 20 {
                    differences.push(format!("line {at}, {seed}: {difference}"));
                    break;
                }
            }
            scenarios += 1;
            count += steps.len();
        }
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        (scenarios, count)
    }
}

fn replace(what: &Regex, text: &str, with: impl Fn(&Match, &str) -> String) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for found in what.find_iter(text) {
        out.push_str(&text[done..found.start()]);
        out.push_str(&with(&found, text));
        done = found.end();
    }
    out + &text[done..]
}

/// Times of this year and what counts down, as the recorder writes them.
fn mask(body: &str) -> String {
    let times = Regex::new(r#""(ringingAt|connectedAt)":"20(2[6-9]|[3-9])[^"]*""#).unwrap();
    let body = replace(&times, body, |found, body| {
        format!(r#""{}":"T""#, &body[found.group(1).unwrap()])
    });
    let left = Regex::new(r#""(ringRemainingMs|capInMs)":(\d+)"#).unwrap();
    let body = replace(&left, &body, |found, body| {
        let ms: u64 = body[found.group(2).unwrap()].parse().unwrap();
        let name = &body[found.group(1).unwrap()];
        format!(r#""{name}":"~{}""#, ms.div_ceil(10_000))
    });
    let retry = Regex::new(r#""retryAfterSeconds":\d+"#).unwrap();
    replace(&retry, &body, |_, _| {
        r#""retryAfterSeconds":"N""#.to_owned()
    })
}

/// One after the other, because they share the tables and the script.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn on_a_database() {
    let mut replay = Replay::open().await;
    let lines = FIXTURES.iter().flat_map(|file| file.lines());
    let (scenarios, steps) = replay.all(lines).await;
    println!("{scenarios} scenarios, {steps} steps");
    assert!(scenarios >= 300);
    a_phone_that_leaves(&mut replay).await;
    if let Ok(path) = std::env::var("ENO_CALLS_ROUTES_FULL") {
        let full = std::fs::read_to_string(path).unwrap();
        println!(
            "the full recording: {:?}",
            replay.all(full.lines().skip(1)).await
        );
    }
}

const FIXTURES: &[&str] = &[
    include_str!("../../tests/fixtures/area-calls-1-routes-1.jsonl"),
    include_str!("../../tests/fixtures/area-calls-1-routes-2.jsonl"),
    include_str!("../../tests/fixtures/area-calls-1-routes-3.jsonl"),
    include_str!("../../tests/fixtures/area-calls-1-routes-4.jsonl"),
];

/// Its hang-up is carried out, and so is what is owed after it.
async fn a_phone_that_leaves(replay: &mut Replay) {
    replay.sql(RESET).await;
    let seed = replay.head.seeds["connected"].clone();
    replay.sql(&seed).await;
    replay.sql(r#"DELETE FROM "Message""#).await;
    let mut world = World::default();
    world.real = true;
    set_world(world);
    // A lock on the row holds the request up in the middle.
    let mut other = replay.admin.begin().await.unwrap();
    other
        .execute("SELECT id FROM call_session FOR UPDATE")
        .await
        .unwrap();
    let cx = replay.cx.clone();
    let asked = tokio::spawn(async move {
        let body = r#"{"tabId":"tab-a","reason":"hangup"}"#;
        send(
            &cx,
            Method::POST,
            &format!("{CALL}/end"),
            Some(ME),
            None,
            body,
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!asked.is_finished());
    asked.abort();
    assert!(asked.await.unwrap_err().is_cancelled());
    other.commit().await.unwrap();
    let began = Instant::now();
    let mut written = None;
    while written.is_none() && began.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(5)).await;
        written = sqlx::query_scalar::<_, String>(
            r#"SELECT s.state || ' ' || s.end_reason || ' ' || m.kind FROM call_session s, "Message" m WHERE m."conversationId" = 'ab'"#,
        )
        .fetch_optional(&mut replay.admin)
        .await
        .unwrap();
    }
    assert_eq!(written.as_deref(), Some("ended hangup call"));
}
