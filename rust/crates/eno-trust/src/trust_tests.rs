//! What the TypeScript answered and left in the database (`oracle/db.ts`) against `trust.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck, sqlx::AssertSqlSafe};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, MutexGuard};

#[derive(Deserialize)]
struct Sql {
    prepare: Vec<String>,
    empty: Vec<String>,
    /// `$1`: the rows of a case. `$2`: the moment their ages are counted from.
    fill: Vec<String>,
    state: String,
    now: i64,
}

#[derive(Deserialize)]
struct Computed {
    rows: Value,
    is: Value,
}

#[derive(Deserialize)]
struct Written {
    rows: Value,
    ops: Vec<Vec<Value>>,
    answers: Vec<Value>,
    calls: Vec<Value>,
    left: Value,
}

/// `SHARED_LIB_62_FULL` names the folder of the full recording.
fn fixture(name: &str, small: &str) -> String {
    std::env::var("SHARED_LIB_62_FULL").map_or_else(
        |_| small.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/shared-lib-62-{name}.json")).unwrap(),
    )
}

struct Bench {
    db: Db,
    sql: Sql,
    _turn: MutexGuard<'static, ()>,
}

impl Bench {
    /// `SHARED_LIB_62_DB="$(fleetdb shared-lib-62)"`: a throwaway database with the site's tables. It is emptied, so one test at a time.
    async fn new() -> Self {
        static TURN: Mutex<()> = Mutex::const_new(());
        let turn = TURN.lock().await;
        let url = std::env::var("SHARED_LIB_62_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let sql = include_str!("../tests/fixtures/shared-lib-62-sql.json");
        let bench = Self {
            db,
            sql: serde_json::from_str(sql).unwrap(),
            _turn: turn,
        };
        bench.run(bench.sql.prepare.clone(), None).await;
        bench
    }

    async fn run(&self, statements: Vec<String>, rows: Option<(String, String)>) {
        let done: Result<(), DbError> = self
            .db
            .transaction(move |tx| {
                Box::pin(async move {
                    for sql in statements {
                        let mut query = sqlx::query(AssertSqlSafe(sql));
                        if let Some((rows, at)) = &rows {
                            query = query.bind(rows).bind(at);
                        }
                        query.execute(&mut **tx).await?;
                    }
                    Ok(())
                })
            })
            .await;
        done.unwrap();
    }

    async fn fill(&self, rows: &Value, now: DbTime) {
        self.run(self.sql.empty.clone(), None).await;
        let values = (rows.to_string(), moment(now));
        self.run(self.sql.fill.clone(), Some(values)).await;
    }

    async fn state(&self, since: DbTime) -> Value {
        let state: String = sqlx::query_scalar(AssertSqlSafe(self.sql.state.clone()))
            .bind(moment(since))
            .fetch_one(&self.db)
            .await
            .unwrap();
        serde_json::from_str(&state).unwrap()
    }
}

/// The context of the app over `db`; no call may leave it.
fn context(db: &Db) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    Cx {
        db: db.clone(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: std::sync::Arc::new(Config::new(
            settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
        )),
    }
}

fn moment(at: DbTime) -> String {
    at.to_string().trim_end_matches('Z').to_owned()
}

fn person(n: u128) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{n:012}")).unwrap()
}

fn who(v: &Value) -> Uuid {
    person(v.as_u64().unwrap().into())
}

fn number_of(id: Uuid) -> u64 {
    id.to_string()[24..].parse().unwrap()
}

/// TypeScript adds up its events in whatever order Postgres sends them, so a sum may differ in its last bits. Nothing else may.
fn close(got: &Value, want: &Value) -> bool {
    let number = |v: &Value| number::from_text(v.as_str().unwrap());
    let pairs = got.as_array().unwrap().iter().zip(want.as_array().unwrap());
    pairs.clone().count() == 8
        && pairs
            .map(|(got, want)| (number(got), number(want)))
            .all(|(got, want)| (got - want).abs() <= 4.0 * f64::EPSILON * want.abs())
}

/// Numbers as JavaScript prints them.
fn told(b: &TrustBreakdown) -> Value {
    let (i, t) = (&b.inputs, &b.inputs.tier);
    let floats = [
        f64::from(b.score),
        b.v,
        b.q,
        b.t,
        b.c,
        b.m,
        t.account_age_days,
        t.response_wilson,
    ];
    let window = |w: ReportWindow| [w.count, w.distinct_reporters, w.scams];
    let speed = &i.velocity;
    let speed = [speed.reviews24h, speed.reviews30d, speed.tx24h, speed.tx30d];
    let scam = |s: &ScamCharge| json!([s.key, s.report_id, s.confirmed_at_ms, s.stage.as_str()]);
    json!({
        "n": floats.map(number::to_string),
        "i": [
            i64::from(t.score), i64::from(t.transactions365), i64::from(t.distinct_buyer_reviews),
            i64::from(i.score_without_identity), i64::from(i.identity_worth), i64::try_from(i.verified_review_count).unwrap(),
            i64::from(i.score_without_released_scams), i.conversations90, i.active_listings, i.fresh_active_listings,
        ],
        "w": [window(t.reports90), window(t.reports180)],
        "f": [t.has_scam_hold, i.phone_verified, i.kyc_verified, i.has_released_scam],
        "v": speed.map(|n| n as i64),
        "s": i.scam_charges.iter().map(scam).collect::<Vec<_>>(),
        "c": [json!(b.cached.score), json!(b.cached.tier), json!(b.cached.identity_counted)],
    })
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_score_is_that_of_the_typescript() {
    let bench = Bench::new().await;
    let small = include_str!("../tests/fixtures/shared-lib-62-compute.json");
    let cases: Vec<Computed> = serde_json::from_str(&fixture("compute", small)).unwrap();
    assert!(cases.len() >= 15);
    let now = DbTime::from_millis(bench.sql.now).unwrap();
    let mut differ = 0;
    for (k, case) in cases.iter().enumerate() {
        bench.fill(&case.rows, now).await;
        let got = compute_at(&bench.db, person(1), now).await.unwrap();
        let mut got = told(&got.unwrap());
        if got["n"] != case.is["n"] {
            assert!(close(&got["n"], &case.is["n"]), "case {k}: {got}");
            differ += 1;
            got["n"] = case.is["n"].clone();
        }
        assert_eq!(got, case.is, "case {k}");
    }
    assert!(
        differ * 20 <= cases.len(),
        "{differ} of {} differ in a last bit",
        cases.len()
    );
    println!("{differ} of {} differ in a last bit", cases.len());
    let nobody = compute_at(&bench.db, person(77), now).await.unwrap();
    assert!(nobody.is_none());
}

fn stored(done: Result<Option<Recomputed>, Error>) -> Value {
    match done {
        Ok(done) => done.map_or(Value::Null, |r| json!([r.score, r.tier.as_str()])),
        Err(error) => failed(&error),
    }
}

fn failed(error: &Error) -> Value {
    let code = match error {
        Error::Db(error) if error.kind() == DbErrorKind::UniqueViolation => "P2002",
        Error::Db(error) if error.kind() == DbErrorKind::ForeignKeyViolation => "P2003",
        Error::Db(error) if error.kind() == DbErrorKind::NotFound => "P2025",
        _ => "other",
    };
    json!({ "error": code })
}

fn target(v: &Value) -> ChargeTarget {
    ChargeTarget {
        id: v[0].as_str().unwrap().to_owned(),
        target_profile_id: v[1].as_u64().map(|n| person(n.into())),
        target_seller_id: v[2].as_str().map(str::to_owned),
    }
}

fn targets(v: &Value) -> Vec<ChargeTarget> {
    v.as_array().unwrap().iter().map(target).collect()
}

fn known(done: Result<bool, Error>) -> Value {
    done.map_or_else(|error| failed(&error), Value::from)
}

fn done(done: Result<(), Error>) -> Value {
    done.map_or_else(|error| failed(&error), |()| Value::Null)
}

async fn act(db: &Db, op: &[Value]) -> Value {
    let points = |v: &Value| i32::try_from(v.as_i64().unwrap()).unwrap();
    match op[0].as_str().unwrap() {
        "recompute" => stored(recompute_trust(db, who(&op[1]), op[2].as_bool().unwrap()).await),
        "apply" => {
            let kind = match op[2].as_str().unwrap() {
                "manual_adjust" => EventKind::ManualAdjust,
                other => panic!("{other}"),
            };
            let meta = EventMeta {
                reason: op[4].as_str(),
                actor_id: op[5].as_u64().map(|n| person(n.into())),
                report_id: op[6].as_str(),
            };
            stored(apply_trust_event(db, who(&op[1]), kind, points(&op[3]), meta).await)
        }
        "penalize" => {
            let (seller, delta) = (op[1].as_str().unwrap(), points(&op[2]));
            done(penalize_seller(db, seller, delta, op[3].as_str(), op[4].as_str()).await)
        }
        "charge" => {
            let (report, delta) = (target(&op[1]), points(&op[2]));
            let charge: Result<_, DbError> = db
                .transaction(move |tx| {
                    Box::pin(async move { write_report_charge(tx, &report, delta).await })
                })
                .await;
            let Some(charge) = charge.unwrap() else {
                return Value::Null;
            };
            let landed = stored(land_report_charge(db, &charge).await);
            match charge {
                ReportCharge::Account(id) => json!([number_of(id), landed]),
                ReportCharge::Guest(seller) => json!([seller, landed]),
            }
        }
        "review" => done(record_review(db, who(&op[1])).await),
        "engagement" => known(record_engagement(db, who(&op[1])).await),
        "complete" => known(record_profile_complete(db, who(&op[1])).await),
        "opened" => known(record_new_account(db, who(&op[1])).await),
        "phone" => known(record_phone_verified(db, who(&op[1])).await),
        "reverse" => {
            let reports = targets(&op[1]);
            let why = match op[2].as_str().unwrap() {
                "appeal_won" => Why::AppealWon,
                _ => Why::Overturned,
            };
            let charged: Result<Vec<Uuid>, DbError> = db
                .transaction(move |tx| {
                    Box::pin(async move { record_charge_reversals(tx, &reports, why).await })
                })
                .await;
            let mut charged: Vec<u64> = charged.unwrap().into_iter().map(number_of).collect();
            charged.sort_unstable();
            json!(charged)
        }
        "charged" => {
            let charged = charged_report_ids(db, &targets(&op[1])).await.unwrap();
            let mut charged: Vec<String> = charged.into_iter().collect();
            charged.sort();
            json!(charged)
        }
        "settle" => {
            let ids: Vec<String> = serde_json::from_value(op[1].clone()).unwrap();
            let mut held = 0;
            let settled = settle_report_charges(&context(db), &ids, &mut held).await;
            json!([settled.unwrap(), held])
        }
        "initial" => {
            let owner = op[1].as_u64().map(|n| person(n.into()));
            let trust = initial_seller_trust(db, owner).await.unwrap();
            json!([trust.trust_score, trust.trust_tier])
        }
        "nightly" => json!(run_trust_maintenance(&context(db)).await.unwrap()),
        other => panic!("{other}"),
    }
}

/// With `SHARED_LIB_62_STANDINS` ranking and enforcement are the recorders in `oracle/standins`: what they were asked is compared too.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rows_left_are_those_of_the_typescript() {
    let bench = Bench::new().await;
    let recorded = std::env::var("SHARED_LIB_62_STANDINS").is_ok();
    let small = include_str!("../tests/fixtures/shared-lib-62-writes.json");
    let cases: Vec<Written> = serde_json::from_str(&fixture("writes", small)).unwrap();
    assert!(cases.len() >= 20);
    for (k, mut case) in cases.into_iter().enumerate() {
        let now = DbTime::now();
        bench.fill(&case.rows, now).await;
        let mut calls = Vec::new();
        for (op, answer) in case.ops.iter().zip(&mut case.answers) {
            let mut got = act(&bench.db, op).await;
            let settles = op[0] == "settle";
            if settles && !recorded {
                (got[1], answer[1]) = (Value::Null, Value::Null);
            }
            assert_eq!(got, *answer, "case {k}: {op:?}");
            if recorded {
                let mut made: Vec<Value> = sqlx::query_scalar::<_, String>(
                    "WITH gone AS (DELETE FROM calls RETURNING n, what) SELECT what FROM gone ORDER BY n",
                )
                .fetch_all(&bench.db)
                .await
                .unwrap()
                .iter()
                .map(|what| serde_json::from_str(what).unwrap())
                .collect();
                if settles || op[0] == "nightly" {
                    made.sort_by_key(Value::to_string);
                }
                calls.extend(made);
            }
        }
        let mut left = bench.state(now).await;
        if recorded {
            assert_eq!(calls, case.calls, "case {k}");
        } else {
            // The enforcement of the app writes to the profile too.
            (left["stamped"], case.left["stamped"]) = (Value::Null, Value::Null);
        }
        assert_eq!(left, case.left, "case {k}: {:?}", case.ops);
    }
}

/// Nothing is touched when a write fails.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_severity_nobody_knows_is_an_error_and_writes_nothing() {
    let bench = Bench::new().await;
    for severity in ["high", ""] {
        let rows = json!({
            "profiles": [{ "id": 1, "age": 1000, "score": 90, "tier": "trusted", "good": 1000 }],
            "reports": [{ "id": "rep0", "sev": severity, "status": "confirmed" }],
            "events": [{ "id": "ev0", "p": 1, "type": "report_confirmed", "d": -45, "rep": "rep0", "age": 1000 }],
        });
        let now = DbTime::now();
        bench.fill(&rows, now).await;
        let before = bench.state(now).await;
        let error = recompute_trust(&bench.db, person(1), true)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "report rep0 has an unknown severity");
        assert_eq!(bench.state(now).await, before);
    }
}

/// Of two at once one gets it, and the other hears `false`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_one_time_reason_is_written_once() {
    let bench = Bench::new().await;
    let rows = json!({ "profiles": [{ "id": 1, "age": 1000, "score": 60, "tier": "standard" }] });
    for _ in 0..10 {
        let now = DbTime::now();
        bench.fill(&rows, now).await;
        let tries = (0..4).map(|_| record_phone_verified(&bench.db, person(1)));
        let got = futures_util::future::join_all(tries).await;
        let won = got.into_iter().filter(|r| *r.as_ref().unwrap()).count();
        assert_eq!(won, 1);
        let left = bench.state(now).await;
        assert_eq!(left["events"].as_array().unwrap().len(), 1);
        assert_eq!(left["profiles"][0][0], 75);
    }
}

/// Out of time, or told to stop: what is under way ends, the rest is left as it was for another night, and the count says so.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_night_cut_short_leaves_the_rest() {
    let rows = json!({
        "profiles": (1..=9).map(|id| json!({ "id": id, "age": 1000, "score": 40, "tier": "restricted" })).collect::<Vec<_>>(),
    });
    for stopped in [false, true] {
        let bench = Bench::new().await;
        let now = DbTime::now();
        bench.fill(&rows, now).await;
        let before = bench.state(now).await;
        let limit = if stopped {
            bench.db.stop_jobs();
            MAINTENANCE_LIMIT
        } else {
            Duration::ZERO
        };
        assert_eq!(
            maintenance(&context(&bench.db), limit).await.unwrap(),
            (0, 9)
        );
        assert_eq!(bench.state(now).await, before);
        if !stopped {
            let night = run_trust_maintenance(&context(&bench.db)).await.unwrap();
            assert_eq!(night, (9, 9));
            assert_ne!(bench.state(now).await, before);
        }
    }
}

/// Each report takes its points from what the other left.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_reports_at_once_both_dock_a_guest() {
    let bench = Bench::new().await;
    let rows = json!({
        "sellers": [{ "id": "s2", "score": 100, "tier": "standard" }],
        "listings": [{ "id": "l1", "s": "s2", "status": "active", "ok": true, "posted": 1000, "upd": 1000, "score": 100 }],
    });
    for _ in 0..5 {
        let now = DbTime::now();
        bench.fill(&rows, now).await;
        let charge = |id: &str, delta: i32| {
            let report = target(&json!([id, null, "s2"]));
            bench.db.transaction(move |tx| {
                Box::pin(async move {
                    let charge = write_report_charge(tx, &report, delta).await?;
                    // Long enough for the other one to come while this is not saved yet.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Ok::<_, DbError>(charge)
                })
            })
        };
        let (a, b) = tokio::join!(charge("rep1", -45), charge("rep2", -18));
        for charge in [a, b] {
            assert_eq!(charge.unwrap(), Some(ReportCharge::Guest("s2".to_owned())));
        }
        let left = bench.state(now).await;
        assert_eq!(left["sellers"], json!([["s2", 37, "restricted"]]));
        assert_eq!(left["listings"][0][1], 37);
    }
}

#[test]
fn the_words_are_those_of_the_typescript() {
    let text = include_str!("../tests/fixtures/shared-lib-62-words.json");
    let words: Value = serde_json::from_str(text).unwrap();
    let mut seen = 0;
    for line in words["events"].as_array().unwrap() {
        let (kind, reason) = (line[0].as_str().unwrap(), line[1].as_str());
        assert_eq!(describe_trust_event(kind, reason), line[2], "{line}");
        seen += 1;
    }
    assert!(seen > 200);
    for line in words["reasons"].as_array().unwrap() {
        let severity = severity_for_reason(line[0].as_str().unwrap());
        let got = json!([line[0], severity.as_str(), severity_penalty(severity)]);
        assert_eq!(got, *line);
    }
    let constants = json!([
        BASE_SCORE,
        PHONE_VERIFIED_BONUS,
        FALSE_REPORT_PENALTY,
        REPORT_COOLDOWN_DAYS
    ]);
    assert_eq!(constants, words["constants"]);
}
