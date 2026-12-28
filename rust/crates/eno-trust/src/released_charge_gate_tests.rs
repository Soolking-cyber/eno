#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// Written by `w/shared-lib-44/oracle/db.ts` from the TypeScript, on the rows of `setup`.
#[derive(Deserialize)]
struct Recorded {
    setup: Vec<String>,
    cases: Vec<Case>,
    counts: Vec<(String, Gate)>,
    down: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    owner: Option<Uuid>,
    seller: String,
    /// A release was found, so the trust was worked out.
    asked: bool,
    /// What `computeTrustV2` said: the stage of each standing charge, and the score without the released ones.
    charges: Option<Vec<String>>,
    score: Option<i32>,
    standing: Option<Standing>,
    gate: Option<Gate>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Standing {
    waives_restricted: bool,
    limit: i64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gate {
    waives_restricted: bool,
    limit: i64,
    active: i64,
    remaining: i64,
}

impl From<Standing> for ReleasedChargeStanding {
    fn from(s: Standing) -> Self {
        Self {
            waives_restricted: s.waives_restricted,
            limit: s.limit,
        }
    }
}

impl From<Gate> for ReleasedChargeGate {
    fn from(g: Gate) -> Self {
        Self {
            waives_restricted: g.waives_restricted,
            limit: g.limit,
            active: g.active,
            remaining: g.remaining,
        }
    }
}

fn recorded() -> Recorded {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-44-gate.json")).unwrap()
}

async fn start(setup: &[String]) -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_44_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in setup {
        run(&mut admin, sql).await;
    }
    (db, admin)
}

async fn run(admin: &mut PgConnection, sql: &str) {
    sqlx::query(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}

#[test]
fn the_waiver_is_decided_as_in_the_typescript() {
    let mut n = 0;
    for case in recorded().cases.iter().filter(|case| case.asked) {
        let charges: Vec<ScamCharge> = case
            .charges
            .as_ref()
            .unwrap()
            .iter()
            .map(|stage| charge(stage))
            .collect();
        let got = standing(&charges, case.score.unwrap());
        assert_eq!(got, case.standing.map(Into::into), "{}", case.name);
        n += 1;
    }
    assert!(n > 8, "{n}");
    // The floor itself is enough.
    let released = [charge("released")];
    let waived = |score| standing(&released, score).unwrap().waives_restricted;
    assert_eq!([59, 60, 61].map(waived), [false, true, true]);
}

fn charge(stage: &str) -> ScamCharge {
    ScamCharge {
        key: "k".to_owned(),
        report_id: None,
        confirmed_at_ms: 0,
        stage: match stage {
            "released" => ScamStage::Released,
            _ => ScamStage::Held,
        },
    }
}

/// `SHARED_LIB_44_DB="$(fleetdb shared-lib-44)"`: it is emptied. The tests of the unit run one after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn releases_and_active_listings_are_read_as_in_the_typescript() {
    let recorded = recorded();
    let (db, mut admin) = start(&recorded.setup).await;
    for case in &recorded.cases {
        let Some(owner) = case.owner else {
            let none = released_charge_gate(&db, None, &case.seller).await.unwrap();
            assert_eq!(none, None);
            continue;
        };
        let asked = was_ever_released(&db, owner).await.unwrap();
        assert_eq!(asked, case.asked, "{}", case.name);
        if !asked {
            let gate = released_charge_gate(&db, Some(owner), &case.seller).await;
            assert_eq!(gate.unwrap(), None, "{}", case.name);
        }
    }
    for (seller, want) in recorded.counts {
        let standing = ReleasedChargeStanding {
            waives_restricted: want.waives_restricted,
            limit: want.limit,
        };
        let got = released_charge_gate_for(&db, standing, &seller).await;
        assert_eq!(got.unwrap(), want.into(), "{seller}");
    }
    run(&mut admin, r#"ALTER TABLE "TrustEvent" RENAME TO unit_44"#).await;
    let down = released_charge_standing(&db, Some(Uuid::from_u128(1))).await;
    run(&mut admin, r#"ALTER TABLE unit_44 RENAME TO "TrustEvent""#).await;
    assert!(down.is_err() && recorded.down == "throws");
}

/// It passed on 2026-12-27 with that unit's own files beside these. Without them the two tests above hold the two sides.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_whole_gate_of_the_typescript() {
    let recorded = recorded();
    let (db, _admin) = start(&recorded.setup).await;
    for case in recorded.cases {
        let standing = released_charge_standing(&db, case.owner).await.unwrap();
        assert_eq!(standing, case.standing.map(Into::into), "{}", case.name);
        let gate = released_charge_gate(&db, case.owner, &case.seller).await;
        assert_eq!(gate.unwrap(), case.gate.map(Into::into), "{}", case.name);
    }
}
