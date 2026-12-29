//! `session_start.rs`, `session_end.rs` and `seats.rs` against what `oracle/pure.ts` and `oracle/db.ts` recorded: the TypeScript, through its
//! own Prisma client, on the same rows with the same clock.
//!
//! `CLASSROOM_4_AREA_DB="$(fleetdb area-classroom-4)"`: it is emptied, and its `now()` stands still while a test runs. One test at a time:
//! `--test-threads=1`. `CLASSROOM_4_AREA_ROLE` (`name:password`): the login of the service. `CLASSROOM_4_AREA_CASES`: a file with the whole
//! recording.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::azure_speech::{SpeechError, Stage};
use crate::config::reset_classroom_config_cache;
use crate::notices::PRACTICE_NOTICE_VERSION;
use crate::seats::{list_seats, seat_of_teacher, settings_of};
use crate::session_end::{EndBy, end_session};
use crate::session_voice::Engines;
use crate::soniox_tts::VoiceStream;
use crate::speech_local::{LocalSpeechConfig, SynthOpts};
use crate::voices::{Voice, default_voice, voice_for};

#[test]
fn openings_are_as_in_typescript() {
    let mut seen = 0;
    for line in crate::seats::tests::recorded().lines() {
        let case = js_compat::json::parse(line).unwrap();
        if case[0] == "opening" {
            let plan = SessionPlan {
                brief: String::new(),
                focus: PlanFocus {
                    drill: serde_json::from_value(case[2].clone()).unwrap(),
                    ..PlanFocus::default()
                },
                opening_line: case[1].as_str().unwrap().to_owned(),
                plan_id: None,
            };
            let ours = opening_of(&plan, case[3].as_str().unwrap());
            let ours = json!({ "text": ours.text, "expect": ours.expect });
            assert_eq!(ours, case[4], "{line}");
            seen += 1;
        } else if case[0] == "constants" {
            let ours = json!([STAFF_TEST_MINUTES, OPENING_WAIT.as_millis() as u64]);
            assert_eq!(ours, case[1]);
            seen += 1;
        }
    }
    assert!(seen > 20, "{seen}");
}

#[derive(Clone, Copy, PartialEq)]
enum Mouth {
    Speaks,
    Fails,
    Hangs,
}

/// Soniox, which writes down what it is asked to say. There is no box.
struct Soniox {
    mouth: Mouth,
    said: Arc<Mutex<Vec<Value>>>,
}

impl Engines for Soniox {
    fn voice(&self, id: &str) -> &'static Voice {
        voice_for(id).unwrap_or_else(|| default_voice(None))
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
        unreachable!("an opening is one line")
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        self.said.lock().unwrap().push(json!([text, voice, style]));
        Box::pin(async move {
            match self.mouth {
                Mouth::Speaks => Ok(Bytes::from_static(&[0; 3])),
                Mouth::Fails => Err(SpeechError {
                    status: 502,
                    stage: Stage::Tts,
                }),
                Mouth::Hangs => std::future::pending().await,
            }
        })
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
        unreachable!("no box")
    }
    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        unreachable!("no box")
    }
}

struct Bench {
    db: Db,
    admin: PgConnection,
    /// The statements of the recording.
    head: Value,
    cases: Vec<Value>,
}

impl Bench {
    async fn new() -> Self {
        let url = std::env::var("CLASSROOM_4_AREA_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = match std::env::var("CLASSROOM_4_AREA_ROLE") {
            Ok(login) => {
                let (_, server) = url.split_once('@').unwrap();
                DbConfig::new(&format!("postgresql://{login}@{server}")).unwrap()
            }
            Err(_) => DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
        };
        let recorded = match std::env::var("CLASSROOM_4_AREA_CASES") {
            Ok(file) => std::fs::read_to_string(file).unwrap(),
            Err(_) => [
                include_str!("../tests/fixtures/area-classroom-4-db-1.jsonl"),
                include_str!("../tests/fixtures/area-classroom-4-db-2.jsonl"),
                include_str!("../tests/fixtures/area-classroom-4-db-3.jsonl"),
                include_str!("../tests/fixtures/area-classroom-4-db-4.jsonl"),
                include_str!("../tests/fixtures/area-classroom-4-db-5.jsonl"),
            ]
            .concat(),
        };
        let mut cases: Vec<Value> = recorded
            .lines()
            .map(|line| js_compat::json::parse(line).unwrap())
            .collect();
        Self {
            db: Db::open(&config).unwrap(),
            admin: PgConnection::connect(&url).await.unwrap(),
            head: cases.remove(0),
            cases,
        }
    }

    async fn sql(&mut self, sql: &str) {
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
    }

    async fn run_head(&mut self, name: &str) {
        let sql = self.head[name].as_str().unwrap().to_owned();
        self.sql(&sql).await;
    }

    async fn insert(&mut self, tables: &Value) {
        for (table, rows) in tables.as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let columns = row.as_object().unwrap().keys();
                let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    "INSERT INTO \"{table}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{table}\", $1::jsonb)"
                );
                let query = sqlx::query(AssertSqlSafe(sql)).bind(row);
                query.execute(&mut self.admin).await.unwrap();
            }
        }
    }

    async fn fill(&mut self, rows: &Value) {
        self.run_head("clear").await;
        self.sql("SET session_replication_role = replica").await;
        let people = self.head["people"].clone();
        self.insert(&people).await;
        self.insert(rows).await;
        self.sql("SET session_replication_role = origin").await;
        reset_classroom_config_cache();
    }

    /// `now()` of the database.
    async fn set_clock(&mut self, millis: &Value) {
        self.sql("DELETE FROM fake_clock").await;
        let at = DbTime::from_millis(millis.as_i64().unwrap()).unwrap();
        self.sql(&format!("INSERT INTO fake_clock VALUES ('{at}')"))
            .await;
    }

    async fn left(&mut self) -> Vec<Value> {
        let sql = self.head["left"].as_str().unwrap().to_owned();
        let query = sqlx::query_scalar::<_, Value>(AssertSqlSafe(sql));
        let left = query.fetch_one(&mut self.admin).await.unwrap();
        left.as_array().unwrap().clone()
    }

    fn cx(&self, env: &Value) -> Cx {
        let set = |name: &str| env[name] == true;
        let mut config = vec![
            // Only `development` has it.
            ("CLASSROOM_DEV_UNLIMITED", "1".to_owned()),
            (
                "ADMIN_EMAILS",
                env["staff"].as_str().unwrap_or("").to_owned(),
            ),
        ];
        if let Some(mode) = env["node"].as_str() {
            config.push(("NODE_ENV", mode.to_owned()));
        }
        if set("spatius") {
            config.push(("SPATIUS_API_KEY", "k".repeat(24)));
            config.push(("SPATIUS_APP_ID", "app".to_owned()));
        }
        if set("soniox") {
            config.push(("SONIOX_API_KEY", "k".repeat(40)));
        }
        let config = config.into_iter().map(|(k, v)| (k.to_owned(), v));
        Cx {
            db: self.db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(config)),
        }
    }
}

/// Times of the real clock and new ids, as `oracle/db.ts` marks them.
fn marked(value: &mut Value) {
    match value {
        Value::String(text) => {
            let new_id = text.len() == 25
                && text.starts_with('c')
                && text
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            // 2026-11-11T…, all of the recording's own times are before December.
            let time =
                text.len() >= 19 && text.as_bytes()[4] == b'-' && text.as_bytes()[10] == b'T';
            if new_id {
                *text = "<id>".to_owned();
            } else if time && text.as_str() > "2026-12-15" {
                *text = "<wall>".to_owned();
            }
        }
        Value::Array(list) => list.iter_mut().for_each(marked),
        Value::Object(map) => map.values_mut().for_each(marked),
        _ => {}
    }
}

/// In one order, whatever the new ids are. Postgres writes the keys of a `jsonb` in its own fixed order.
fn sorted(rows: &[Value]) -> Vec<String> {
    let mut rows: Vec<String> = rows.iter().map(Value::to_string).collect();
    rows.sort();
    rows
}

/// Its text, which only an answer shows.
fn text_of(error: ApiError) -> String {
    let text = format!("{:?}", error.code);
    text.split('"').nth(1).unwrap().to_owned()
}

fn failed(error: StartError) -> Value {
    match error {
        StartError::Api(error) => {
            json!({ "error": text_of(error), "status": error.status.as_u16() })
        }
        StartError::NextAt(refusal) => {
            json!({ "error": refusal.code, "status": 409, "nextAt": refusal.next_at })
        }
    }
}

fn answer(result: Result<impl Serialize, StartError>) -> Value {
    result.map_or_else(failed, |ok| json!({ "ok": ok }))
}

async fn run(cx: &Cx, lines: &SessionVoice, op: &Value, last: &str, now: DbTime) -> Value {
    let (kind, who) = (op[0].as_str().unwrap(), op[1].as_str().unwrap());
    let what = op[2]
        .as_str()
        .map(|id| if id == "$last" { last } else { id });
    let me = || Uuid::parse_str(who).unwrap();
    let target = || match kind.ends_with("test") {
        true => StartTarget::Test {
            tutor_id: what.map(str::to_owned),
        },
        false => StartTarget::Seat(what.unwrap().to_owned()),
    };
    match kind {
        "learner" => answer(start_learner_session(cx, lines, what.unwrap(), me(), now).await),
        "test" => answer(start_teacher_test(cx, lines, me(), what, now).await),
        "face" | "face-test" => {
            json!({ "ok": face_preview(cx, me(), &target(), now).await.unwrap() })
        }
        "warm" | "warm-test" => {
            warm_opening(cx, lines, me(), &target(), now).await;
            json!({ "ok": null })
        }
        "end" => {
            let by = if op[3] == "time" {
                EndBy::Time
            } else {
                EndBy::Learner
            };
            // The end alone: the report has recordings of its own.
            let ended = crate::session_end::end(&cx.db, what.unwrap(), me(), by).await;
            answer(
                ended
                    .map(|ended| json!({ "ended": ended }))
                    .map_err(|end| StartError::Api(end.into())),
            )
        }
        "list" => json!({ "ok": list_seats(&cx.db, who, now).await.unwrap() }),
        _ => {
            let seat = seat_of_teacher(&cx.db, what.unwrap(), who).await.unwrap();
            let seat = seat.map(|s| {
                json!({ "id": s.id, "avatarId": s.avatar_id, "learnerId": s.learner_id, "status": s.status, "inviteCode": s.invite_code,
                        "inviteExpiresAt": s.invite_expires_at, "settings": settings_of(&s), "focusItems": s.focus_items })
            });
            json!({ "ok": seat })
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_the_same_rows_are_left() {
    let mut bench = Bench::new().await;
    bench.run_head("clock").await;
    let cases = std::mem::take(&mut bench.cases);
    assert!(cases.len() > 20, "{}", cases.len());
    for (n, case) in cases.iter().enumerate() {
        bench.fill(&case["rows"]).await;
        bench.set_clock(&case["clock"]).await;
        let before = bench.left().await;
        let cx = bench.cx(&case["env"]);
        let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
        let mut last = "zz".to_owned();
        for (op, want) in case["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["outs"].as_array().unwrap())
        {
            let said = Arc::<Mutex<Vec<Value>>>::default();
            let mouth = if case["voiceFails"] == true {
                Mouth::Fails
            } else {
                Mouth::Speaks
            };
            let lines = SessionVoice::with(Arc::new(Soniox {
                mouth,
                said: said.clone(),
            }));
            let mut out = run(&cx, &lines, op, &last, now).await;
            if let ("learner" | "test", Some(id)) =
                (op[0].as_str().unwrap(), out["ok"]["id"].as_str())
            {
                last = id.to_owned();
            }
            marked(&mut out);
            // The keys in their order too.
            assert_eq!(
                out.to_string(),
                want["out"].to_string(),
                "case {n} {} {op}",
                case["why"]
            );
            let wanted: Vec<Value> = want["voiced"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| json!([v[1], v[2], v[3]]))
                .collect();
            // A line made ahead is made by a task.
            let start = Instant::now();
            while said.lock().unwrap().len() < wanted.len()
                && start.elapsed() < Duration::from_secs(2)
            {
                sleep(Duration::from_millis(1)).await;
            }
            assert_eq!(
                *said.lock().unwrap(),
                wanted,
                "case {n} {} {op}",
                case["why"]
            );
        }
        let left = bench.left().await;
        assert_eq!(
            json!(left.len()),
            case["rowsLeft"],
            "case {n} {}",
            case["why"]
        );
        let mut changed: Vec<Value> = left.into_iter().filter(|r| !before.contains(r)).collect();
        changed.iter_mut().for_each(marked);
        let want = case["left"].as_array().unwrap();
        assert_eq!(
            sorted(&changed),
            sorted(want),
            "case {n} {} {}",
            case["why"],
            case["ops"]
        );
    }
    bench.run_head("unclock").await;
}

const PARENT: &str = "33333333-3333-4333-8333-333333333333";
const TEACHER: &str = "11111111-1111-4111-8111-111111111111";

fn id(text: &str) -> Uuid {
    Uuid::parse_str(text).unwrap()
}

/// One teacher with one tutor, and a seat `e1` … for each of `learners` grown-up learners. The real clock.
async fn a_class(bench: &mut Bench, learners: usize, day_minutes: i32) {
    bench.run_head("unclock").await;
    let t = DbTime::from_millis(DbTime::now().millis() - 86_400_000).unwrap();
    let t = t.to_string().replace('Z', "");
    let each = 1..=learners;
    let accounts = [
        "33333333-3333-4333-8333-333333333333",
        "44444444-4444-4444-8444-444444444444",
    ];
    let people: Vec<Value> = each
        .clone()
        .map(|n| {
            json!({ "id": format!("l{n}"), "ownerId": accounts[n - 1], "kind": "self", "displayName": "Kid", "adultAttestedAt": t,
                    "practiceConsentVersion": PRACTICE_NOTICE_VERSION, "teacherViewConsentVersion": TEACHER_VIEW_NOTICE_VERSION })
        })
        .collect();
    let seats: Vec<Value> = each
        .map(|n| {
            json!({ "id": format!("e{n}"), "avatarId": "a1", "learnerId": format!("l{n}"), "seatName": "Seat", "status": "active",
                    "level": "A2", "sessionMinutes": 10, "sessionsPerWeek": 3 })
        })
        .collect();
    let swept = DbTime::now().to_string();
    bench
        .fill(&json!({
            "ClassroomAvatar": [{ "id": "a1", "teacherProfileId": "t1", "name": "Ms Anna", "voice": "Harper", "createdAt": t }],
            "ClassroomLearner": people,
            "ClassroomEnrollment": seats,
            "classroom_config": [{ "id": 1, "mode": "all", "cohort": [], "day_minutes": day_minutes, "month_minutes": 3000,
                                   "teacher_month_minutes": 600, "spatius_children_ok": false, "swept_at": swept }],
        }))
        .await;
}

fn voice(mouth: Mouth) -> SessionVoice {
    let said = Arc::default();
    SessionVoice::with(Arc::new(Soniox { mouth, said }))
}

fn code_of<T>(result: Result<T, StartError>) -> String {
    let error = result.err().map(failed).unwrap();
    error["error"].as_str().unwrap().to_owned()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_double_tap_starts_one_session_and_it_ends_once() {
    let mut bench = Bench::new().await;
    for round in 0..10 {
        a_class(&mut bench, 1, 300).await;
        let cx = bench.cx(&json!({ "soniox": true }));
        let (lines, now) = (voice(Mouth::Speaks), DbTime::now());
        let start = || start_learner_session(&cx, &lines, "e1", id(PARENT), now);
        let (a, b) = tokio::join!(start(), start());
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!(a.id, b.id, "{round}");
        assert_ne!(a.resumed, b.resumed);

        let end = || end_session(&cx, &a.id, id(PARENT), EndBy::Learner);
        let (one, two) = tokio::join!(end(), end());
        assert!(one.unwrap() ^ two.unwrap(), "{round}");
        let stranger = end_session(&cx, &a.id, id(TEACHER), EndBy::Learner).await;
        assert_eq!(text_of(stranger.unwrap_err()), "session_not_found");

        // Nothing was said, so the report is made at once and without a model.
        let read = r#"SELECT "feedbackStatus" FROM "ClassroomSession""#;
        for wait in 0.. {
            let status: String = sqlx::query_scalar(read)
                .fetch_one(&mut bench.admin)
                .await
                .unwrap();
            if status == "ready" {
                break;
            }
            assert!(wait < 500, "{status}");
            sleep(Duration::from_millis(10)).await;
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_learners_never_share_the_last_minutes() {
    let mut bench = Bench::new().await;
    for round in 0..10 {
        a_class(&mut bench, 2, 15).await;
        let cx = bench.cx(&json!({ "soniox": true }));
        let (lines, now) = (voice(Mouth::Speaks), DbTime::now());
        let other = id("44444444-4444-4444-8444-444444444444");
        let (a, b) = tokio::join!(
            start_learner_session(&cx, &lines, "e1", id(PARENT), now),
            start_learner_session(&cx, &lines, "e2", other, now),
        );
        assert_ne!(a.is_ok(), b.is_ok(), "{round}");
        let refused = if a.is_ok() { b } else { a };
        assert_eq!(code_of(refused), "budget_classroom", "{round}");
    }
}

/// The seat and the consent are read again under the learner's lock: what changes while a start waits for it stops the start.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_change_while_the_start_waits_stops_it() {
    let mut bench = Bench::new().await;
    for (change, want) in [
        (
            r#"UPDATE "ClassroomLearner" SET "withdrawnAt" = "createdAt""#,
            "consent_required",
        ),
        (
            r#"UPDATE "ClassroomLearner" SET "practiceConsentVersion" = 'old'"#,
            "consent_required",
        ),
        (
            r#"UPDATE "ClassroomLearner" SET "teacherViewConsentVersion" = 'old'"#,
            "consent_required",
        ),
        (
            r#"UPDATE "ClassroomEnrollment" SET status = 'removed', "removedAt" = "createdAt""#,
            "seat_inactive",
        ),
        (
            r#"UPDATE "ClassroomEnrollment" SET "learnerId" = 'l2' WHERE id = 'e1'"#,
            "seat_inactive",
        ),
        // Nothing that matters: the start goes on.
        (r#"UPDATE "ClassroomLearner" SET "displayName" = 'x'"#, ""),
    ] {
        a_class(&mut bench, 1, 300).await;
        let another = json!({ "ClassroomLearner": [{ "id": "l2", "ownerId": PARENT, "kind": "child", "displayName": "Kid",
            "birthYear": 2012, "guardianAttestedAt": "2026-01-01T00:00:00", "createdAt": "2026-01-01T00:00:00", "updatedAt": "2026-01-01T00:00:00" }] });
        bench.insert(&another).await;
        let cx = bench.cx(&json!({ "soniox": true }));
        let lines = voice(Mouth::Speaks);
        bench.sql("BEGIN").await;
        bench
            .sql("SELECT pg_advisory_xact_lock(hashtextextended('eno-classroom-learner:l1', 0))")
            .await;
        let start = start_learner_session(&cx, &lines, "e1", id(PARENT), DbTime::now());
        let release = async {
            // It has passed the first look when it waits for the lock.
            let waits =
                "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'advisory' AND NOT granted
                AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))";
            for wait in 0.. {
                let query = sqlx::query_scalar::<_, bool>(waits);
                if query.fetch_one(&mut bench.admin).await.unwrap() {
                    break;
                }
                assert!(wait < 500, "the start took no lock");
                sleep(Duration::from_millis(10)).await;
            }
            bench.sql(change).await;
            bench.sql("COMMIT").await;
        };
        let (started, ()) = tokio::join!(start, release);
        let code = started.map_or_else(
            |error| failed(error)["error"].as_str().unwrap().to_owned(),
            |_| String::new(),
        );
        assert_eq!(code, want, "{change}");
        let sessions: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "ClassroomSession""#)
            .fetch_one(&mut bench.admin)
            .await
            .unwrap();
        assert_eq!(sessions, i64::from(want.is_empty()), "{change}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_slow_voice_does_not_hold_the_start() {
    let mut bench = Bench::new().await;
    a_class(&mut bench, 1, 300).await;
    let cx = bench.cx(&json!({ "soniox": true }));
    let (lines, start) = (voice(Mouth::Hangs), Instant::now());
    let session = start_learner_session(&cx, &lines, "e1", id(PARENT), DbTime::now()).await;
    let session = session.unwrap();
    assert_eq!(session.opening.audio, None);
    let took = start.elapsed();
    assert!(took >= OPENING_WAIT && took < OPENING_WAIT * 2, "{took:?}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_one_s_own_computer_has_no_limit() {
    let mut bench = Bench::new().await;
    for (mode, unlimited) in [
        ("development", true),
        ("test", false),
        ("production", false),
    ] {
        a_class(&mut bench, 1, 300).await;
        let cx = bench.cx(&json!({ "soniox": true, "node": mode }));
        let (lines, now) = (voice(Mouth::Speaks), DbTime::now());
        let mut minutes = 3;
        for _ in 0..3 {
            let try_ = start_teacher_test(&cx, &lines, id(TEACHER), None, now).await;
            let try_ = try_.unwrap();
            minutes = (try_.ends_at.millis() - now.millis()) / MINUTE_MS;
            let ended = end_session(&cx, &try_.id, id(TEACHER), EndBy::Learner).await;
            assert!(ended.unwrap());
        }
        assert_eq!(minutes, if unlimited { 15 } else { 3 }, "{mode}");
        let fourth = start_teacher_test(&cx, &lines, id(TEACHER), None, now).await;
        if unlimited {
            assert!(!fourth.unwrap().resumed);
        } else {
            assert_eq!(code_of(fourth), "test_limit", "{mode}");
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_id_that_postgres_cannot_hold_is_nobody_s() {
    let mut bench = Bench::new().await;
    a_class(&mut bench, 1, 300).await;
    let cx = bench.cx(&json!({ "soniox": true, "spatius": true }));
    let (lines, now, bad) = (voice(Mouth::Speaks), DbTime::now(), "e\0");
    let start = start_learner_session(&cx, &lines, bad, id(PARENT), now).await;
    assert_eq!(code_of(start), "seat_not_found");
    let start = start_teacher_test(&cx, &lines, id(TEACHER), Some(bad), now).await;
    assert_eq!(code_of(start), "tutor_not_found");
    let end = end_session(&cx, bad, id(PARENT), EndBy::Time).await;
    assert_eq!(text_of(end.unwrap_err()), "session_not_found");
    assert!(seat_of_teacher(&cx.db, bad, "t1").await.unwrap().is_none());
}
