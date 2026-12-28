//! Against what `src/lib/rent-reference-store.ts` answered and left behind (`fleet` oracle `store.ts`).
#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use eno_db::{DbConfig, RoleCheck};
use serde_json::json;

use super::*;

fn lines(name: &str) -> Vec<Value> {
    let path = format!("{}/tests/fixtures/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect()
}

fn mask(approval: &Approval) -> Approval {
    let at = &approval.approved_at;
    assert!(at.len() == 24 && at.ends_with('Z'), "{at}");
    Approval {
        approved_at: "T".to_owned(),
        ..approval.clone()
    }
}

fn shown<T: Serialize>(value: &T) -> String {
    json::stringify(value).unwrap()
}

fn thrown(error: &StoreError) -> String {
    let code = match error {
        StoreError::Db(db) => db.sqlstate().unwrap(),
        other => other.to_string(),
    };
    shown(&json!({ "throws": code }))
}

async fn run(db: &Db, op: &Value) -> String {
    let revision = op["revision"].as_str().unwrap_or_default();
    let actor = op["actor"].as_str().unwrap_or_default();
    match op["op"].as_str().unwrap() {
        "save" => {
            let name = op["agg"].as_str().unwrap();
            let at = ["v1", "v2", "same", "old", "v3", "tampered"]
                .iter()
                .position(|n| *n == name)
                .unwrap();
            let agg = lines("rent_reference_known").swap_remove(at)["aggregate"].take();
            match save_revision(db, &agg, actor).await {
                Ok(created) => shown(&created),
                Err(error) => thrown(&error),
            }
        }
        "get" => shown(&get_revision(db, revision).await.unwrap()),
        "latest" => shown(&latest_revision(db).await.unwrap()),
        "approved" => shown(&approved_revision(db, revision).await.unwrap()),
        "current" => shown(&current_approved(db).await.unwrap().map(
            |(aggregate, approval)| json!({ "aggregate": aggregate, "approval": mask(&approval) }),
        )),
        "history" => {
            let limit = op["limit"].as_f64().map_or(50, |n| n as i64);
            let all = approval_history(db, limit).await.unwrap();
            shown(&all.iter().map(mask).collect::<Vec<_>>())
        }
        "approve" => match approve_revision(db, revision, actor, op["reason"].as_str()).await {
            Ok(Ok(approval)) => shown(&json!({ "ok": true, "approval": mask(&approval) })),
            Ok(Err(refusal)) => shown(&json!({ "ok": false, "error": refusal.as_str() })),
            Err(error) => thrown(&error),
        },
        "sql" => {
            let statement = op["sql"].as_str().unwrap().to_owned();
            let done = sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(db.one_write())
                .await;
            match done {
                Ok(done) => shown(&done.rows_affected()),
                Err(error) => thrown(&StoreError::from(error)),
            }
        }
        other => unreachable!("{other}"),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_store_answers() {
    let url = std::env::var("ENO_RENT_REFERENCE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let steps = lines("rent_reference_ddl");
    db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::raw_sql("DROP TABLE IF EXISTS rent_reference_approval, rent_reference_revision")
                .execute(&mut **tx)
                .await?;
            for step in steps {
                let step = step.as_str().unwrap().to_owned();
                sqlx::raw_sql(sqlx::AssertSqlSafe(step))
                    .execute(&mut **tx)
                    .await?;
            }
            Ok::<_, StoreError>(())
        })
    })
    .await
    .unwrap();

    for (i, op) in lines("rent_reference_ops").iter().enumerate() {
        assert_eq!(
            run(&db, op).await,
            op["got"].as_str().unwrap(),
            "step {i} {}",
            op["op"]
        );
    }

    // The rows left, columns as text.
    type Stored = (String, String, String, i32, String, String);
    type Approved = (i64, String, String, String, Option<String>, String, String);
    let revisions = sqlx::query_as::<_, Stored>(
        "SELECT revision, digest, as_of::text, rules_version, aggregate::text, created_by FROM rent_reference_revision ORDER BY revision",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let approvals = sqlx::query_as::<_, Approved>(
        "SELECT id, revision, kind, approved_by, supersedes, change::text, reason FROM rent_reference_approval ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let left: Vec<Value> = revisions
        .into_iter()
        .map(|r| json!([r.0, r.1, r.2, r.3.to_string(), r.4, r.5]))
        .chain(
            approvals
                .into_iter()
                .map(|a| json!([a.0.to_string(), a.1, a.2, a.3, a.4, a.5, a.6])),
        )
        .collect();
    assert_eq!(left, lines("rent_reference_left"));
}
