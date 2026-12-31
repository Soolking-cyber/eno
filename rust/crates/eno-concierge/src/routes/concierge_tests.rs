#![allow(clippy::unwrap_used, clippy::panic)]
//! The five routes in one router, as the server mounts them. What they must answer was recorded from the TypeScript by
//! `w/area-concierge-1/oracle/routes.ts`: `[case, step, answer]` a line, and the keys that each case leaves.

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, Bytes, to_bytes},
    handler::Handler,
    routing::any_service,
};
use eno_base::i18n_langs::Language;
use eno_bridge::Bridge;
use eno_classroom::{
    azure_speech::SpeechError,
    pace::VoiceStyle,
    session_voice::Engines,
    soniox::soniox_config,
    soniox_tts::VoiceStream,
    speech_local::{LocalSpeechConfig, SynthOpts},
    turn_stream::TurnLine,
    voices::{Voice, voice_by_id},
};
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use futures_util::{StreamExt, stream};
use js_compat::base64;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio_util::sync::CancellationToken;

use super::super::{end, start, stt_token, turn};
use super::*;
use crate::{
    config::{MIN_CHARGE_SECONDS, MODE_KEY, read_concierge_mode, remember_offer, start_session},
    turn::{ConciergeLine, ConciergeStream},
    types::PageState,
};

const ANSWERS: [&str; 2] = [
    include_str!("../../tests/fixtures/area-concierge-1-routes-1.jsonl"),
    include_str!("../../tests/fixtures/area-concierge-1-routes-2.jsonl"),
];

type Shared<T> = Arc<Mutex<T>>;

/// The long runs of a text are kept as `\u{1}c\u{2}count\u{1}`.
fn expand(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let mut parts = text.split('\u{1}');
            let mut out = parts.next().unwrap().to_owned();
            while let (Some(run), Some(rest)) = (parts.next(), parts.next()) {
                let (c, count) = run.split_once('\u{2}').unwrap();
                out.push_str(&c.repeat(count.parse().unwrap()));
                out.push_str(rest);
            }
            out.into()
        }
        Value::Array(list) => list.iter().map(expand).collect(),
        Value::Object(map) => {
            let map = map.iter().map(|(key, value)| (key.clone(), expand(value)));
            Value::Object(map.collect())
        }
        other => other.clone(),
    }
}

// ── Stand-ins ──

/// A voice that always speaks, and notes what.
#[derive(Default)]
struct Mouth(Mutex<Vec<String>>);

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
        Box::pin(async {
            Ok(VoiceStream {
                rate: 24_000.0,
                chunks: stream::iter([Ok(Bytes::from_static(&[1; 4800]))]).boxed(),
                pause_ms: 0,
                preroll_ms: None,
            })
        })
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        self.0.lock().unwrap().push(text.to_owned());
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

/// `LINES` of the script.
fn lines() -> Vec<ConciergeLine> {
    vec![
        TurnLine::Heard {
            learner_text: "x".to_owned(),
        }
        .into(),
        ConciergeLine::Go {
            href: "/?category=teachers&attr_workIn=d1".to_owned(),
            label: "Teachers · \"é\"".to_owned(),
            closes: false,
        },
        ConciergeLine::Chips {
            chips: vec!["Có".to_owned(), "No".to_owned()],
        },
        ConciergeLine::Bye,
        TurnLine::End.into(),
    ]
}

const SAID: &str = concat!(
    r#"{"kind":"heard","learnerText":"x"}"#,
    "\n",
    r#"{"kind":"go","href":"/?category=teachers&attr_workIn=d1","label":"Teachers · \"é\"","closes":false}"#,
    "\n",
    r#"{"kind":"chips","chips":["Có","No"]}"#,
    "\n",
    r#"{"kind":"bye"}"#,
    "\n",
    r#"{"kind":"end"}"#,
    "\n",
);

/// Notes what the page read and the turn are given.
#[derive(Clone, Default)]
struct Echo {
    page: Shared<Value>,
    turn: Shared<Value>,
}

impl turn::Guide for Echo {
    fn page<'a>(
        &'a self,
        href: &'a str,
        lang: Language,
        hidden: &'a [String],
    ) -> BoxFuture<'a, PageState> {
        *self.page.lock().unwrap() = json!([href, lang.as_str(), hidden]);
        let summary = "Page: read".to_owned();
        Box::pin(async {
            PageState {
                summary,
                ..PageState::default()
            }
        })
    }

    fn answer(&self, _: &Cx, t: turn::Asked) -> ConciergeStream {
        *self.turn.lock().unwrap() = json!([
            t.transcript,
            t.history,
            t.page.summary,
            t.lang.as_str(),
            t.accepted_offer,
            t.hidden,
            t.kyc_hidden
        ]);
        turn::tests::stream_of(stream::iter(lines()).boxed(), &CancellationToken::new())
    }
}

/// `answer` gets the head and the body of each request.
fn server(answer: impl Fn(&str, String) -> (u64, String) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut one) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                head.push(one[0]);
            }
            let head = String::from_utf8(head).unwrap().to_lowercase();
            let size = head.split_once("content-length: ");
            let size = size.map_or(0, |(_, rest)| {
                rest.split("\r\n").next().unwrap().parse().unwrap()
            });
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            let (status, body) = answer(&head, String::from_utf8(body).unwrap());
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// A token only the auth server can judge, made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub }));
    format!("Bearer {head}.{claims}.c2ln")
}

const PEOPLE: u64 = 4;

fn person(n: u64) -> String {
    format!("0000000{n}-0000-4000-8000-00000000abcd")
}

struct Site {
    cx: Cx,
    soniox: String,
    mint: Shared<(u64, String)>,
    minted: Shared<Vec<Value>>,
}

impl Site {
    fn new(database: &str) -> Self {
        let tokens: HashMap<String, String> = (1..=PEOPLE)
            .map(|n| (bearer(&person(n)).to_lowercase(), person(n)))
            .collect();
        let auth = server(move |head, _| {
            let mut lines = head.lines();
            let token = lines.find_map(|line| line.strip_prefix("authorization: "));
            (200, json!({ "id": tokens[token.unwrap()] }).to_string())
        });
        let next = server(|_, _| (200, String::new()));
        let mint = Shared::<(u64, String)>::default();
        let minted = Shared::<Vec<Value>>::default();
        let (answer, bodies) = (mint.clone(), minted.clone());
        let soniox = server(move |_, body| {
            let mut body: Value = serde_json::from_str(&body).unwrap();
            let most = body["max_session_duration_seconds"].take();
            assert!((1..=900).contains(&most.as_i64().unwrap()), "{most}");
            body["max_session_duration_seconds"] = 0.into();
            bodies.lock().unwrap().push(body);
            answer.lock().unwrap().clone()
        });
        let settings = [
            ("NEXT_PUBLIC_SUPABASE_URL", auth),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k".to_owned()),
            ("ADMIN_EMAILS", "team@example.test".to_owned()),
            (
                "NEXT_PUBLIC_APP_REVIEW_GATES",
                "ugc-safety,ios-hide-kyc".to_owned(),
            ),
            ("SONIOX_API_KEY", "k".repeat(40)),
        ];
        let settings = settings.map(|(name, value)| (name.to_owned(), value));
        let db = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&db).unwrap(),
            fetch: Fetch::inside(HangUp::Fails, &[&soniox]).unwrap(),
            bridge: Bridge::new(&next, &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        };
        Self {
            cx,
            soniox,
            mint,
            minted,
        }
    }

    fn routes(&self, mouth: Arc<Mouth>, echo: Echo) -> Router {
        let voice = SessionVoice::with(mouth);
        let rest: &'static str = self.soniox.clone().leak();
        let soniox = move |config: &Config| {
            let mut cfg = soniox_config(config)?;
            cfg.rest = rest;
            Some(cfg)
        };
        routes(voice.clone())
            .merge(start::routes(voice))
            .merge(end::routes())
            .merge(stt_token::routes_with(soniox))
            .merge(turn::routes_with(echo))
            .with_state(self.cx.clone())
    }
}

async fn send(routes: Router, request: Request) -> (u16, HeaderMap, String) {
    let answer = Handler::call(any_service(routes), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

fn user_agent_of(name: &str) -> &'static str {
    match name {
        "web" => "Mozilla/5.0 Chrome/130.0 Safari/537.36",
        "old" => {
            "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Mobile/15E148 EnoNativeApp/1"
        }
        "ios" => {
            "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Mobile/15E148 EnoVoice/1 EnoNativeApp/1"
        }
        "android" => "Mozilla/5.0 (Linux; Android 14; Pixel 8) EnoNativeApp/1 EnoVoice/1",
        other => panic!("{other}"),
    }
}

// ── With the recording ──

async fn sql(admin: &mut PgConnection, text: String) {
    sqlx::raw_sql(AssertSqlSafe(text))
        .execute(admin)
        .await
        .unwrap();
}

struct Run<'a> {
    site: &'a Site,
    admin: &'a mut PgConnection,
    ids: Vec<String>,
    day: String,
}

impl Run<'_> {
    fn fill(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (n, id) in self.ids.iter().enumerate().rev() {
            text = text.replace(&format!("${n}"), id);
        }
        text
    }

    fn norm(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (n, id) in self.ids.iter().enumerate() {
            text = text.replace(id, &format!("${n}"));
        }
        let face = serde_json::to_string(concierge_face()).unwrap();
        text.replace(&self.day, "$DAY")
            .replace(&face, "$FACE")
            .replace(SAID, "$LINES")
    }

    /// A step that is no request.
    async fn set(&mut self, op: &Value) -> bool {
        let text = |n: usize| op[n].as_str().unwrap();
        let cx = &self.site.cx;
        let soon = Some(Duration::from_secs(5000));
        match text(0) {
            "kv" => {
                cx.db.kv().set(text(1), &op[2], None).await.unwrap();
                assert_eq!(text(1), MODE_KEY);
                read_concierge_mode(cx, true, now_ms()).await;
            }
            "blocks" => {
                let hide = r#"alter table if exists "ForumUserBlock" rename to "Gone""#;
                let show = r#"alter table if exists "Gone" rename to "ForumUserBlock""#;
                let Some(shops) = op[1].as_array() else {
                    sql(self.admin, hide.to_owned()).await;
                    return true;
                };
                sql(self.admin, format!(r#"{show}; delete from "SellerBlock""#)).await;
                for (n, shop) in shops.iter().enumerate() {
                    let row = format!(
                        r#"insert into "SellerBlock" ("blockerProfileId", "sellerId", "createdAt") values ('{}', '{}', now() - interval '{n} hours')"#,
                        person(2),
                        shop.as_str().unwrap()
                    );
                    sql(self.admin, row).await;
                }
            }
            "mint" => {
                *self.site.mint.lock().unwrap() = (op[1].as_u64().unwrap(), text(2).to_owned());
            }
            "offer" => remember_offer(cx, &self.ids[0]).await,
            "spend" => {
                let who = person(op[1].as_u64().unwrap());
                let key = format!("concierge:seconds:{}:{who}", self.day);
                cx.db.kv().incr_by(&key, 600, soon).await.unwrap();
            }
            "siteFull" => {
                let key = format!("concierge:starts:{}", self.day);
                cx.db.kv().incr_by(&key, 600, soon).await.unwrap();
            }
            "break" => {
                let like = text(1);
                sql(self.admin, format!("create or replace function broke() returns trigger language plpgsql as $f$ begin if coalesce(new.key, old.key) like '{like}' then raise exception 'broken'; end if; return coalesce(new, old); end $f$; create trigger broke before insert or update or delete on kv_store for each row execute function broke()")).await;
            }
            "fix" => sql(self.admin, "drop trigger broke on kv_store".to_owned()).await,
            _ => return false,
        }
        true
    }

    /// The answer as the script writes one down.
    async fn ask(&mut self, op: &Value) -> Value {
        let path = op[1].as_str().unwrap();
        let mut request = Request::builder()
            .method(op[0].as_str().unwrap())
            .uri(format!("/api/concierge/{}", self.fill(path)))
            .header(header::USER_AGENT, user_agent_of(op[3].as_str().unwrap()));
        if let Some(n) = op[2].as_u64() {
            request = request.header(header::AUTHORIZATION, bearer(&person(n)));
        }
        let body = match op.get(4) {
            None => Body::empty(),
            Some(raw) if raw[0] == "raw" => {
                let times = usize::try_from(raw[2].as_u64().unwrap()).unwrap();
                self.fill(raw[1].as_str().unwrap()).repeat(times).into()
            }
            Some(body) => self.fill(&body.to_string()).into(),
        };
        let mut request = request.body(body).unwrap();
        let visitor = ClientIp("203.0.113.9".into());
        request.extensions_mut().insert(visitor);
        let (mouth, echo) = (Arc::new(Mouth::default()), Echo::default());
        self.site.minted.lock().unwrap().clear();
        let routes = self.site.routes(mouth.clone(), echo.clone());
        let (status, headers, mut said) = send(routes, request).await;
        let mut out = json!({ "s": status });
        let mut parsed: Value = serde_json::from_str(&said).unwrap_or_default();
        let started = path.starts_with("start") && status == 200;
        if started {
            self.ids
                .push(parsed["session"].as_str().unwrap().to_owned());
            let left = parsed["deadline"].as_i64().unwrap() - now_ms();
            assert!((1..=900_000).contains(&left), "{left}");
            parsed["deadline"] = 0.into();
            said = parsed.to_string();
        }
        if status == 429 && headers.contains_key(header::RETRY_AFTER) {
            let wait = parsed["retryAfterSeconds"].take();
            assert_eq!(headers[header::RETRY_AFTER], wait.to_string());
            assert!((1..=3600).contains(&wait.as_i64().unwrap()));
            parsed["retryAfterSeconds"] = 0.into();
            said = parsed.to_string();
            out["r"] = 1.into();
        }
        out["b"] = self.norm(&said).into();
        for (name, header) in [
            ("c", header::CONTENT_TYPE),
            ("n", header::CACHE_CONTROL),
            ("x", HeaderName::from_static("x-accel-buffering")),
        ] {
            let value = headers.get(header).map(|value| value.to_str().unwrap());
            if let Some(value) = value.filter(|value| !value.starts_with("application/json")) {
                out[name] = value.into();
            }
        }
        if path.starts_with("config") {
            // It is made after the answer.
            tokio::time::sleep(Duration::from_millis(20)).await;
            let warm = mouth.0.lock().unwrap().clone();
            if !warm.is_empty() {
                out["warm"] = json!(warm);
            }
        }
        let minted = std::mem::take(&mut *self.site.minted.lock().unwrap());
        for (name, value) in [
            ("page", echo.page.lock().unwrap().take()),
            ("turn", echo.turn.lock().unwrap().take()),
            ("mint", minted.into()),
        ] {
            if !value.is_null() && value != json!([]) {
                out[name] = value;
            }
        }
        out
    }

    async fn left(&mut self) -> Value {
        let keys: Vec<String> = sqlx::query_scalar("select key from kv_store")
            .fetch_all(&mut *self.admin)
            .await
            .unwrap();
        let mut keys: Vec<String> = keys.iter().map(|key| self.norm(key)).collect();
        keys.sort();
        json!(keys)
    }
}

/// The people in `AREA_CONCIERGE_1_DB="$(fleetdb area-concierge-1)"`, for one test at a time: the lock ends with the connection.
async fn people() -> (Site, PgConnection) {
    let url = std::env::var("AREA_CONCIERGE_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sql(&mut admin, "select pg_advisory_lock(1)".to_owned()).await;
    sql(&mut admin, "set session_replication_role = replica; delete from \"SellerBlock\"; delete from \"Profile\"; delete from kv_store; delete from rl_window".to_owned()).await;
    for n in 1..=PEOPLE {
        let email = if n == 1 {
            "team".to_owned()
        } else {
            format!("p{n}")
        };
        let id = person(n);
        sql(&mut admin, format!(r#"insert into "Profile" (id, email, "unsubscribeToken", "lastSeenAt", "updatedAt") values ('{id}', '{email}@example.test', 't{n}', now() at time zone 'utc', now())"#)).await;
    }
    (Site::new(&url), admin)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn each_request_is_answered_as_by_the_typescript() {
    let (site, mut admin) = people().await;
    let day = DbTime::from_millis(now_ms() + 7 * 3_600_000).unwrap();
    let day = time::OffsetDateTime::from_unix_timestamp(day.millis() / 1000).unwrap();
    let mut run = Run {
        site: &site,
        admin: &mut admin,
        ids: Vec::new(),
        day: day.date().to_string(),
    };
    let (mut now, mut asked, mut wrong) = (String::new(), 0, Vec::new());
    for line in ANSWERS.iter().flat_map(|file| file.lines()) {
        let case = expand(&serde_json::from_str(line).unwrap());
        let name = case[0].as_str().unwrap();
        if name != now {
            name.clone_into(&mut now);
            run.ids.clear();
            sql(
                run.admin,
                "delete from kv_store; delete from rl_window".to_owned(),
            )
            .await;
            read_concierge_mode(&site.cx, true, now_ms()).await;
            run.set(&json!(["blocks", []])).await;
            run.set(&json!(["mint", 200, r#"{"api_key":"temporary-key-1"}"#]))
                .await;
        }
        let got = if case[1] == "left" {
            run.left().await
        } else if run.set(&case[1]).await {
            continue;
        } else {
            run.ask(&case[1]).await
        };
        let mut want = case[2].clone();
        if let Some(want) = want.as_object_mut() {
            // Only the script can see the log; that the turn has a voice is seen in `start.rs`.
            want.remove("log");
            if let Some(turn) = want.get_mut("turn").and_then(Value::as_array_mut) {
                turn.pop();
            }
        }
        asked += 1;
        if got != want {
            let line: String = line.chars().take(700).collect();
            let got: String = got.to_string().chars().take(700).collect();
            wrong.push(format!("{line}\n  got {got}"));
        }
    }
    let first = wrong.iter().take(10).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {asked}:\n{}",
        wrong.len(),
        first.join("\n")
    );
    assert!(asked > 200);
}

/// The page sends the end as it closes: the time is given back though nobody waits for the answer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_end_whose_page_has_gone_still_ends_the_session() {
    let (site, mut admin) = people().await;
    let (cx, me) = (&site.cx, person(3));
    // The sign-in is still being read, or already the session.
    for table in ["\"Profile\"", "kv_store"] {
        let kv = cx.db.kv();
        let session = start_session(cx, &me, now_ms()).await.unwrap().unwrap();
        let (row, hold) = (
            format!("concierge:session:{}", session.id),
            format!("concierge:live:{me}"),
        );
        assert!(kv.get::<Value>(&row).await.unwrap().is_some());
        assert!(kv.get::<Value>(&hold).await.unwrap().is_some());

        sql(
            &mut admin,
            format!("begin; lock table {table} in access exclusive mode"),
        )
        .await;
        let request = Request::post("/api/concierge/end")
            .header(header::AUTHORIZATION, bearer(&me))
            .body(json!({ "session": session.id }).to_string().into())
            .unwrap();
        let asking = tokio::spawn(send(end::routes().with_state(cx.clone()), request));
        let waits = "select exists (select from pg_locks where not granted and locktype = 'relation' and relation = $1::regclass and database = (select oid from pg_database where datname = current_database()))";
        let waiting = async {
            while !sqlx::query_scalar::<_, bool>(waits)
                .bind(table)
                .fetch_one(&mut admin)
                .await
                .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), waiting)
            .await
            .unwrap();
        // As the server drops a request whose connection is closed.
        asking.abort();
        assert!(asking.await.unwrap_err().is_cancelled());
        sql(&mut admin, "commit".to_owned()).await;

        // The hold goes last.
        let ended = async {
            while kv.get::<Value>(&hold).await.unwrap().is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let ended = tokio::time::timeout(Duration::from_secs(5), ended).await;
        assert!(ended.is_ok(), "never ended: {table}");
        assert_eq!(kv.get::<Value>(&row).await.unwrap(), None);
        let day = session.budget_key.unwrap();
        let used = kv.get::<Value>(&day).await.unwrap();
        assert_eq!(used, Some(json!(MIN_CHARGE_SECONDS)), "{table}");
        sql(&mut admin, "delete from kv_store".to_owned()).await;
    }
}

struct Feed(Shared<Vec<String>>);

impl crate::page_state::PageSource for Feed {
    fn feed(&self, params: Query) -> BoxFuture<'_, Result<crate::page_state::FeedView, String>> {
        self.0.lock().unwrap().push(params.to_string());
        Box::pin(async {
            Ok(crate::page_state::FeedView {
                total: 7,
                inferred_district: None,
                listings: Vec::new(),
            })
        })
    }
    fn correct(&self, _: String) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { None })
    }
    fn listing(
        &self,
        _: String,
    ) -> BoxFuture<
        '_,
        Result<
            Option<(
                eno_base::types::SerializedListingCard,
                crate::page_state::RowExtra,
            )>,
            String,
        >,
    > {
        Box::pin(async { Ok(None) })
    }
    fn rows(
        &self,
        _: Vec<String>,
    ) -> BoxFuture<'_, Result<HashMap<String, crate::page_state::RowExtra>, String>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
}

/// The routes as the server makes them, with the real page reader, turn, brain and voice; stand-ins only at the far ends.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_conversation_through_the_real_turn() {
    use eno_ai::{claude_first::AiEnv, gemini::GeminiClients};
    let (site, _admin) = people().await;
    let asked = Shared::<Vec<String>>::default();
    let seen = asked.clone();
    let reply = json!({"action":{"kind":"browse","mode":"refine","category":"teachers","subcategory":"","filters":[{"key":"workIn","value":"d1"}],"search":"","target":""},"say":"Showing teachers who can teach in District 1. Native speaker, or is fluent English fine?","chips":["Native","Fluent is fine"]}).to_string();
    let brain = server(move |_, body| {
        seen.lock().unwrap().push(body);
        let delta = json!({"type":"response.output_text.delta","delta":reply});
        (
            200,
            format!("data: {delta}\n\ndata: {{\"type\":\"response.completed\"}}\n\n"),
        )
    });
    let mut cx = site.cx.clone();
    let mut settings: Vec<(String, String)> = [
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
        "ADMIN_EMAILS",
        "NEXT_PUBLIC_APP_REVIEW_GATES",
    ]
    .iter()
    .map(|n| ((*n).to_owned(), cx.config.get(n).unwrap().to_owned()))
    .collect();
    settings.push((
        "OPENAI_API_KEY".to_owned(),
        format!("sk-{}", "t".repeat(30)),
    ));
    settings.push(("CLASSROOM_TUTOR_STANDIN_URL".to_owned(), brain));
    cx.config = Arc::new(Config::new(settings));
    cx.db.kv().set(MODE_KEY, &"all", None).await.unwrap();
    read_concierge_mode(&cx, true, now_ms()).await;
    let feeds = Shared::<Vec<String>>::default();
    let pages = Arc::new(crate::page_state::PageReader::with_source(Arc::new(Feed(
        feeds.clone(),
    ))));
    let gemini = Arc::new(GeminiClients::new(AiEnv::new(cx.config.clone())));
    let voice = SessionVoice::with(Arc::new(Mouth::default()));
    let routes = turn::routes(voice, pages, gemini).with_state(cx.clone());
    let session = start_session(&cx, &person(3), now_ms())
        .await
        .unwrap()
        .unwrap();
    for said in [
        "Can you get me a visa?",
        "yes",
        "I need a teacher in District 1",
    ] {
        let request = Request::post("/api/concierge/turn")
            .header(header::AUTHORIZATION, bearer(&person(3)))
            .body(json!({"session":session.id,"transcript":said,"href":"/?category=teachers","lang":"en","history":[]}).to_string().into())
            .unwrap();
        let (status, _, body) = send(routes.clone(), request).await;
        println!("== {said}: {status}");
        for line in body.lines() {
            println!("{}", line.chars().take(260).collect::<String>());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(status, 200);
        assert!(body.ends_with("{\"kind\":\"end\"}\n"));
        assert!(body.contains("\"pcm\""));
        assert_eq!(body.contains("\"go\""), said != "Can you get me a visa?");
    }
    println!("feeds {:?}", feeds.lock().unwrap());
    let asked = asked.lock().unwrap();
    println!("brain asked {} times", asked.len());
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("I need a teacher in District 1"));
}

// ── Without a database ──

#[test]
fn the_limits_are_those_of_the_contract() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let all: Value = serde_json::from_str(file).unwrap();
    let all = match &all {
        Value::Array(all) => all,
        file => file
            .as_object()
            .unwrap()
            .values()
            .find_map(|v| v.as_array().filter(|a| a.len() > 50))
            .unwrap(),
    };
    let ours = [
        start::LIMIT,
        stt_token::KEYS,
        stt_token::KEYS_OF_A_SESSION,
        stt_token::CHECKS,
        turn::LIMIT,
    ];
    let mut found = 0;
    for limit in all {
        let file = limit["file"].as_str().unwrap_or_default();
        // A guest's one answer by voice is Next's alone (rust/routes.toml sends it nowhere else).
        if !file.starts_with("src/app/api/concierge/") || file.contains("/guest-ears/") {
            continue;
        }
        let same = ours.iter().find(|l| limit["bucket"] == l.bucket).unwrap();
        assert_eq!(limit["window"], "1 h");
        assert_eq!(same.window_sec, 3600);
        assert_eq!(limit["limit"], same.max);
        assert_eq!(limit["strict"], same.strict);
        found += 1;
    }
    assert_eq!(found, ours.len());
}

#[test]
fn an_app_is_known_by_a_header_that_is_not_all_text() {
    let mut headers = HeaderMap::new();
    assert_eq!(user_agent(&headers), None);
    let odd = axum::http::HeaderValue::from_bytes(b"caf\xe9 EnoNativeApp/1").unwrap();
    headers.insert(header::USER_AGENT, odd);
    assert!(is_native_app_ua(user_agent(&headers).as_deref()));
}
