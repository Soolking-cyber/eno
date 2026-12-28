//! The rows of `oracle/common.ts` in the unit's throwaway database, for the tests of the feed here and in `eno-browse`:
//! `FEED_DB="$(fleetdb shared-app_api_listings-1)"`. The tables are emptied.

use std::collections::BTreeSet;
use std::sync::Arc;

use eno_base::edition::{Edition, EditionConfig};
use eno_core::cx::{Config, Cx};
use eno_core::edition_scope::EditionScope;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::Value;

const ROWS: [&str; 2] = [
    include_str!("../../tests/fixtures/feed-query-rows-1.jsonl"),
    include_str!("../../tests/fixtures/feed-query-rows-2.jsonl"),
];

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) struct Run {
    pub(crate) cx: Cx,
    pub(crate) edition: EditionScope,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

/// One table: what most of its rows share, and what each has of its own.
async fn insert(admin: &mut PgConnection, table: &str, base: &Value, rows: Vec<Value>) {
    let names: BTreeSet<&String> = rows
        .iter()
        .chain([base])
        .flat_map(|row| row.as_object().unwrap().keys())
        .collect();
    let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let names = names.join(", ");
    let sql = format!(
        r#"INSERT INTO "{table}" ({names}) SELECT {names}
           FROM jsonb_populate_recordset(jsonb_populate_record(NULL::"{table}", $1), $2)"#
    );
    sqlx::query(AssertSqlSafe(sql))
        .bind(base)
        .bind(Value::Array(rows))
        .execute(admin)
        .await
        .unwrap();
}

impl Run {
    pub(crate) async fn start() -> Self {
        let turn = ONE_AT_A_TIME.lock().await;
        let url = std::env::var("FEED_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let mut admin = PgConnection::connect(&url).await.unwrap();
        sqlx::query(
            r#"TRUNCATE "Listing", "Seller", "Profile", "Category", "Translation" CASCADE"#,
        )
        .execute(&mut admin)
        .await
        .unwrap();
        let mut table: Option<(String, Value, Vec<Value>)> = None;
        for line in ROWS.iter().flat_map(|rows| rows.lines()) {
            let line: Value = serde_json::from_str(line).unwrap();
            if let Some(head) = line.as_array() {
                let next = (
                    head[0].as_str().unwrap().to_owned(),
                    head[1].clone(),
                    Vec::new(),
                );
                if let Some((name, base, rows)) = table.replace(next) {
                    insert(&mut admin, &name, &base, rows).await;
                }
            } else {
                table.as_mut().unwrap().2.push(line);
            }
        }
        let (name, base, rows) = table.unwrap();
        insert(&mut admin, &name, &base, rows).await;

        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::open(&config).unwrap();
        let edition = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: vec!["desk@example.test".to_owned()],
            allowed_emails: Vec::new(),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        };
        let gates = ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety");
        Self {
            edition: EditionScope::new(db.clone(), &edition),
            cx: Cx {
                db,
                fetch: eno_fetch::Fetch::public().unwrap(),
                bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
                storage: None,
                config: Arc::new(Config::new([(gates.0.to_owned(), gates.1.to_owned())])),
            },
            _turn: turn,
        }
    }
}
