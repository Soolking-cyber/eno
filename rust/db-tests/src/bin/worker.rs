//! The Rust half of the benchmark and of the two-app tests: one JSON command per line in, one JSON answer per line out.
//! `scripts/db-gate/bench/run.mjs` and `both-apps.mjs` drive it.

use std::{
    io::{BufRead, Write},
    sync::Arc,
    time::{Duration, Instant},
};

use cpu_time::ProcessTime;
use eno_db::{Db, DbConfig, DbError, LockKey, PlanCache, RoleCheck, Window, sqlx};
use eno_db_tests::cases::{Params, run};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
enum Command {
    /// One after another; the time of each.
    Run {
        case: String,
        from: usize,
        n: usize,
    },
    /// `width` at a time.
    Load {
        case: String,
        from: usize,
        n: usize,
        width: usize,
    },
    /// The result itself, for the equality check.
    Rows {
        case: String,
        k: usize,
    },
    Hold {
        key: String,
        extended: bool,
        ms: u64,
    },
    TryLock {
        key: String,
        extended: bool,
    },
    /// Reads a counter, waits a moment and writes it back plus one.
    Bump {
        id: String,
        times: u32,
        lock: bool,
    },
    Limit {
        key: String,
        limit: i32,
    },
    KvSet {
        key: String,
        value: Value,
    },
    KvGet {
        key: String,
    },
    KvIncr {
        key: String,
        by: i64,
    },
}

fn lock_key(key: String, extended: bool) -> LockKey {
    if extended {
        LockKey::extended(key)
    } else {
        LockKey::text(key)
    }
}

async fn answer(db: &Db, p: &Arc<Params>, command: Command) -> Result<Value, DbError> {
    Ok(match command {
        Command::Run { case, from, n } => {
            let mut us = Vec::with_capacity(n);
            let cpu = ProcessTime::now();
            for k in from..from + n {
                let start = Instant::now();
                let rows = run(db, p, &case, k).await?;
                us.push(start.elapsed().as_secs_f64() * 1e6);
                drop(rows);
            }
            json!({ "us": us, "cpuUs": cpu.elapsed().as_secs_f64() * 1e6 })
        }
        Command::Load {
            case,
            from,
            n,
            width,
        } => {
            use futures_util::stream::{FuturesUnordered, StreamExt};
            let cpu = ProcessTime::now();
            let wall = Instant::now();
            let mut us = Vec::with_capacity(n);
            let mut next = from;
            let mut open = FuturesUnordered::new();
            while next < from + n || !open.is_empty() {
                while open.len() < width && next < from + n {
                    let (db, p, case, k) = (db.clone(), p.clone(), case.clone(), next);
                    next += 1;
                    let start = Instant::now();
                    open.push(async move {
                        // Each request in a task of its own, as axum runs them.
                        let done =
                            tokio::spawn(async move { run(&db, &p, &case, k).await.is_ok() }).await;
                        (done.unwrap_or(false), start.elapsed())
                    });
                }
                if let Some((ok, time)) = open.next().await {
                    if !ok {
                        return Ok(json!({ "error": "a request failed" }));
                    }
                    us.push(time.as_secs_f64() * 1e6);
                }
            }
            json!({ "us": us, "cpuUs": cpu.elapsed().as_secs_f64() * 1e6, "wallUs": wall.elapsed().as_secs_f64() * 1e6 })
        }
        Command::Rows { case, k } => json!({ "rows": run(db, p, &case, k).await?.json() }),
        Command::Hold { key, extended, ms } => {
            let key = lock_key(key, extended);
            db.transaction(move |tx| {
                Box::pin(async move {
                    tx.lock(&key).await?;
                    println!("{}", json!({ "held": true }));
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    Ok::<_, DbError>(())
                })
            })
            .await?;
            json!({ "released": true })
        }
        Command::TryLock { key, extended } => {
            let key = lock_key(key, extended);
            let got = db
                .transaction(move |tx| Box::pin(async move { tx.try_lock(&key).await }))
                .await?;
            json!({ "got": got })
        }
        Command::Bump { id, times, lock } => {
            for _ in 0..times {
                let id = id.clone();
                db.transaction(move |tx| {
                    Box::pin(async move {
                        if lock {
                            tx.lock(&LockKey::text(format!("db-gate:{id}"))).await?;
                        }
                        let views =
                            sqlx::query_scalar!(r#"SELECT views FROM "Listing" WHERE id = $1"#, id)
                                .fetch_one(&mut **tx)
                                .await?;
                        tokio::time::sleep(Duration::from_millis(2)).await;
                        // updatedAt: a view is not an edit
                        sqlx::query!(
                            r#"UPDATE "Listing" SET views = $2 WHERE id = $1"#,
                            id,
                            views + 1
                        )
                        .execute(&mut **tx)
                        .await?;
                        Ok::<_, DbError>(())
                    })
                })
                .await?;
            }
            json!({ "done": times })
        }
        Command::Limit { key, limit } => {
            let r = db
                .rate_limit("db-gate", &key, limit, Window::hours(24))
                .await;
            json!({ "success": r.success, "limit": r.limit, "remaining": r.remaining, "resetSec": r.reset_sec, "windowSec": r.window_sec })
        }
        Command::KvSet { key, value } => {
            db.kv()
                .set(&key, &value, Some(Duration::from_secs(60)))
                .await?;
            json!({ "set": true })
        }
        Command::KvGet { key } => json!({ "value": db.kv().get::<Value>(&key).await? }),
        Command::KvIncr { key, by } => json!({ "value": db.kv().incr_by(&key, by, None).await? }),
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let params: Arc<Params> = Arc::new(serde_json::from_str(&std::fs::read_to_string(env(
        "ENO_GATE_PARAMS",
    ))?)?);
    let config = DbConfig::new(&env("ENO_GATE_URL"))?
        .max_connections(8)?
        .role_check(if env("ENO_GATE_ANY_ROLE") == "1" {
            RoleCheck::Off
        } else {
            RoleCheck::LeastPrivilege
        })
        .plan_cache(if env("ENO_GATE_PLAN") == "auto" {
            PlanCache::Auto
        } else {
            PlanCache::ForceCustom
        });
    let db = Db::connect(&config).await?;
    println!("{}", json!({ "ready": true }));
    for line in std::io::stdin().lock().lines() {
        let reply = match serde_json::from_str(&line?) {
            Ok(command) => match answer(&db, &params, command).await {
                Ok(value) => value,
                Err(error) => json!({ "error": error.to_string() }),
            },
            Err(error) => json!({ "error": error.to_string() }),
        };
        println!("{reply}");
        std::io::stdout().flush()?;
    }
    db.shutdown(Duration::from_secs(5)).await;
    Ok(())
}
