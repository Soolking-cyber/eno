//! Each case was run by `src/lib/image-provenance.ts`, through its own Prisma client, on equal rows (`w/shared-lib-21/oracle/db.ts`): what it
//! logged, which pages it refreshed and the rows it left are the fixture. pgvector's operator is written out in SQL there.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::json;

use super::*;

#[derive(Deserialize)]
struct Setting {
    once: Vec<String>,
    reset: Vec<String>,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    setup: Vec<String>,
    id: String,
    log: Vec<String>,
    refreshed: Value,
    left: Value,
}

async fn run(admin: &mut PgConnection, statements: &[String]) {
    for sql in statements {
        sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// `ENO_SL21_PROVENANCE` names the full recording.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn holds_as_the_typescript() {
    let url = std::env::var("ENO_SL21_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded = std::env::var("ENO_SL21_PROVENANCE").map_or_else(
        |_| include_str!("../tests/fixtures/shared-lib-21-provenance.jsonl").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recorded.lines();
    let setting: Setting = serde_json::from_str(lines.next().unwrap()).unwrap();
    run(&mut admin, &setting.once).await;
    let (mut n, mut held) = (0, 0);
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut admin, &setting.reset).await;
        run(&mut admin, &case.setup).await;
        let id = &case.id;
        let (mut log, mut refreshed) = (vec![], json!([]));
        match check(&db, id).await {
            Ok(None) => {}
            Ok(Some(h)) => {
                let (shared, photos, original) = (h.shared, h.photos, h.original);
                log.push(format!(
                    "[image-provenance] auto-held {id} (reused {shared}/{photos} from {original})"
                ));
                let options = json!({ "home": true, "teachers": h.teacher });
                refreshed = json!([[[id], "imageProvenance", options]]);
                held += 1;
            }
            Err(Stop::Removed) => log.push(format!(
                "[image-provenance] {id} was removed during the check — hold skipped"
            )),
            Err(Stop::Db(_)) => log.push("[image-provenance] failed (fail-open)".to_owned()),
        }
        assert_eq!(log, case.log, "{}", case.name);
        assert_eq!(refreshed, case.refreshed, "{}", case.name);
        let left: String = sqlx::query_scalar(AssertSqlSafe(setting.state.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        assert_eq!(left, case.left, "{}", case.name);
        n += 1;
    }
    assert!(n > 40 && held > 15, "{n} {held}");
}
