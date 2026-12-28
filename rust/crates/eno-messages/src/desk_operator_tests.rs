#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

/// The first line of the fixture; every other line is a [`Run`]. TypeScript wrote them on an empty database.
#[derive(Deserialize)]
struct World {
    sql: Vec<String>,
    requests: Vec<String>,
}

/// One process: the settings are read when it starts.
#[derive(Deserialize)]
struct Run {
    env: HashMap<String, String>,
    asked: Vec<Asked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    email: Option<String>,
    visa: Value,
    trip: Value,
    /// Whether each request is in that scope.
    visa_scope: Option<Vec<bool>>,
    trip_scope: Option<Vec<bool>>,
    /// `tripDeskOperatorFor` for each request.
    operators: Vec<Option<String>>,
}

fn as_recorded(scope: Option<&DeskScope>) -> Value {
    match scope {
        None => Value::Null,
        Some(DeskScope::All { operator }) => json!({ "operator": operator, "all": true }),
        Some(DeskScope::Desk {
            operator,
            desk_profile_id,
        }) => json!({ "operator": operator, "all": false, "deskProfileId": desk_profile_id }),
    }
}

async fn in_scope(db: &Db, requests: &[String], scope: Option<&DeskScope>) -> Option<Vec<bool>> {
    let mut answers = Vec::new();
    for request in requests {
        answers.push(trip_request_in_scope(db, request, scope?).await.unwrap());
    }
    Some(answers)
}

/// `ENO_LIB9_DB="$(fleetdb shared-lib-9)"`. The database is emptied. `ENO_LIB9_APP`: the login of the service that `oracle/role.sh` makes, for
/// everything the code itself reads and writes.
async fn databases() -> (Db, PgConnection) {
    let url = std::env::var("ENO_LIB9_DB").unwrap();
    let app = std::env::var("ENO_LIB9_APP").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let config = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_scopes_as_typescript() {
    let (db, mut admin) = databases().await;
    let mut lines = include_str!("../tests/fixtures/shared-lib-9-desk.jsonl").lines();
    let world: World = serde_json::from_str(lines.next().unwrap()).unwrap();
    for sql in &world.sql {
        let sql = sqlx::AssertSqlSafe(sql.clone());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let mut desks = 0;
    for line in lines {
        let run: Run = serde_json::from_str(line).unwrap();
        let cfg = Config::new(run.env);
        for asked in run.asked {
            let email = asked.email.as_deref();
            let visa = visa_desk_scope(&db, &cfg, email).await;
            let trip = trip_desk_scope(&db, &cfg, email).await;
            assert_eq!(as_recorded(visa.as_ref()), asked.visa, "{email:?}");
            assert_eq!(as_recorded(trip.as_ref()), asked.trip, "{email:?}");
            let requests = &world.requests;
            let of_visa = in_scope(&db, requests, visa.as_ref()).await;
            assert_eq!(of_visa, asked.visa_scope, "{email:?}");
            let of_trip = in_scope(&db, requests, trip.as_ref()).await;
            assert_eq!(of_trip, asked.trip_scope, "{email:?}");
            for (request, operator) in requests.iter().zip(asked.operators) {
                let got = trip_desk_operator_for(&db, &cfg, email, request).await;
                assert_eq!(got.unwrap(), operator, "{email:?} {request:?}");
            }
            desks += usize::from(matches!(trip, Some(DeskScope::Desk { .. })));
        }
    }
    assert!(desks > 5, "{desks}");

    // Different on purpose: TypeScript passes the NUL on and Postgres refuses it.
    let desk = DeskScope::Desk {
        operator: String::new(),
        desk_profile_id: Uuid::nil(),
    };
    assert!(!trip_request_in_scope(&db, "r\0", &desk).await.unwrap());

    // An error stays an error.
    let rename = r#"ALTER TABLE "TripAssistanceRequest" RENAME TO "Elsewhere""#;
    sqlx::raw_sql(rename).execute(&mut admin).await.unwrap();
    let lost = trip_request_in_scope(&db, "r1", &desk).await;
    let back = r#"ALTER TABLE "Elsewhere" RENAME TO "TripAssistanceRequest""#;
    sqlx::raw_sql(back).execute(&mut admin).await.unwrap();
    assert!(lost.is_err());
}
