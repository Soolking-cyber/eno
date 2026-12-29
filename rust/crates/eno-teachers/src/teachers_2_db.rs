//! The throwaway database of the tests of `dm_quota.rs` and `draft.rs`.
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use js_compat::json::mend_surrogates;
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

pub(crate) struct Tables {
    /// They are emptied, so one test at a time.
    _turn: MutexGuard<'static, ()>,
    pub(crate) db: Db,
    pub(crate) admin: PgConnection,
}

/// `TEACHERS_2_DB="$(fleetdb shared-lib_teachers-2)"`: a throwaway database with the site's tables. `TEACHERS_2_APP`: the login that
/// `oracle/role.sh` makes, with the rights of `grants.toml` and no more, for everything the code itself reads and writes.
pub(crate) async fn tables() -> Tables {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    let url = std::env::var("TEACHERS_2_DB").unwrap();
    let app = std::env::var("TEACHERS_2_APP").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let config = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    crate::test_people::all_signed_in(&mut admin).await;
    Tables {
        _turn: turn,
        db: Db::connect(&config).await.unwrap(),
        admin,
    }
}

/// `uid` of `oracle/db.ts`.
pub(crate) fn uid(n: i64) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{n:012}")).unwrap()
}

impl Tables {
    pub(crate) async fn run(&mut self, sql: &str) {
        sqlx::query(AssertSqlSafe(sql.to_owned()))
            .execute(&mut self.admin)
            .await
            .unwrap();
    }

    /// Empties the tables and fills them as `fill` of `oracle/db.ts` does.
    pub(crate) async fn fill(&mut self, empty: &Value, seed: &Value) {
        self.run(empty.as_str().unwrap()).await;
        let seat = eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS[2].to_uppercase();
        for part in seed.as_array().unwrap() {
            let table = part[0].as_str().unwrap();
            let mut columns: Vec<&String> = part[1].as_object().unwrap().keys().collect();
            for row in part[2].as_array().unwrap() {
                columns.extend(row.as_object().unwrap().keys());
            }
            columns.sort();
            columns.dedup();
            let columns: Vec<String> = columns.iter().map(|name| format!(r#""{name}""#)).collect();
            let columns = columns.join(", ");
            let sql = format!(
                r#"INSERT INTO "{table}" ({columns}) SELECT {columns}
                   FROM jsonb_array_elements($2::text::jsonb) r, jsonb_populate_record(NULL::"{table}", $1::text::jsonb || r)"#
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(part[1].to_string())
                .bind(part[2].to_string().replace("{SEAT}", &seat))
                .execute(&mut self.admin)
                .await
                .unwrap();
        }
    }

    /// Each row as the JSON text its statement makes.
    pub(crate) async fn rows(&mut self, sql: &Value) -> Value {
        let sql = sql.as_str().unwrap().to_owned();
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_all(&mut self.admin)
            .await
            .unwrap();
        rows.iter()
            .map(|row| serde_json::from_str::<Value>(row).unwrap())
            .collect()
    }
}

/// The lines of a recording: the fixture, or the whole one from the folder `TEACHERS_2_FULL`.
pub(crate) fn recording(name: &str, fixture: &str) -> Vec<Value> {
    let text = std::env::var("TEACHERS_2_FULL").map_or_else(
        |_| fixture.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    );
    text.lines()
        // Half an emoji is U+FFFD in Rust (decision 24).
        .map(|line| serde_json::from_str(&mend_surrogates(line)).unwrap())
        .collect()
}
