//! `src/lib/classroom/config.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! The switch of the classroom and its minutes: one row of `classroom_config`, a table that survives a crash. A missing table, a row that
//! cannot be read and a mode this build does not know all mean `off`. The mode admits teachers; a learner follows the teacher.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_trust::user_blocks::is_staff_profile;
use serde_json::Map;
use uuid::Uuid;

use crate::constants::words;

/// How long one process trusts what it read.
const CONFIG_CACHE: Duration = Duration::from_secs(30);
/// The sweep must have run within this many seconds, or nobody is admitted.
const SWEEP_FRESH_S: f64 = 900.0;

words! {
    /// `staff`: the eno team. `allowlist`: the team and the accounts in `cohort`. `all`: every teacher.
    ClassroomMode { Off = "off", Staff = "staff", Allowlist = "allowlist", All = "all" }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassroomConfig {
    pub mode: ClassroomMode,
    /// Account ids (`Profile.id`).
    pub cohort: HashSet<Uuid>,
    /// For the whole classroom, per day and per month in Vietnam, and for the class of one teacher per month.
    pub day_minutes: i64,
    pub month_minutes: i64,
    pub teacher_month_minutes: i64,
    /// Spatius agreed in writing to animated avatars for children under 13. Otherwise they get the voice alone.
    pub spatius_children_ok: bool,
    /// False only when the read failed: the sweep must not act on that.
    pub read_ok: bool,
    /// The sweep ran lately. Without it nothing ends abandoned sessions.
    pub swept_ok: bool,
}

impl ClassroomConfig {
    fn off(read_ok: bool) -> Self {
        Self {
            mode: ClassroomMode::Off,
            cohort: HashSet::new(),
            day_minutes: 0,
            month_minutes: 0,
            teacher_month_minutes: 0,
            spatius_children_ok: false,
            read_ok,
            swept_ok: false,
        }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    mode: String,
    cohort: Vec<Option<Uuid>>,
    day_minutes: i32,
    month_minutes: i32,
    teacher_month_minutes: i32,
    spatius_children_ok: bool,
    swept_ok: Option<bool>,
}

fn config_from_row(row: Option<Row>) -> ClassroomConfig {
    let known = row.and_then(|row| Some((ClassroomMode::of(&row.mode)?, row)));
    let Some((mode, row)) = known else {
        return ClassroomConfig::off(true);
    };
    ClassroomConfig {
        mode,
        cohort: row.cohort.into_iter().flatten().collect(),
        day_minutes: row.day_minutes.max(0).into(),
        month_minutes: row.month_minutes.max(0).into(),
        teacher_month_minutes: row.teacher_month_minutes.max(0).into(),
        spatius_children_ok: row.spatius_children_ok,
        read_ok: true,
        swept_ok: row.swept_ok == Some(true),
    }
}

/// When it was read, and what.
type Cached = Option<(Instant, Arc<ClassroomConfig>)>;
static CACHE: Mutex<Cached> = Mutex::new(None);

fn cache() -> std::sync::MutexGuard<'static, Cached> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The switch, at most 30 seconds old. A failed read is kept as long as a good one.
pub async fn read_classroom_config(db: &Db) -> Arc<ClassroomConfig> {
    if let Some((at, config)) = cache().as_ref()
        && at.elapsed() < CONFIG_CACHE
    {
        return Arc::clone(config);
    }
    query_classroom_config(db).await
}

/// The row as it is now, for whoever must act on it: the sweep, a session start, its token. TypeScript drops the cache and then reads,
/// with nothing in between; here another request can store its older row between the two, so this never looks into the cache.
pub async fn read_classroom_config_fresh(db: &Db) -> Arc<ClassroomConfig> {
    reset_classroom_config_cache();
    query_classroom_config(db).await
}

async fn query_classroom_config(db: &Db) -> Arc<ClassroomConfig> {
    let now = Instant::now();
    let row = sqlx::query_as(
        "SELECT mode, cohort, day_minutes, month_minutes, teacher_month_minutes, spatius_children_ok,
                swept_at > now() - make_interval(secs => $1) AS swept_ok
         FROM public.classroom_config WHERE id = 1",
    )
    .bind(SWEEP_FRESH_S)
    .fetch_optional(db)
    .await;
    let config = Arc::new(match row {
        Ok(row) => config_from_row(row),
        Err(error) => {
            let error = DbError::from(error);
            // No such table: the ordinary state of a database that has no classroom yet.
            let missing = error.sqlstate().as_deref() == Some("42P01");
            if !missing {
                let info = ErrorInfo {
                    name: None,
                    message: error.to_string(),
                    stack: None,
                };
                let op = ("op".to_owned(), "classroom.config".into());
                log_error(info, Map::from_iter([op]));
            }
            ClassroomConfig::off(missing)
        }
    });
    *cache() = Some((now, Arc::clone(&config)));
    config
}

/// After an admin's change. To read the row as it is now: [`read_classroom_config_fresh`].
pub fn reset_classroom_config_cache() {
    *cache() = None;
}

/// May this teacher run a class, by the switch alone?
pub(crate) fn mode_admits_teacher(
    config: &ClassroomConfig,
    teacher_account_id: Uuid,
    is_staff: bool,
) -> bool {
    match config.mode {
        ClassroomMode::Off => false,
        ClassroomMode::Staff => is_staff,
        ClassroomMode::Allowlist => is_staff || config.cohort.contains(&teacher_account_id),
        ClassroomMode::All => true,
    }
}

/// The switch for one teacher's account (`Profile.id`). For a learner: the account of the teacher of the seat. `fresh` reads the row again.
///
/// # Errors
/// When the account cannot be read. A switch that cannot be read is closed, not an error.
pub async fn classroom_open_for(
    cx: &Cx,
    teacher_account_id: Uuid,
    fresh: bool,
) -> Result<(bool, Arc<ClassroomConfig>), DbError> {
    let config = if fresh {
        read_classroom_config_fresh(&cx.db).await
    } else {
        read_classroom_config(&cx.db).await
    };
    if config.mode == ClassroomMode::Off || !config.swept_ok {
        return Ok((false, config));
    }
    let is_staff =
        config.mode != ClassroomMode::All && is_staff_profile(cx, teacher_account_id).await?;
    let open = mode_admits_teacher(&config, teacher_account_id, is_staff);
    Ok((open, config))
}

/// "The sweep is running": every run of its job says so.
pub async fn stamp_classroom_sweep(db: &Db) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO public.classroom_config (id, swept_at) VALUES (1, now())
         ON CONFLICT (id) DO UPDATE SET swept_at = now()",
    )
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// Has the sweep run lately? False also when the row cannot be read.
pub async fn classroom_sweep_is_fresh(db: &Db) -> bool {
    let fresh: Result<Option<Option<bool>>, _> = sqlx::query_scalar(
        "SELECT swept_at > now() - make_interval(secs => $1) AS ok FROM public.classroom_config WHERE id = 1",
    )
    .bind(SWEEP_FRESH_S)
    .fetch_optional(db)
    .await;
    matches!(fresh, Ok(Some(Some(true))))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    pub(crate) fn as_json(config: &ClassroomConfig) -> Value {
        let mut cohort: Vec<&Uuid> = config.cohort.iter().collect();
        cohort.sort();
        json!({
            "mode": config.mode,
            "cohort": cohort,
            "dayMinutes": config.day_minutes,
            "monthMinutes": config.month_minutes,
            "teacherMonthMinutes": config.teacher_month_minutes,
            "spatiusChildrenOk": config.spatius_children_ok,
            "readOk": config.read_ok,
            "sweptOk": config.swept_ok,
        })
    }

    #[test]
    fn as_the_typescript_reads_a_row() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-1-config.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let row = case["row"].as_object().map(|row| {
                let n = |name: &str| row[name].as_i64().unwrap().try_into().unwrap();
                Row {
                    mode: row["mode"].as_str().unwrap().to_owned(),
                    cohort: serde_json::from_value(row["cohort"].clone()).unwrap(),
                    day_minutes: n("day_minutes"),
                    month_minutes: n("month_minutes"),
                    teacher_month_minutes: n("teacher_month_minutes"),
                    spatius_children_ok: row["spatius_children_ok"].as_bool().unwrap(),
                    swept_ok: row["swept_ok"].as_bool(),
                }
            });
            let config = config_from_row(row);
            assert_eq!(as_json(&config), case["config"], "{line}");
            for (id, staff, admits) in
                serde_json::from_value::<Vec<(String, bool, bool)>>(case["admits"].clone()).unwrap()
            {
                // An empty id is none here, and is in no cohort there.
                if let Ok(id) = Uuid::parse_str(&id) {
                    assert_eq!(mode_admits_teacher(&config, id, staff), admits, "{line}");
                }
            }
            seen += 1;
        }
        assert!(seen > 90, "{seen}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "config_db_tests.rs"]
mod db_tests;
