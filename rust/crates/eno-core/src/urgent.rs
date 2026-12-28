//! `src/lib/urgent.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, DbTime, sqlx};

pub const URGENT_DURATION_MS: i64 = 7 * 86_400_000;
pub const URGENT_COOLDOWN_MS: i64 = 7 * 86_400_000;
pub const URGENT_MAX_ACTIVE_PER_SELLER: i64 = 2;

/// Whether a listing may be marked urgent now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrgentGate {
    /// Yes, until then.
    Activate { until: DbTime },
    /// It is urgent already.
    AlreadyActive,
    /// `urgent_cooldown`
    Cooldown,
    /// `urgent_quota`
    Quota,
}

/// The seller has fewer than two urgent listings, this one aside.
///
/// # Errors
/// The database did not answer.
pub async fn urgent_quota_free(
    db: &Db,
    seller_id: &str,
    exclude: Option<&str>,
    now: DbTime,
) -> Result<bool, DbError> {
    let urgent: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Listing" WHERE "sellerId" = $1 AND "urgentUntil" > $2 AND "status" <> 'removed' AND ($3::text IS NULL OR "id" <> $3)"#,
    )
    .bind(seller_id)
    .bind(now)
    // An empty id excludes nothing.
    .bind(exclude.filter(|id| !id.is_empty()))
    .fetch_one(db)
    .await?;
    Ok(urgent < URGENT_MAX_ACTIVE_PER_SELLER)
}

/// `until`: the listing's `urgentUntil`.
///
/// # Errors
/// The database did not answer.
pub async fn activate_urgent_gate(
    db: &Db,
    id: &str,
    seller_id: &str,
    until: Option<DbTime>,
    now: DbTime,
) -> Result<UrgentGate, DbError> {
    if let Some(decided) = by_the_clock(until, now) {
        return Ok(decided);
    }
    if !urgent_quota_free(db, seller_id, Some(id), now).await? {
        return Ok(UrgentGate::Quota);
    }
    let until = DbTime::from_millis(now.millis() + URGENT_DURATION_MS).unwrap_or(now);
    Ok(UrgentGate::Activate { until })
}

fn by_the_clock(until: Option<DbTime>, now: DbTime) -> Option<UrgentGate> {
    let until = until?;
    if until > now {
        Some(UrgentGate::AlreadyActive)
    } else if now.millis() < until.millis() + URGENT_COOLDOWN_MS {
        Some(UrgentGate::Cooldown)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_clock_decides_first() {
        let at = |ms: i64| DbTime::from_millis(1_790_000_000_000 + ms).unwrap();
        for (until, want) in [
            (None, None),
            (Some(1), Some(UrgentGate::AlreadyActive)),
            (Some(0), Some(UrgentGate::Cooldown)),
            (Some(1 - URGENT_COOLDOWN_MS), Some(UrgentGate::Cooldown)),
            (Some(-URGENT_COOLDOWN_MS), None),
        ] {
            assert_eq!(by_the_clock(until.map(at), at(0)), want, "{until:?}");
        }
    }

    /// `SHARED_LIB_63_DB="$(fleetdb shared-lib-63)"`: a throwaway database with the site's tables, which are emptied.
    async fn database() -> (Db, PgConnection) {
        let url = std::env::var("SHARED_LIB_63_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        (
            Db::open(&config).unwrap(),
            PgConnection::connect(&url).await.unwrap(),
        )
    }

    /// The rows `oracle/db.ts` wrote.
    async fn seed(admin: &mut PgConnection, case: &Value) {
        let mut sql = r#"SET session_replication_role = replica; TRUNCATE "Profile","Seller","Listing","Conversation","Notification","ForumUserBlock","Category",kv_store CASCADE"#.to_owned();
        for statement in case["sql"].as_array().unwrap() {
            sql.push(';');
            sql.push_str(statement.as_str().unwrap());
        }
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(admin)
            .await
            .unwrap();
    }

    fn cases(kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_63_FULL")
            .map(|dir| std::fs::read_to_string(format!("{dir}/db.jsonl")).unwrap());
        full.unwrap_or_else(|_| kept.to_owned())
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// `oracle/db.ts` held the clock still, so the edges are to the millisecond.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn as_typescript_on_equal_rows() {
        let (db, mut admin) = database().await;
        let mut n = 0;
        for case in cases(include_str!("../tests/fixtures/shared-lib-63-urgent.jsonl")) {
            if case["kind"] != "urgent" {
                continue;
            }
            seed(&mut admin, &case).await;
            let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
            for call in case["calls"].as_array().unwrap() {
                let ask = &call[0];
                let got = if let Some(seller) = ask["free"].as_str() {
                    json!(
                        urgent_quota_free(&db, seller, ask["without"].as_str(), now)
                            .await
                            .unwrap()
                    )
                } else {
                    let until = ask["until"].as_i64().and_then(DbTime::from_millis);
                    let (id, seller) =
                        (ask["id"].as_str().unwrap(), ask["seller"].as_str().unwrap());
                    match activate_urgent_gate(&db, id, seller, until, now)
                        .await
                        .unwrap()
                    {
                        UrgentGate::Activate { until } => json!(until.millis()),
                        UrgentGate::AlreadyActive => json!("noop"),
                        UrgentGate::Cooldown => json!("urgent_cooldown"),
                        UrgentGate::Quota => json!("urgent_quota"),
                    }
                };
                assert_eq!(got, call[1], "{ask} {}", case["sql"]);
                n += 1;
            }
        }
        assert!(n > 100, "{n}");
    }
}
