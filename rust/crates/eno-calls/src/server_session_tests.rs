use std::{sync::Arc, time::Instant};

use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{Connection, Executor, PgConnection},
};

use super::*;
use crate::protocol::parse_event;

/// ⛔ Until `shared:lib/calls/server#1` writes `server_events`: the four functions this file calls there. Then this module goes, and with it
/// the two `cfg` lines above the imports.
pub(super) mod stand_ins {
    use super::*;
    use crate::protocol::ServerEvent;

    pub(crate) fn ring_topic(person: &str) -> String {
        format!("ring:{person}")
    }

    pub(crate) fn call_topic(conversation: &str) -> String {
        format!("call:{conversation}")
    }

    pub(crate) fn box_event(call: &str, payload: Payload) -> Result<ServerEvent, ParseError> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let event = CallEvent {
            call_id: call.to_owned(),
            idempotency_key: format!("box-{}", uuid::Builder::from_random_bytes(random).as_uuid()),
            tab_id: "box".to_owned(),
            neg_id: None,
            payload,
        };
        parse_event(&serde_json::to_value(event).unwrap())
    }

    pub(crate) async fn broadcast<E: Serialize>(
        tx: &mut Tx<'_>,
        topic: &str,
        event: &E,
    ) -> Result<(), DbError> {
        sqlx::query("SELECT public.broadcast_call_event($1, 'call_event', $2::text::jsonb)")
            .bind(topic)
            .bind(json::stringify(event).unwrap())
            .execute(&mut **tx)
            .await?;
        Ok(())
    }
}

/// `oracle/session.ts` records them: a line of settings, then one scenario a line, each step with a word for its answer and a hash of the
/// whole answer and every row it left.
const CASES: &str = include_str!("../tests/fixtures/shared-lib_calls_server-2-cases.jsonl");
const RESET: &str = include_str!("../tests/fixtures/shared-lib_calls_server-2-reset.sql");
const DUMP: &str = include_str!("../tests/fixtures/shared-lib_calls_server-2-dump.sql");

fn person(name: &Value) -> Uuid {
    let last = "abcd".find(name.as_str().unwrap()).unwrap() + 1;
    format!("00000000-0000-4000-8000-00000000000{last}")
        .parse()
        .unwrap()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn cx(db: &Db, settings: &[(&str, &str)]) -> Cx {
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: db.clone(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn open() -> (Db, PgConnection) {
    let url = std::env::var("ENO_CALLS_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    admin
        .execute("CREATE FUNCTION pg_temp.run(sql text) RETURNS void LANGUAGE plpgsql AS 'BEGIN EXECUTE sql; END'")
        .await
        .unwrap();
    admin.execute(RESET).await.unwrap();
    (Db::open(&config).unwrap(), admin)
}

fn row_json(row: &CallSessionRow) -> Value {
    json!({
        "id": row.id,
        "conversation_id": row.conversation_id,
        "caller_id": row.caller_id,
        "callee_id": row.callee_id,
        "media": row.media,
        "state": row.state,
        "end_reason": row.end_reason,
        "protocol_version": row.protocol_version,
        "relay_provider": match row.relay_provider {
            RelayProvider::Cloudflare => "cloudflare",
            RelayProvider::Eno => "eno",
        },
        "caller_tab": row.caller_tab,
        "callee_tab": row.callee_tab,
        "caller_hold": row.caller_hold,
        "caller_hold_seq": row.caller_hold_seq,
        "callee_hold": row.callee_hold,
        "callee_hold_seq": row.callee_hold_seq,
        "caller_relay_user": row.caller_relay_user,
        "callee_relay_user": row.callee_relay_user,
        "caller_caps": row.caller_caps,
        "callee_caps": row.callee_caps,
        "times": [true, row.accepted_at.is_some(), row.connected_at.is_some(), row.ended_at.is_some()],
    })
}

fn ended_json(call: &EndedCallRow) -> Value {
    let mut row = row_json(&call.row);
    row["secs"] = json!(call.connected_secs.map(|secs| (secs / 10.0).floor() as i64));
    row
}

fn all_json(ended: &[Ended]) -> (String, Value) {
    let words: Vec<_> = ended.iter().map(|one| one.reason.as_str()).collect();
    let rows = ended
        .iter()
        .map(|one| json!([one.reason, ended_json(&one.call)]));
    (words.join(","), rows.collect())
}

fn state_of(row: Option<&CallSessionRow>) -> String {
    row.map_or("null", |row| row.state.as_str()).to_owned()
}

/// What a step answers: the word and the whole. An error of any kind is `error`, as the recorder writes it.
async fn run(
    cx: &Cx,
    admin: &mut PgConnection,
    step: &Value,
    calls: &mut Vec<Uuid>,
) -> Result<(String, Value), Error> {
    let nobody = Uuid::from_u128(0x1111_1111_1111_4111_8111_1111_1111_1111);
    let index = step["call"].as_u64().map(|at| usize::try_from(at).unwrap());
    let known = index.map(|at| calls.get(at).copied().unwrap_or(nobody));
    let call = known.unwrap_or(nobody);
    let who = step.get("who").map(person);
    let reason = || step["reason"].as_str().unwrap().parse().unwrap();
    let caps = || {
        let caps = step.get("caps")?.to_string();
        json::parse(&caps.replace("@@", &"x".repeat(8300))).ok()
    };
    let word = |word: &str| (word.to_owned(), json!(word));
    Ok(match step["op"].as_str().unwrap() {
        "start" => {
            let input = StartInput {
                conversation_id: text(&step["convo"]),
                caller_id: person(&step["from"]),
                callee_id: person(&step["to"]),
                media: step["media"].as_str().unwrap().parse().unwrap(),
                protocol_version: i16::try_from(step["v"].as_i64().unwrap()).unwrap(),
                relay: match step["relay"].as_str().unwrap() {
                    "eno" => RelayProvider::Eno,
                    _ => RelayProvider::Cloudflare,
                },
                caller_tab: text(&step["tab"]),
                caller_caps: caps(),
                caller_relay_user: text(&step["user"]),
                start_id: text(&step["start"]),
            };
            let (word, detail) = match start_call(cx, input).await? {
                StartResult::Ringing { call_id } => {
                    calls.push(call_id);
                    ("ringing", json!(call_id))
                }
                StartResult::Unavailable(call) => {
                    calls.push(call.row.id);
                    ("unavailable", ended_json(&call))
                }
                StartResult::Merge { call_id } => ("merge", json!(call_id)),
                StartResult::BusySelf => ("busy_self", Value::Null),
                StartResult::Blocked => ("blocked", Value::Null),
                StartResult::ConsentRequired => ("consent_required", Value::Null),
                StartResult::Abandoned => ("abandoned", Value::Null),
            };
            (word.to_owned(), json!([word, detail]))
        }
        "accept" => {
            let input = AcceptInput {
                call_id: call,
                callee_id: who.unwrap(),
                tab_id: text(&step["tab"]),
                callee_caps: caps(),
                callee_relay_user: text(&step["user"]),
            };
            match accept_call(cx, input).await? {
                Ok(row) => ("ok".to_owned(), row_json(&row)),
                Err(AcceptRefusal::CallGone) => word("call_gone"),
                Err(AcceptRefusal::CallInProgress) => word("call_in_progress"),
            }
        }
        "end" => {
            let states: Option<&'static [CallState]> = step.get("states").map(|states| {
                let states = states.to_string();
                match states.as_str() {
                    "[]" => &[][..],
                    r#"["ringing"]"# => &[CallState::Ringing],
                    r#"["ended"]"# => &[CallState::Ended],
                    r#"["accepted","ready","connected"]"# => &LIVE[1..],
                    other => unreachable!("{other}"),
                }
            });
            let input = EndInput {
                call_id: call,
                reason: reason(),
                from_states: states,
                profile_id: who,
            };
            let ended = end_call(cx, input).await?;
            (
                state_of(ended.as_ref().map(|ended| &ended.row)),
                json!(ended.as_ref().map(ended_json)),
            )
        }
        "beat" => {
            let input = HeartbeatInput {
                call_id: call,
                profile_id: who.unwrap(),
                tab_id: text(&step["tab"]),
                connected: step["connected"] == true,
            };
            let row = heartbeat(cx, input).await?;
            (state_of(row.as_ref()), json!(row.as_ref().map(row_json)))
        }
        "relay" => {
            let mut event = step["event"].clone();
            event["callId"] = json!(call);
            let event = parse_event(&json::parse(&event.to_string())?).unwrap();
            let outcome = relay_client_event(cx, call, who.unwrap(), event).await?;
            word(json!(outcome).as_str().unwrap())
        }
        "snap" => match load_call(cx, call).await? {
            Some(row) => {
                let role = step["role"].as_str().unwrap().parse().unwrap();
                let snapshot = snapshot_for(cx, &row, role).await?;
                ("snap".to_owned(), json!(json::stringify(&snapshot)?))
            }
            None => word("null"),
        },
        "sweep" => {
            let options = SweepOptions {
                kill_all: step["all"] == true,
                limit: step["limit"].as_i64(),
                only_profile: who,
                only_call: known,
            };
            all_json(&sweep_stale(cx, options).await?)
        }
        "between" => {
            let (a, b) = (person(&step["a"]), person(&step["b"]));
            let ended = end_calls_between(cx, a, b, reason()).await?;
            let rows = ended.iter().map(ended_json).collect();
            (ended.len().to_string(), rows)
        }
        "of" => {
            let (who, reason) = (who.unwrap(), reason());
            let ended: Vec<EndedCallRow> = cx
                .db
                .transaction(move |tx| Box::pin(end_calls_of(tx, who, reason)))
                .await?;
            let rows = ended.iter().map(ended_json).collect();
            (ended.len().to_string(), rows)
        }
        "ringing" => {
            let call = ringing_call_for(cx, who.unwrap()).await?;
            (call.map_or("null", |_| "call").to_owned(), json!(call))
        }
        "abandon" => {
            let (convo, start) = (text(&step["convo"]), text(&step["start"]));
            all_json(&abandon_start(cx, &convo, who.unwrap(), &start).await?)
        }
        "clock" => match call_clock(cx, call).await? {
            Some(clock) => {
                let tens = |ms: i64| ms.div_euclid(10_000);
                let full = json!([
                    tens(clock.ring_remaining_ms),
                    clock.cap_remaining_ms.map(tens),
                    clock.ended_ago_ms.map(tens)
                ]);
                ("clock".to_owned(), full)
            }
            None => ("null".to_owned(), Value::Null),
        },
        "counts" => {
            let counts = pair_call_counts(cx, person(&step["a"]), person(&step["b"])).await?;
            let (unanswered, inbound, known) = (counts.unanswered, counts.inbound, counts.known);
            word(&format!("{unanswered} {inbound} {known}"))
        }
        "stamp" => {
            stamp_sweep(cx).await?;
            word("done")
        }
        "fresh" => word(&sweep_is_fresh(cx).await?.to_string()),
        "purge" => word(&purge_old_telemetry(cx).await?.to_string()),
        "sql" => {
            let sql = text(&step["sql"]).replace("{call}", &call.to_string());
            sqlx::query("SELECT pg_temp.run($1)")
                .bind(sql)
                .execute(admin)
                .await
                .map_err(DbError::from)?;
            word("done")
        }
        other => unreachable!("{other}"),
    })
}

/// A closure cannot name the lifetime of a transaction that it lends on.
async fn end_calls_of(
    tx: &mut Tx<'_>,
    who: Uuid,
    reason: CallEndReason,
) -> Result<Vec<EndedCallRow>, Error> {
    end_calls_of_in(tx, who, reason).await
}

/// The first step that went another way than in TypeScript.
async fn scenario(cx: &Cx, admin: &mut PgConnection, steps: &[Value]) -> Option<String> {
    admin.execute(RESET).await.unwrap();
    let mut calls = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        let (word, full, error) = match run(cx, admin, step, &mut calls).await {
            Ok((word, full)) => (word, full, String::new()),
            Err(error) => ("error".to_owned(), json!("error"), error.to_string()),
        };
        let is_alter = step["sql"]
            .as_str()
            .is_some_and(|sql| sql.starts_with("ALTER"));
        let left = if step["bare"] == true || is_alter {
            "not looked at".to_owned()
        } else {
            let left: String = sqlx::query_scalar(DUMP)
                .bind(&calls)
                .bind(json::stringify(&full).unwrap())
                .fetch_one(&mut *admin)
                .await
                .unwrap();
            let named = calls.iter().enumerate();
            named.fold(left, |left, (at, id)| {
                left.replace(&id.to_string(), &format!("#{at}"))
            })
        };
        let hash = Sha256::digest(&left);
        let hash: String = hash[..6].iter().map(|b| format!("{b:02x}")).collect();
        if step["w"] != word.as_str() || step["h"] != hash.as_str() {
            return Some(format!(
                "step {at}: {step}\nhere: {word} {hash} {error}\n{left}"
            ));
        }
    }
    None
}

/// How many scenarios and steps went as they did in TypeScript.
async fn replay(cases: &str) -> (usize, usize) {
    let (db, mut admin) = open().await;
    let mut lines = cases.lines();
    let settings: Vec<Value> = serde_json::from_str(lines.next().unwrap()).unwrap();
    let contexts: Vec<Cx> = settings
        .iter()
        .map(|settings| {
            let settings = settings.as_object().unwrap().iter();
            let settings: Vec<_> = settings
                .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
                .collect();
            cx(&db, &settings)
        })
        .collect();
    let (mut scenarios, mut all) = (0, 0);
    for (at, line) in lines.enumerate() {
        let (setting, steps): (usize, Vec<Value>) = serde_json::from_str(line).unwrap();
        // The ages are rounded, so a scenario that a busy computer stretched to seconds says nothing.
        let mut tries = 0;
        loop {
            let began = Instant::now();
            let differs = scenario(&contexts[setting], &mut admin, &steps).await;
            let Some(difference) = differs else { break };
            tries += 1;
            let slow = began.elapsed() > Duration::from_secs(3);
            assert!(slow && tries < 20, "scenario {at}, {difference}");
        }
        scenarios += 1;
        all += steps.len();
    }
    (scenarios, all)
}

/// One after the other, because they share the tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn on_a_database() {
    as_typescript_answers_and_writes().await;
    one_wins().await;
    waits_for_the_lock_of_typescript().await;
    an_event_that_is_not_to_be_relayed_is_an_error().await;
}

async fn as_typescript_answers_and_writes() {
    let (scenarios, steps) = replay(CASES).await;
    assert!(scenarios >= 44 && steps >= 372, "{scenarios} {steps}");
}

/// `oracle/session.ts` writes it.
#[tokio::test]
#[ignore = "needs a throwaway database and ENO_CALLS_FULL, the path of the unpacked full recording"]
async fn the_full_recording() {
    let path = std::env::var("ENO_CALLS_FULL").unwrap();
    let (scenarios, steps) = replay(&std::fs::read_to_string(path).unwrap()).await;
    println!("{scenarios} scenarios, {steps} steps");
    assert!(scenarios >= 1000);
}

fn start(from: &str, to: &str) -> StartInput {
    StartInput {
        conversation_id: "mixed".to_owned(),
        caller_id: person(&json!(from)),
        callee_id: person(&json!(to)),
        media: CallMedia::Audio,
        protocol_version: 2,
        relay: RelayProvider::Cloudflare,
        caller_tab: format!("tab-{from}"),
        caller_caps: None,
        caller_relay_user: "relay".to_owned(),
        start_id: format!("start-{from}{to}"),
    }
}

fn accept(call_id: Uuid, callee: &str, tab: &str) -> AcceptInput {
    AcceptInput {
        call_id,
        callee_id: person(&json!(callee)),
        tab_id: tab.to_owned(),
        callee_caps: None,
        callee_relay_user: "relay".to_owned(),
    }
}

/// The races of `session.pg.test.ts`: two callers, two tabs, two hang-ups. Several rounds each, because one can go well by chance.
async fn one_wins() {
    let (db, mut admin) = open().await;
    let cx = cx(&db, &[]);
    for _ in 0..20 {
        admin.execute(RESET).await.unwrap();
        let (one, two) = tokio::join!(
            start_call(&cx, start("a", "b")),
            start_call(&cx, start("c", "b"))
        );
        let results = [one.unwrap(), two.unwrap()];
        let busy = results
            .iter()
            .filter(|result| matches!(result, StartResult::Unavailable(_)));
        assert_eq!(busy.count(), 1, "{results:?}");
        let ringing = results.iter().find_map(|result| match result {
            StartResult::Ringing { call_id } => Some(*call_id),
            _ => None,
        });
        let call = ringing.unwrap();

        let (one, two) = tokio::join!(
            accept_call(&cx, accept(call, "b", "one")),
            accept_call(&cx, accept(call, "b", "two"))
        );
        let results = [one.unwrap(), two.unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert!(results.contains(&Err(AcceptRefusal::CallGone)));

        let hang_up = any_live(call, CallEndReason::Hangup);
        let (one, two) = tokio::join!(end_call(&cx, hang_up), end_call(&cx, hang_up));
        let ended: Vec<_> = [one.unwrap(), two.unwrap()].into_iter().flatten().collect();
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].row.state, CallState::Accepted);
        assert_eq!(ended[0].connected_secs, None);
    }

    // The two call each other at once: one rings, and the other is told to answer it.
    for _ in 0..20 {
        admin.execute(RESET).await.unwrap();
        let (one, two) = tokio::join!(
            start_call(&cx, start("a", "b")),
            start_call(&cx, start("b", "a"))
        );
        let results = [one.unwrap(), two.unwrap()];
        let ids: Vec<_> = results
            .iter()
            .map(|result| match result {
                StartResult::Ringing { call_id } | StartResult::Merge { call_id } => *call_id,
                other => unreachable!("{other:?}"),
            })
            .collect();
        assert_eq!(ids[0], ids[1]);
        assert_ne!(results[0], results[1]);
    }
}

/// The lock is the one TypeScript takes: its text, in small letters.
async fn waits_for_the_lock_of_typescript() {
    let (db, mut admin) = open().await;
    let cx = cx(&db, &[]);
    let mut other = admin.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('eno-call-person:00000000-0000-4000-8000-000000000002', 0))")
        .execute(&mut *other)
        .await
        .unwrap();
    let started = tokio::spawn(async move { start_call(&cx, start("a", "b")).await });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!started.is_finished());
    other.commit().await.unwrap();
    let started = started.await.unwrap().unwrap();
    assert!(matches!(started, StartResult::Ringing { .. }));
}

/// The route never lets one of these through.
async fn an_event_that_is_not_to_be_relayed_is_an_error() {
    let (db, _admin) = open().await;
    let cx = cx(&db, &[]);
    let StartResult::Ringing { call_id } = start_call(&cx, start("a", "b")).await.unwrap() else {
        unreachable!()
    };
    let caller = person(&json!("a"));
    accept_call(&cx, accept(call_id, "b", "tab-b"))
        .await
        .unwrap()
        .unwrap();
    let hang_up = Payload::End {
        reason: CallEndReason::Hangup,
    };
    for payload in [hang_up, Payload::Cancel] {
        let mut event = stand_ins::box_event(&call_id.to_string(), payload).unwrap();
        event.tab_id = "tab-a".to_owned();
        assert!(
            relay_client_event(&cx, call_id, caller, event)
                .await
                .is_err()
        );
    }
}

/// From `openssl dgst`, with the key and without.
#[test]
fn party_hashes() {
    let person = person(&json!("a"));
    let hash = |settings: &[(&str, &str)]| {
        let settings = settings
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        party_hash(&Config::new(settings), person).ok()
    };
    let keyed = "50f03b71d842da4604ec00d8390e0eef3bb3c4f22e46ec6155bbcb9564682c69";
    let plain = "d0d2b10a475972e5906859e438ef3b09f0dc69df53c9909da30ecfa5092dd486";
    let key = ("IDENTITY_HASH_PEPPER", "test-pepper");
    let live = ("NODE_ENV", "production");
    assert_eq!(hash(&[key, live]).as_deref(), Some(keyed));
    assert_eq!(
        hash(&[("SUPABASE_SECRET_KEY", key.1), live]).as_deref(),
        Some(keyed)
    );
    assert_eq!(hash(&[]).as_deref(), Some(plain));
    assert_eq!(hash(&[live]), None);
}

#[test]
fn what_a_caller_may_hear() {
    use CallEndReason::{Blocked, Declined, KillSwitch, Lost, Missed, Unavailable};
    let caller = |reason, answered| end_reason_for(Some(reason), answered, CallRole::Caller);
    for hidden in [Declined, Missed, Unavailable] {
        assert_eq!(caller(hidden, false), Some(Unavailable));
        assert_eq!(caller(hidden, true), Some(hidden));
        assert_eq!(
            end_reason_for(Some(hidden), false, CallRole::Callee),
            Some(hidden)
        );
    }
    for told in [Blocked, KillSwitch, Lost] {
        assert_eq!(caller(told, false), Some(told));
    }
    assert_eq!(end_reason_for(None, false, CallRole::Caller), None);
}

#[test]
fn why_a_stale_call_is_over() {
    use CallEndReason::{CapReached, Lost, MediaFailed, Missed};
    assert_eq!(stale_reason(CallState::Ringing, true, true), Missed);
    assert_eq!(stale_reason(CallState::Connected, true, false), CapReached);
    assert_eq!(stale_reason(CallState::Ready, false, true), MediaFailed);
    assert_eq!(stale_reason(CallState::Accepted, false, false), Lost);
}

/// The number of seconds stands in the SQL text.
#[test]
fn rings_as_long_as_the_phones_think() {
    let seconds = eno_base::calls_types::RING_TIMEOUT_S;
    assert!(fresh!().contains(&format!(
        "ringing_at > now() - make_interval(secs => {seconds}))"
    )));
}
