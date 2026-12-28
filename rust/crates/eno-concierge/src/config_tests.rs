#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

#[test]
fn a_stored_session_has_the_typescript_keys() {
    let mut s = Session {
        id: "i".to_owned(),
        profile_id: "p".to_owned(),
        deadline: 2,
        started_at: Some(1),
        budget_key: Some("k".to_owned()),
        reserved: Some(600),
    };
    assert_eq!(
        serde_json::to_string(&s).unwrap(),
        r#"{"id":"i","profileId":"p","deadline":2,"startedAt":1,"budgetKey":"k","reserved":600}"#
    );
    (s.budget_key, s.reserved) = (None, None);
    assert_eq!(
        serde_json::to_string(&s).unwrap(),
        r#"{"id":"i","profileId":"p","deadline":2,"startedAt":1}"#
    );
}

#[test]
fn an_id_is_22_url_characters() {
    let id = new_id().unwrap();
    assert_eq!(id.len(), 22);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    );
    assert_ne!(id, new_id().unwrap());
}

/// A row the script writes without the functions under test.
async fn sql(admin: &mut PgConnection, query: String) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(query))
        .execute(admin)
        .await
        .unwrap();
}

struct Run {
    db: Db,
    cache: Cache,
    started: Vec<Option<Session>>,
    ids: Vec<String>,
}

impl Run {
    fn started(&self, at: &Value) -> Option<Session> {
        self.started
            .get(usize::try_from(at.as_u64().unwrap()).unwrap())
            .cloned()
            .flatten()
    }

    fn named(&self, v: &Value) -> Value {
        let mut text = v.to_string();
        for (i, id) in self.ids.iter().enumerate() {
            text = text.replace(id, &format!("<{i}>"));
        }
        serde_json::from_str(&text).unwrap()
    }

    async fn step(&mut self, admin: &mut PgConnection, op: &[Value]) -> Value {
        let text = |i: usize| op[i].as_str().unwrap();
        let int = |i: usize| op[i].as_i64().unwrap();
        let session = |s: Option<Session>| serde_json::to_value(s).unwrap();
        match text(0) {
            "set" => {
                let ttl = Some(Duration::from_secs(5000));
                self.db.kv().set(text(1), &op[2], ttl).await.unwrap();
            }
            "mode" => {
                let fresh = op[1].as_bool().unwrap();
                let mode = mode_in(&self.db, &self.cache, fresh, int(2)).await;
                return format!("{mode:?}").to_lowercase().into();
            }
            "open" => {
                let fresh = op[3].as_bool().unwrap();
                let open = gate(&self.db, &self.cache, op[2].as_str(), fresh, clock_ms()).await;
                return open.unwrap_or_else(|| text(1).starts_with("staff")).into();
            }
            "start" => {
                let staff = text(1).starts_with("staff");
                return match start_as(&self.db, text(1), staff, int(2)).await {
                    Ok(Ok(s)) => {
                        self.ids.push(s.id.clone());
                        self.started.push(Some(s.clone()));
                        session(Some(s))
                    }
                    Ok(Err(cap)) => {
                        self.started.push(None);
                        format!("{cap:?}").to_lowercase().into()
                    }
                    Err(_) => "THROWS".into(),
                };
            }
            "end" => {
                if let Some(s) = self.started(&op[1]) {
                    end_in(&self.db, &s, int(2)).await;
                }
            }
            "live" => {
                let id = self.started(&op[1]).map(|s| s.id);
                return session(live_in(&self.db, id.as_deref(), text(2), int(3)).await);
            }
            "liveId" => return session(live_in(&self.db, op[1].as_str(), text(2), int(3)).await),
            "endLive" => {
                let id = self.started(&op[1]).unwrap().id;
                if let Some(s) = live_in(&self.db, Some(&id), "member1", int(2)).await {
                    end_in(&self.db, &s, int(2)).await;
                }
            }
            "forge" => {
                let s = self.started(&op[1]).unwrap();
                let key = session_key(&s.id);
                let mut row = serde_json::to_value(&s).unwrap();
                for (k, v) in op[2].as_object().unwrap() {
                    row[k] = v.clone();
                }
                let ttl = Some(Duration::from_secs(5000));
                self.db.kv().set(&key, &row, ttl).await.unwrap();
            }
            "remember" => remember_in(&self.db, text(1)).await,
            "take" => {
                let taken = take_in(&self.db, text(1)).await;
                return taken.map_or(Value::Null, |Offer::Evisa| "evisa".into());
            }
            "break" => {
                let like = text(1);
                sql(admin, format!("create or replace function broke() returns trigger language plpgsql as $f$ begin if coalesce(new.key, old.key) like '{like}' then raise exception 'broken'; end if; return coalesce(new, old); end $f$")).await;
                sql(admin, "create trigger broke before insert or update or delete on kv_store for each row execute function broke()".to_owned()).await;
            }
            "fix" => sql(admin, "drop trigger broke on kv_store".to_owned()).await,
            other => panic!("{other}"),
        }
        Value::Null
    }
}

/// `CONCIERGE_DB="$(fleetdb area-concierge-3)"`: the steps of `oracle/config.ts`, their answers and the rows each one leaves.
/// The staff list is `is_staff_profile`'s own test: a profile named `staff…` stands for one of the team, as in the script.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("CONCIERGE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let fixture = include_str!("../tests/fixtures/area-concierge-3-config.jsonl");
    for line in fixture.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        sql(&mut admin, "delete from kv_store".to_owned()).await;
        let mut run = Run {
            db: db.clone(),
            cache: Mutex::new(None),
            started: Vec::new(),
            ids: Vec::new(),
        };
        let ops = case["ops"].as_array().unwrap();
        for (i, op) in ops.iter().enumerate() {
            let answer = run.step(&mut admin, op.as_array().unwrap()).await;
            let rows: Vec<(String, Value, Option<i32>)> = sqlx::query_as(
                "select key, value, ceil(extract(epoch from expires_at - now()) / 10)::int from kv_store order by key collate \"C\"",
            )
            .fetch_all(&mut admin)
            .await
            .unwrap();
            let mut rows: Vec<Value> = rows
                .into_iter()
                .map(|(key, value, ttl)| run.named(&json!([key, value, ttl])))
                .collect();
            rows.sort_by(|a, b| a[0].as_str().cmp(&b[0].as_str()));
            assert_eq!(
                json!([run.named(&answer), rows]),
                case["out"][i],
                "{name} step {i}: {op}"
            );
        }
    }
    // Here, not in a test of its own: the steps above empty the table and read every row of it.
    two_starts_at_once_leave_one_live_session(&db).await;
}

/// Two starts at once: the second waits for the first, takes over, and the account holds no more than its day.
async fn two_starts_at_once_leave_one_live_session(db: &Db) {
    let profile = format!("twice-{}", new_id().unwrap());
    let now = 1_793_070_000_000;
    let spent = format!("concierge:seconds:2026-10-27:{profile}");
    db.kv().incr_by(&spent, 300, Some(DAY_TTL)).await.unwrap();
    let (a, b) = tokio::join!(
        start_as(db, &profile, false, now),
        start_as(db, &profile, false, now)
    );
    let mut live = Vec::new();
    for started in [a.unwrap().unwrap(), b.unwrap().unwrap()] {
        live.extend(live_in(db, Some(&started.id), &profile, now + 1000).await);
    }
    assert_eq!(live.len(), 1);
    assert_eq!(live.first().and_then(|s| s.reserved), Some(240));
}
