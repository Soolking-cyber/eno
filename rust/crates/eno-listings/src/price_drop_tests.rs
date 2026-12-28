//! `shared-lib-40-decide.jsonl` is what `oracle/decide.ts` recorded from TypeScript; `-fan` and `-history` are `oracle/fan.ts` on a
//! throwaway database. The alerts' savers, the money texts and the push are other units': stand-ins answer as recorded.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Mutex;

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const H: i64 = 3_600_000;

fn time(millis: i64) -> DbTime {
    DbTime::from_millis(millis).unwrap()
}

/// A consent counts only under the wording it was given for: the version comes from the contract, which CI checks against the TypeScript.
#[test]
fn the_notice_version_is_that_of_the_contract() {
    let file: Value =
        serde_json::from_str(include_str!("../../../contract/price-rules.json")).unwrap();
    assert_eq!(file["alertNoticeVersion"], PRICE_ALERT_NOTICE_VERSION);
}

#[test]
fn decisions_as_typescript() {
    // 2026-11-17T05:00:00Z, the clock of the recording.
    let now = 1_794_891_600_000;
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-40-decide.jsonl").lines() {
        // [price, age, previous, badge age, lowest told, told age, rows[old, new, age], new price, badge, notifies, audit old]
        let c: Vec<Value> = serde_json::from_str(line).unwrap();
        let ago = |v: &Value| v.as_i64().map(|a| time(now - a));
        let cur = DropCurrent {
            id: "L1".to_owned(),
            price: c[0].as_f64().unwrap(),
            created_at: ago(&c[1]).unwrap(),
            previous_price: c[2].as_f64(),
            price_drop_at: ago(&c[3]),
            lowest_notified_price: c[4].as_f64(),
            price_drop_notified_at: ago(&c[5]),
        };
        let rows: Vec<PriceRow> = c[6]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| PriceRow {
                old_price: r[0].as_f64().unwrap(),
                new_price: r[1].as_f64().unwrap(),
                created_at: ago(&r[2]).unwrap(),
            })
            .collect();
        let new_price = c[7].as_f64().unwrap();
        let got = decide(&cur, &rows, new_price, now);
        let badge = match &got.badge {
            Badge::Keep => json!("keep"),
            Badge::Clear => json!("clear"),
            Badge::Set { previous_price, at } => {
                assert_eq!(at.millis(), now);
                json!(previous_price)
            }
        };
        let same =
            |a: &Value, b: &Value| a == b || a.as_f64().is_some() && a.as_f64() == b.as_f64();
        assert!(same(&badge, &c[8]), "{line}: {badge}");
        assert_eq!(got.notify.is_some(), c[9].as_bool().unwrap(), "{line}");
        if let Some(notify) = got.notify {
            assert_eq!(json!(notify.from).as_f64(), c[8].as_f64(), "{line}");
            assert_eq!((notify.to, notify.listing_id.as_str()), (new_price, "L1"));
        }
        assert_eq!(Some(got.audit.old_price), c[10].as_f64(), "{line}");
        assert_eq!(got.audit.new_price, new_price);
        n += 1;
    }
    assert!(n > 300);
}

#[test]
fn the_hold_is_exactly_72_hours() {
    let cur = DropCurrent {
        id: "L1".to_owned(),
        price: 1_000_000.0,
        created_at: time(0),
        previous_price: None,
        price_drop_at: None,
        lowest_notified_price: None,
        price_drop_notified_at: None,
    };
    assert_eq!(decide(&cur, &[], 800_000.0, 72 * H - 1).badge, Badge::Keep);
    assert!(decide(&cur, &[], 800_000.0, 72 * H).notify.is_some());
}

/// The caller hands the fan-out to `Db::spawn_tracked`, which needs it to be `Send`. Compiling is the test.
#[allow(dead_code)]
fn can_be_spawned(state: &Cx, scope: &EditionScope, n: DropNotify) {
    fn sendable(_: impl Send) {}
    sendable(notify_price_drop(state, scope, n));
}

struct Stand {
    now: i64,
    savers: Option<Vec<String>>,
    money: [(f64, String); 2],
    percent: Option<String>,
    takes: Mutex<u32>,
    pushed: Mutex<Vec<(String, PushInput)>>,
}

impl Others for Stand {
    fn now_ms(&self) -> i64 {
        self.now
    }

    async fn savers(&self, _: &Db, _: &str) -> Result<Vec<String>, DbError> {
        *self.takes.lock().unwrap() += 1;
        match &self.savers {
            Some(savers) => Ok(savers.iter().take(AUDIENCE_CAP).cloned().collect()),
            None => Err(DbError::from(sqlx::Error::PoolTimedOut)),
        }
    }

    fn money(&self, price: f64, _: &str) -> String {
        let found = self.money.iter().find(|(p, _)| *p == price);
        found.unwrap().1.clone()
    }

    fn percent(&self, _: f64, _: f64) -> Option<String> {
        self.percent.clone()
    }

    async fn push(&self, to: Uuid, input: PushInput) {
        self.pushed.lock().unwrap().push((to.to_string(), input));
    }
}

/// `SHARED_LIB_40_DB="$(fleetdb shared-lib-40)"`: a throwaway database with the site's tables. It is emptied.
async fn database() -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_40_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

fn edition() -> EditionConfig {
    EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    })
    .unwrap()
}

type Row = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
    Option<String>,
    bool,
);

/// One test for both recordings: they share the database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_and_pushes_as_typescript() {
    let (db, mut admin) = database().await;
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-40-fan.jsonl").lines() {
        let line = line.replace('~', "00000000-0000-4000-8000-");
        let c: Value = serde_json::from_str(&line).unwrap();
        let name = c["name"].as_str().unwrap();
        for sql in c["seed"].as_array().unwrap() {
            run(&mut admin, sql).await;
        }
        let list = |v: &Value| -> Vec<String> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        };
        let price = |key: &str| c[key].as_f64().unwrap();
        let others = Stand {
            now: c["now"].as_i64().unwrap(),
            savers: (!c["savers"].is_null()).then(|| list(&c["savers"])),
            money: [
                (price("from"), text(&c["money"][0]).unwrap()),
                (price("to"), text(&c["money"][1]).unwrap()),
            ],
            percent: text(&c["percent"]),
            takes: Mutex::new(0),
            pushed: Mutex::default(),
        };
        let scope = EditionScope::new(db.clone(), &edition());
        let notify = DropNotify {
            listing_id: text(&c["listing"]).unwrap(),
            from: price("from"),
            to: price("to"),
        };
        let done = fan_out(&others, &db, &scope, &notify).await;
        assert_eq!(done.is_err(), c["errors"] == 1, "{name}: {done:?}");
        let rows: Vec<Row> = sqlx::query_as(
            r#"SELECT "recipientId"::text, type, title, body, "listingId", url, read, "actorName", "conversationId",
                      id ~ '^c[a-z0-9]{24}$'
               FROM "Notification" WHERE id NOT LIKE 'seed%' ORDER BY "recipientId""#,
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert_eq!(
            rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>(),
            list(&c["recipients"]),
            "{name}"
        );
        let want = &c["row"];
        for r in &rows {
            let got = json!({"type": r.1, "title": r.2, "body": r.3, "l": r.4, "url": r.5, "read": r.6, "a": r.7,
                             "c": r.8, "cuid": r.9});
            assert_eq!(&got, want, "{name}");
        }
        let pushed = others.pushed.into_inner().unwrap();
        assert_eq!(
            pushed.iter().map(|p| p.0.clone()).collect::<Vec<_>>(),
            list(&c["pushed"]),
            "{name}"
        );
        for (_, input) in pushed {
            let Some(PushText::Plain(body)) = input.body else {
                panic!("{name}: no body");
            };
            let PushText::Pair { vi, en } = input.title else {
                panic!("{name}: one language");
            };
            let got = json!({"title": {"vi": vi, "en": en}, "body": body, "url": input.url, "tag": input.tag});
            assert_eq!(got, c["input"], "{name}");
        }
        // The savers are asked exactly when TypeScript asked them.
        assert_eq!(
            *others.takes.lock().unwrap() as usize,
            c["takes"].as_array().unwrap().len(),
            "{name}"
        );
        n += 1;
    }
    assert!(n >= 28);

    for line in include_str!("../tests/fixtures/shared-lib-40-history.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        for sql in c["seed"].as_array().unwrap() {
            run(&mut admin, sql).await;
        }
        let now = c["now"].as_i64().unwrap();
        let cur = DropCurrent {
            id: "L1".to_owned(),
            price: 1_000_000.0,
            created_at: time(now - 40 * 24 * H),
            previous_price: None,
            price_drop_at: None,
            lowest_notified_price: None,
            price_drop_notified_at: None,
        };
        let new_price = c["next"].as_f64().unwrap();
        let got = effects_at(&db, &cur, new_price, now).await.unwrap();
        let badge = match got.badge {
            Badge::Keep => json!("keep"),
            Badge::Clear => json!("clear"),
            Badge::Set { previous_price, .. } => json!(previous_price),
        };
        assert!(
            badge == c["badge"] || badge.as_f64() == c["badge"].as_f64() && badge.is_number(),
            "{line}: {badge}"
        );
        assert_eq!(
            got.notify.is_some(),
            c["notify"].as_bool().unwrap(),
            "{line}"
        );
    }
    // The public one asks the clock itself.
    let cur = DropCurrent {
        id: "L1".to_owned(),
        price: 1_000_000.0,
        created_at: time(0),
        previous_price: None,
        price_drop_at: None,
        lowest_notified_price: None,
        price_drop_notified_at: None,
    };
    let got = price_change_effects(&db, &cur, 1_100_000.0).await.unwrap();
    assert_eq!(got.badge, Badge::Clear);
}
