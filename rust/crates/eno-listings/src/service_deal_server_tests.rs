//! Compared with recordings of the TypeScript, `oracle/db.ts`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection};

use super::*;

#[derive(Deserialize)]
struct Fixture {
    clear: Vec<String>,
    /// Prints the rows that are left.
    state: String,
    #[serde(rename = "auditState")]
    audit_state: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    /// What another connection holds during the call.
    #[serde(default)]
    hold: Vec<String>,
    #[serde(default)]
    undo: Vec<String>,
    call: String,
    args: Vec<Value>,
    /// `{ ok }` or `{ error }`.
    answer: Value,
    left: Option<String>,
    audit: Option<String>,
}

fn word(kind: DealKind) -> &'static str {
    match kind {
        DealKind::Rental => "rental",
        DealKind::Lesson => "lesson",
        DealKind::Service => "service",
        DealKind::Purchase => "purchase",
    }
}

fn said(answer: Result<Value, DbError>) -> Value {
    match answer {
        // As JavaScript writes numbers: 1, not 1.0.
        Ok(value) => json!({ "ok": json::parse(&json::stringify(&value).unwrap()).unwrap() }),
        Err(error) if is_missing_relation(&error) => json!({ "error": "missing" }),
        Err(error) => json!({ "error": error.sqlstate() }),
    }
}

struct Run {
    db: Db,
    admin: PgConnection,
    fixture: Fixture,
}

impl Run {
    async fn start() -> Self {
        let url = std::env::var("SHARED_LIB_51_DB").expect("SHARED_LIB_51_DB");
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let read = |file| serde_json::from_str::<Fixture>(file).unwrap();
        let mut fixture = read(include_str!("../tests/fixtures/shared-lib-51-deals.json"));
        let more = read(include_str!(
            "../tests/fixtures/shared-lib-51-compliance.json"
        ));
        fixture.cases.extend(more.cases);
        let mut admin = PgConnection::connect(&url).await.unwrap();
        // The tests of this unit share the database: one at a time, until this connection closes.
        sqlx::raw_sql("SELECT pg_advisory_lock(51)")
            .execute(&mut admin)
            .await
            .unwrap();
        Self {
            db: Db::connect(&config).await.unwrap(),
            admin,
            fixture,
        }
    }

    async fn sql(&mut self, all: &[String]) {
        for sql in all {
            let sql = AssertSqlSafe(sql.clone());
            sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
        }
    }

    async fn ask(&mut self, sql: &str) -> String {
        sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap()
    }

    /// `whole`: with the audit row, which is another unit's.
    async fn cases(&mut self, whole: bool, wanted: impl Fn(&Case) -> bool) -> usize {
        let clear = std::mem::take(&mut self.fixture.clear);
        let cases = std::mem::take(&mut self.fixture.cases);
        let mut count = 0;
        for case in cases.into_iter().filter(wanted) {
            self.sql(&clear).await;
            self.sql(&case.sql).await;
            let url = std::env::var("SHARED_LIB_51_DB").unwrap();
            let mut other = PgConnection::connect(&url).await.unwrap();
            sqlx::raw_sql("BEGIN").execute(&mut other).await.unwrap();
            for hold in &case.hold {
                let hold = AssertSqlSafe(hold.clone());
                sqlx::raw_sql(hold).execute(&mut other).await.unwrap();
            }
            let answer = said(call(&self.db, &case, whole).await);
            other.close().await.unwrap();
            self.sql(&case.undo).await;
            assert_eq!(answer, case.answer, "{} {:?}", case.name, case.args);
            if let Some(left) = &case.left {
                let state = self.fixture.state.clone();
                assert_eq!(&self.ask(&state).await, left, "{}", case.name);
            }
            if let (true, Some(audit)) = (whole, &case.audit) {
                let state = self.fixture.audit_state.clone();
                assert_eq!(&self.ask(&state).await, audit, "{}", case.name);
            }
            count += 1;
        }
        count
    }
}

async fn call(db: &Db, case: &Case, whole: bool) -> Result<Value, DbError> {
    let text = |at: usize| {
        case.args
            .get(at)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let convo = text(0);
    Ok(match case.call.as_str() {
        "read" => json!(read_deal_confirmation(db, &convo).await?),
        "readSoft" => json!(read_deal_confirmation_soft(db, &convo).await),
        "compliance" => {
            let thread = case.args.get(1).filter(|l| l.is_object()).map(|l| {
                let words = |key| l.get(key).and_then(Value::as_str).map(str::to_owned);
                ThreadListingBits {
                    id: words("id").unwrap(),
                    compliance_status: words("complianceStatus"),
                    verified: l.get("verified").and_then(Value::as_bool),
                    verification_notes: words("verificationNotes"),
                }
            });
            json!(deal_listing_compliance(db, &convo, thread.as_ref()).await?)
        }
        "holds" => json!(thread_holds_deal(db, &convo).await?),
        "holdsTx" => {
            let held = db.transaction::<_, DbError, _>(move |tx| {
                Box::pin(async move { thread_holds_deal_tx(tx, &convo).await })
            });
            json!(held.await?)
        }
        "live" => {
            let ids = case.args.first().and_then(Value::as_array).unwrap();
            let ids: Vec<String> = ids
                .iter()
                .map(|id| id.as_str().unwrap().to_owned())
                .collect();
            let deals: BTreeMap<_, _> = live_deals_for(db, &ids).await.into_iter().collect();
            let deals = deals.into_iter().map(|(id, deal)| {
                (
                    id,
                    json!({ "kind": word(deal.kind), "confirmedAt": deal.confirmed_at }),
                )
            });
            Value::Object(deals.collect())
        }
        "clock" => {
            let waited = db.transaction::<_, DbError, _>(|tx| {
                Box::pin(async move {
                    lock_deal_row(tx, "none").await?;
                    sqlx::query("SELECT pg_sleep(0.2)")
                        .execute(&mut **tx)
                        .await?;
                    let start: OffsetDateTime = sqlx::query_scalar("SELECT now()")
                        .fetch_one(&mut **tx)
                        .await?;
                    Ok(db_now(tx).await?.millis() - DbTime::from(start).millis())
                })
            });
            json!(waited.await? >= 190)
        }
        "withdraw" => {
            let (admin, report) = (text(1), text(2));
            let seen = time::OffsetDateTime::parse(
                &text(3),
                &time::format_description::well_known::Rfc3339,
            );
            let seen = DbTime::from(seen.unwrap());
            if !whole && case.answer == json!({ "ok": { "ok": true } }) {
                return without_audit(db, case, admin, report, seen).await;
            }
            match admin_withdraw_deal(db, &convo, &admin, &report, seen).await? {
                Ok(()) => json!({ "ok": true }),
                Err(reason) => json!({ "ok": false, "reason": reason.as_str() }),
            }
        }
        other => panic!("{other}"),
    })
}

/// [`admin_withdraw_deal`] up to the audit row, and that row beside the one TypeScript wrote.
async fn without_audit(
    db: &Db,
    case: &Case,
    admin: String,
    report: String,
    seen: DbTime,
) -> Result<Value, DbError> {
    let convo = case
        .args
        .first()
        .and_then(Value::as_str)
        .unwrap()
        .to_owned();
    let (thread, id) = (convo.clone(), report.clone());
    let deal = db
        .transaction_with(TxOptions::limit(WITHDRAW_LIMIT), move |tx| {
            Box::pin(async move { withdraw(tx, &thread, &id, seen).await })
        })
        .await
        .unwrap();
    let detail = audit_detail(&deal, &convo, &report);
    let row = audit_row(&deal, &admin, &detail);
    assert_eq!(
        (row.actor_type, row.subject_type),
        (ActorType::Admin, SubjectType::Seller)
    );
    assert!(row.legal_basis.is_none());
    let audit: Value = serde_json::from_str(case.audit.as_deref().unwrap()).unwrap();
    assert_eq!(
        json!([[
            "admin",
            row.actor_id,
            row.actor_ip,
            row.action,
            "seller",
            row.subject_id,
            row.detail,
            null
        ]]),
        audit
    );
    Ok(json!({ "ok": true }))
}

/// `SHARED_LIB_51_DB="$(fleetdb shared-lib-51)"`. The database is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_in_typescript() {
    let count = Run::start().await.cases(false, |_| true).await;
    assert!(count > 150, "{count}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_withdrawal_with_its_audit_row() {
    let count = Run::start()
        .await
        .cases(true, |c| c.call == "withdraw")
        .await;
    assert!(count > 20, "{count}");
}

#[derive(Deserialize)]
struct Desks {
    sellers: Vec<String>,
    fails: bool,
    visa: Vec<String>,
    trip: Option<String>,
}

#[test]
fn desks_as_in_typescript() {
    let cases: Vec<(String, Option<String>, Desks, bool)> =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-51-desks.json")).unwrap();
    for (seller, listing, desks, answer) in cases {
        let got = listing_to_look_up(&seller, listing.as_deref()).is_none_or(|listing| {
            let sellers = if desks.fails {
                Err("down")
            } else {
                Ok(desks.sellers.clone())
            };
            let listings = desks.visa.iter().chain(&desks.trip).map(String::as_str);
            on_a_desk(&seller, listing, sellers, listings)
        });
        assert_eq!(got, answer, "{seller} {listing:?}");
    }
}

#[derive(Deserialize)]
struct Shops {
    env: std::collections::HashMap<String, String>,
    sql: Vec<String>,
    cases: Vec<(String, Option<String>, bool)>,
}

/// With the real look-ups on real rows, `oracle/desks.ts`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn desks_looked_up_as_in_typescript() {
    let mut run = Run::start().await;
    let shops: Vec<Shops> = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-51-desk-rows.json"
    ))
    .unwrap();
    for Shops { env, sql, cases } in shops {
        run.sql(&sql).await;
        let config = eno_core::cx::Config::new(env.clone());
        let owners = |key| trip_desk_owner_emails(config.get(key));
        let (visa, trip) = (
            owners("VISA_SHOP_OWNER_EMAIL"),
            owners("TRIP_DESK_OWNER_EMAIL"),
        );
        let hidden = match config.get("HIDDEN_DESK_OWNER_EMAILS") {
            Some(_) => owners("HIDDEN_DESK_OWNER_EMAILS"),
            None => [visa.clone(), trip.clone()].concat(),
        };
        let edition = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: hidden,
            allowed_emails: Vec::new(),
            visa_emails: visa,
            trip_emails: trip,
        };
        let scope = EditionScope::new(run.db.clone(), &edition);
        let cx = Cx {
            db: run.db.clone(),
            fetch: eno_fetch::Fetch::public().unwrap(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: std::sync::Arc::new(config),
        };
        assert!(cases.len() > 100);
        for (seller, listing, answer) in cases {
            let got = is_eno_desk_thread(&cx, &scope, &seller, listing.as_deref()).await;
            assert_eq!(got, answer, "{env:?} {seller} {listing:?}");
        }
    }
}
