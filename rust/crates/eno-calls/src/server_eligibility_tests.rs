//! The scenarios of `oracle/flows.ts` over a real database, also for `server_cards`, `server_config`, `server_finish` and `server_http`.

use std::collections::HashMap;
use std::time::Duration as Wait;

use axum::response::IntoResponse;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_guard::ApiError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

use super::*;
use crate::server_cards::tests::{forget_pushes, pushed};
use crate::server_cards::{RingRow, replace_ring_push, send_ring_push, write_call_request};
use crate::server_config::calls_enabled_for;
use crate::server_finish::after_call_ended;
use crate::server_http::{end_by_participant, participant_call, peer_card};
use crate::server_relay::tests::{asked, fetch, forget};
use crate::server_session::{EndInput, end_call, load_call};

const WORLD: &str = include_str!("../tests/fixtures/shared-lib_calls_server-1-world.sql");
const LEFT: &str = include_str!("../tests/fixtures/shared-lib_calls_server-1-left.sql");
/// The changes a step can make to the world, by name.
const CHANGES: &str = include_str!("../tests/fixtures/shared-lib_calls_server-1-changes.json");
/// One scenario a line: the gates, then the steps, each with its answer (`w`) and a hash of all rows, pushes and calls to the relay (`h`).
const FLOWS: &str = include_str!("../tests/fixtures/shared-lib_calls_server-1-flows.jsonl");
/// As the path of a call to the relay has it.
const KEY: &str = "flow%20key";

struct World {
    db: Db,
    admin: PgConnection,
    changes: HashMap<String, String>,
}

/// What a step answers. `Err`: the word for an error that nobody caught.
type Answer = Result<Value, &'static str>;

fn db_error<E: std::fmt::Debug>(_: E) -> &'static str {
    "error"
}

/// The code and the status, or an uncaught error.
async fn refused(refusal: ApiError) -> Answer {
    let status = refusal.status.as_u16();
    let body = refusal.into_response().into_body();
    let body = axum::body::to_bytes(body, 1000).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    if status == 500 {
        return Err("error");
    }
    Ok(json!([body["error"], status]))
}

fn said(refusal: Refusal) -> Value {
    json!([refusal.error, refusal.status.as_u16()])
}

fn person(step: &Value, name: &str) -> Option<Uuid> {
    let number = step[name].as_u64()?;
    Some(Uuid::from_u128(
        0x0000_0000_0000_4000_8000_0000_0000_0000 + u128::from(number),
    ))
}

fn last(id: Uuid) -> String {
    let id = id.to_string();
    id[id.len() - 1..].to_owned()
}

impl World {
    async fn open() -> Self {
        let url = std::env::var("ENO_CALLS_RULES_TEST_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        Self {
            db: Db::open(&config).unwrap(),
            admin: PgConnection::connect(&url).await.unwrap(),
            changes: serde_json::from_str(CHANGES).unwrap(),
        }
    }

    fn cx(&self, gates: &str) -> Cx {
        let settings = [
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
            ("ADMIN_EMAILS", "Staff@example.test"),
            ("IDENTITY_HASH_PEPPER", "pepper"),
            ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
            ("CF_TURN_KEY_ID", "flow key"),
            ("CF_TURN_KEY_API_TOKEN", "flow-token"),
        ];
        let own = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
        Cx {
            db: self.db.clone(),
            fetch: fetch(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings.map(own))),
        }
    }

    async fn change(&mut self, name: &str) {
        let sql = self.changes[name].clone();
        self.admin.execute(AssertSqlSafe(sql)).await.unwrap();
    }

    /// Everything the step left, as text.
    async fn left(&mut self, bells_were_away: bool) -> String {
        if bells_were_away {
            let back =
                r#"ALTER TABLE IF EXISTS public."Notification_away" RENAME TO "Notification""#;
            self.admin.execute(back).await.unwrap();
        }
        let rows: String = sqlx::query_scalar(LEFT)
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let mut relayed: Vec<String> = asked(KEY)
            .into_iter()
            .map(|(method, path, token, ..)| format!("{method} {path} {token}"))
            .collect();
        relayed.sort();
        json!([rows, pushed(), relayed]).to_string()
    }

    async fn run(&mut self, cx: &Cx, step: &Value) -> Answer {
        let text = |name: &str| step[name].as_str().unwrap();
        let call = || {
            let number = step["call"].as_u64().unwrap();
            format!("0000000{number}-0000-4000-8000-0000000000ca")
        };
        let call_id = || call().parse::<Uuid>().unwrap();
        let media = || text("media").parse::<CallMedia>().unwrap();
        let reason = || text("reason").parse::<CallEndReason>().unwrap();
        let who = |name| person(step, name).unwrap();
        let convo = async || {
            let convo = load_conversation_for_call(&cx.db, text("convo")).await;
            convo.map_err(db_error)
        };
        let now = step["now"].as_str().unwrap_or("2026-12-29T00:00:00Z");
        #[allow(clippy::cast_possible_truncation)] // Whole milliseconds.
        let now = DbTime::from_millis(js_compat::date::parse(now).unwrap() as i64).unwrap();
        Ok(match text("op") {
            "config" => {
                let config = read_calls_config(&cx.db).await;
                let mut cohort: Vec<&str> = config.cohort.iter().map(|id| &id[35..]).collect();
                cohort.sort_unstable();
                let mode = format!("{:?}", config.mode).to_lowercase();
                json!([
                    mode,
                    cohort.concat(),
                    config.video,
                    config.relay,
                    config.read_ok
                ])
            }
            "enabled" => {
                let (on, config) = calls_enabled_for(cx, who("who")).await.map_err(db_error)?;
                json!([on, format!("{:?}", config.mode).to_lowercase()])
            }
            "load" => json!(convo().await?),
            "thread" => {
                let convo = convo().await?.unwrap();
                let refusal = thread_permit_refusal(cx, &convo, who("who")).await;
                json!(refusal.map_err(db_error)?.map(said))
            }
            "permit" => {
                let convo = convo().await?.unwrap();
                let permit = call_permit(cx, &convo, who("who"), media(), now).await;
                match permit.map_err(db_error)? {
                    Ok(permit) => json!([
                        last(permit.callee_id),
                        permit.teacher_thread,
                        format!("{:?}", permit.config.mode).to_lowercase()
                    ]),
                    Err(refusal) => said(refusal),
                }
            }
            "live" => {
                let (a, b) = (person(step, "a"), person(step, "b"));
                let refusal = live_call_refusal(cx, a, b, media()).await;
                json!(refusal.map_err(db_error)?)
            }
            "has" => {
                let has = has_call_consent(cx, text("convo"), who("a"), who("b")).await;
                json!(has.map_err(db_error)?)
            }
            "set" => {
                let version = step["version"]
                    .as_str()
                    .unwrap_or(CALL_CONSENT_COPY_VERSION);
                let (convo, allow) = (text("convo"), step["allow"] == true);
                set_call_consent(cx, convo, who("a"), who("b"), allow, version)
                    .await
                    .map_err(db_error)?;
                json!(0)
            }
            "limit" => {
                let refusal = call_limit_refusal(cx, who("a"), who("b"), now).await;
                json!(refusal.map_err(db_error)?.map(said))
            }
            "peer" => {
                let card = peer_card(&cx.db, person(step, "who"), person(step, "buyer")).await;
                json!(card.map_err(db_error)?)
            }
            "mine" => {
                let id = step["id"].as_str().map_or_else(call, str::to_owned);
                match participant_call(cx, &id, who("who")).await {
                    Ok((row, role)) => json!([role, row.state]),
                    Err(refusal) => return refused(refusal).await,
                }
            }
            "end" => {
                let (row, role) = match participant_call(cx, &call(), who("who")).await {
                    Ok(found) => found,
                    Err(refusal) => return refused(refusal).await,
                };
                self.then(step).await;
                let ended = end_by_participant(cx, &row, role, who("who"), text("tab"), reason());
                match ended.await {
                    Ok(ended) => json!(ended.map(|ended| ended.row.state)),
                    Err(refusal) => return refused(refusal).await,
                }
            }
            "after" => {
                let input = EndInput {
                    call_id: call_id(),
                    reason: reason(),
                    from_states: None,
                    profile_id: None,
                };
                let ended = end_call(cx, input).await.unwrap().unwrap();
                self.then(step).await;
                after_call_ended(cx, ended, reason()).await;
                json!(0)
            }
            "ring" => {
                let row = load_call(cx, call_id()).await.unwrap().unwrap();
                self.then(step).await;
                let row = RingRow {
                    id: row.id,
                    conversation_id: row.conversation_id,
                    caller_id: row.caller_id,
                    callee_id: row.callee_id,
                    media: row.media,
                };
                send_ring_push(cx, row).await;
                json!(0)
            }
            "replace" => {
                let row = load_call(cx, call_id()).await.unwrap().unwrap();
                replace_ring_push(cx, &row, text("body"), step["named"] == true).await;
                json!(0)
            }
            "request" => {
                let written = write_call_request(cx, text("convo"), who("a"), who("b")).await;
                json!(written.map_err(db_error)?)
            }
            other => unreachable!("{other}"),
        })
    }

    /// What comes between a look at the call and the act.
    async fn then(&mut self, step: &Value) {
        if let Some(name) = step["then"].as_str() {
            self.change(name).await;
        }
    }
}

/// `ENO_CALLS_RULES_FULL` is the unpacked recording of `oracle/full/flows.jsonl.gz`, with the whole text in place of the hash.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn scenarios_as_in_typescript() {
    let mut world = World::open().await;
    let full = std::env::var("ENO_CALLS_RULES_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut compared = 0;
    for (number, line) in full.as_deref().unwrap_or(FLOWS).lines().enumerate() {
        let (gates, steps): (String, Vec<Value>) = serde_json::from_str(line).unwrap();
        world.admin.execute(WORLD).await.unwrap();
        reset_calls_config_cache();
        let cx = world.cx(&gates);
        let bells_away = steps
            .iter()
            .any(|step| step["s"] == "nobells" || step["then"] == "nobells");
        for step in &steps {
            match step["op"].as_str().unwrap() {
                "sql" => {
                    world.change(step["s"].as_str().unwrap()).await;
                    continue;
                }
                "reset" => {
                    reset_calls_config_cache();
                    continue;
                }
                _ => {}
            }
            forget_pushes();
            forget(KEY);
            let answer = world.run(&cx, step).await;
            let answer = answer.unwrap_or_else(|word| json!(word));
            let mut expected = step["w"].clone();
            // Of a visa case only that there is one is read here.
            if expected["visaApplicationId"].is_string() {
                expected["visaApplicationId"] = expected["id"].clone();
            }
            assert_eq!(answer, expected, "{number}: {step}");
            compared += 1;
            if step.get("h").is_none() && step.get("t").is_none() {
                continue;
            }
            let as_recorded = |left: &str| match step["h"].as_str() {
                Some(hash) => {
                    let got = Sha256::digest(left);
                    let got: String = got.iter().map(|byte| format!("{byte:02x}")).collect();
                    got.starts_with(hash)
                }
                None => step["t"] == left,
            };
            // What an ended call owes is done after the answer.
            let mut left = world.left(bells_away).await;
            for _ in 0..200 {
                if as_recorded(&left) {
                    break;
                }
                tokio::time::sleep(Wait::from_millis(20)).await;
                left = world.left(bells_away).await;
            }
            if step["op"] == "end" {
                tokio::time::sleep(Wait::from_millis(30)).await;
                left = world.left(bells_away).await;
            }
            assert!(as_recorded(&left), "{number}: {step}\n{left}");
        }
    }
    assert!(compared > 400, "{compared}");
}

#[test]
fn codes_are_those_of_the_api() {
    let codes: Value = serde_json::from_str(include_str!("../../../contract/errors.json")).unwrap();
    let codes = codes.to_string();
    for code in [
        CallRefusalCode::NotParticipant,
        CallRefusalCode::Blocked,
        CallRefusalCode::RateLimited,
        CallRefusalCode::CallsUnavailable,
        CallRefusalCode::CallsNotVerified,
        CallRefusalCode::CallsPeerNotVerified,
        CallRefusalCode::CallsConsentRequired,
        CallRefusalCode::CallsThreadUnavailable,
        CallRefusalCode::CallsCooldown,
    ] {
        assert!(codes.contains(&json!(code).to_string()), "{code:?}");
    }
}
