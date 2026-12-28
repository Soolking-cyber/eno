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

    /// `oracle/db2.ts` wrote the same rows. `{"$ago": seconds}` is a moment before `start`.
    async fn seed(admin: &mut PgConnection, rows: &Value, start: i64) {
        for table in ["Listing", "Handle", "Seller", "Profile", "Category"] {
            let sql = format!(r#"DELETE FROM "{table}""#);
            sqlx::query(AssertSqlSafe(sql))
                .execute(&mut *admin)
                .await
                .unwrap();
        }
        for (table, rows) in rows.as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let mut row = row.as_object().unwrap().clone();
                for value in row.values_mut() {
                    if let Some(ago) = value.get("$ago").and_then(Value::as_f64) {
                        *value = json!(DbTime::from_millis(start - (ago * 1000.0) as i64));
                    }
                }
                let columns: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
                );
                let row = Value::Object(row).to_string();
                sqlx::query(AssertSqlSafe(sql))
                    .bind(row)
                    .execute(&mut *admin)
                    .await
                    .unwrap();
            }
        }
    }

    fn lines(name: &str, kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_3_FULL").ok();
        let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
        let text = full.as_deref().unwrap_or(kept);
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
    async fn database() -> (Db, PgConnection) {
        let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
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

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_quota_as_typescript() {
        let (db, mut admin) = database().await;
        let cases = lines(
            "urgent",
            include_str!("../tests/fixtures/shared-lib-3-urgent.jsonl"),
        );
        assert!(cases.len() > 9);
        for case in cases {
            let now = DbTime::now();
            seed(&mut admin, &case["seed"], now.millis()).await;
            let mut out = Vec::new();
            for l in case["seed"]["Listing"].as_array().unwrap() {
                let until = l["urgentUntil"]["$ago"].as_f64();
                let until =
                    until.and_then(|ago| DbTime::from_millis(now.millis() - (ago * 1000.0) as i64));
                let (id, seller) = (l["id"].as_str().unwrap(), l["sellerId"].as_str().unwrap());
                out.push(
                    match activate_urgent_gate(&db, id, seller, until, now)
                        .await
                        .unwrap()
                    {
                        UrgentGate::Activate { until } => {
                            format!("until {}", (until.millis() - now.millis()) / 60_000)
                        }
                        UrgentGate::AlreadyActive => "noop".to_owned(),
                        UrgentGate::Cooldown => "urgent_cooldown".to_owned(),
                        UrgentGate::Quota => "urgent_quota".to_owned(),
                    },
                );
            }
            assert_eq!(json!(out), case["out"], "{case}");
            let free = [("s1", None), ("s2", Some("")), ("s1", Some("l0"))];
            for (at, (seller, without)) in free.into_iter().enumerate() {
                let free = urgent_quota_free(&db, seller, without, now).await.unwrap();
                assert_eq!(json!(free), case["free"][at], "{case}");
            }
        }
    }
}
