//! `src/lib/classroom/budget.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! The minutes used are counted from the session rows, never from a counter: `kv_store` is empty after a crash of Postgres.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{DbError, Tx};

/// Every start, end and sweep takes `LockKey::extended(BUDGET_LOCK)` first, so that no start reads while an end gives minutes back.
/// [`budget_use`] does not take it itself.
pub const BUDGET_LOCK: &str = "eno-classroom-budget";

/// Which cap a start would break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Day,
    Month,
    Teacher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetCaps {
    pub day_minutes: i64,
    pub month_minutes: i64,
    pub teacher_month_minutes: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetUse {
    pub day_minutes: i64,
    pub month_minutes: i64,
    pub teacher_month_minutes: i64,
}

/// A live session counts all it reserved, an ended one what it used, rounded up to the minute; the teachers' own tests count too. A
/// session belongs to the day and month in Vietnam on which it started.
pub async fn budget_use(tx: &mut Tx<'_>, teacher_profile_id: &str) -> Result<BudgetUse, DbError> {
    // `startedAt` holds UTC without a zone.
    let (day, month, teacher): (i32, i32, i32) = sqlx::query_as(
        r#"WITH s AS (
             SELECT "avatarId" IN (SELECT id FROM "ClassroomAvatar" WHERE "teacherProfileId" = $1) AS mine,
                    ("startedAt" AT TIME ZONE 'UTC') AT TIME ZONE 'Asia/Ho_Chi_Minh' AS local_start,
                    CASE WHEN status = 'live' THEN "reservedMinutes" ELSE CEIL("usedSeconds" / 60.0)::int END AS minutes
             FROM "ClassroomSession"
             WHERE "startedAt" >= (now() AT TIME ZONE 'UTC') - interval '32 days'
           ), now_local AS (SELECT now() AT TIME ZONE 'Asia/Ho_Chi_Minh' AS t)
           SELECT
             COALESCE(SUM(minutes) FILTER (WHERE local_start >= date_trunc('day', (SELECT t FROM now_local))), 0)::int AS day,
             COALESCE(SUM(minutes) FILTER (WHERE local_start >= date_trunc('month', (SELECT t FROM now_local))), 0)::int AS month,
             COALESCE(SUM(minutes) FILTER (WHERE local_start >= date_trunc('month', (SELECT t FROM now_local)) AND mine), 0)::int AS teacher
           FROM s"#,
    )
    .bind(teacher_profile_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(BudgetUse {
        day_minutes: day.into(),
        month_minutes: month.into(),
        teacher_month_minutes: teacher.into(),
    })
}

/// May a session that reserves `minutes` start? The first cap it would break; reaching one exactly is allowed.
#[must_use]
pub fn budget_refusal(u: &BudgetUse, c: &BudgetCaps, minutes: i32) -> Option<Cap> {
    let minutes = i64::from(minutes);
    if u.day_minutes + minutes > c.day_minutes {
        Some(Cap::Day)
    } else if u.month_minutes + minutes > c.month_minutes {
        Some(Cap::Month)
    } else if u.teacher_month_minutes + minutes > c.teacher_month_minutes {
        Some(Cap::Teacher)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn as_the_typescript_refuses() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-1-budget.jsonl").lines() {
            let case: Vec<Value> = serde_json::from_str(line).unwrap();
            let n = |at: usize| case[at].as_i64().unwrap();
            let used = BudgetUse {
                day_minutes: n(0),
                month_minutes: n(1),
                teacher_month_minutes: n(2),
            };
            let caps = BudgetCaps {
                day_minutes: n(3),
                month_minutes: n(4),
                teacher_month_minutes: n(5),
            };
            let ours =
                budget_refusal(&used, &caps, n(6).try_into().unwrap()).map(|cap| match cap {
                    Cap::Day => "day",
                    Cap::Month => "month",
                    Cap::Teacher => "teacher",
                });
            assert_eq!(json!(ours), case[7], "{line}");
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
    }
}
