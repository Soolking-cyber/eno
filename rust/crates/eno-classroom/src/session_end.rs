//! `src/lib/classroom/session-end.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.
//!
//! The end of a session: the learner tapped End, or the page's clock ran out. It ends once, and its report is built after the answer.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::StatusCode;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, TxOptions};
use eno_guard::{ApiError, code};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use crate::budget::BUDGET_LOCK;
use crate::feedback::{BuildOutcome, SETTLE_MS, build_feedback};

/// How long the last score of a session may take to arrive.
const SETTLE: Duration = Duration::from_millis(SETTLE_MS.unsigned_abs());
/// Between two looks at it.
const AGAIN: Duration = Duration::from_secs(4);
/// The wait and one report, whose own lock is good for three minutes. What is cut off here the sweep builds.
const REPORT: Duration = Duration::from_secs(340);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndBy {
    Learner,
    Time,
}

impl EndBy {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Learner => "learner",
            Self::Time => "time",
        }
    }
}

/// The lock a turn of this session is reserved under.
pub(crate) fn session_lock(session_id: &str) -> LockKey {
    LockKey::extended(format!("eno-classroom-session:{session_id}"))
}

/// Did this call end it? False when it was over already. A visitor who leaves stops neither the end nor the report.
///
/// # Errors
/// `session_not_found` when it is nobody's or somebody else's, or the database.
pub async fn end_session(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    by: EndBy,
) -> Result<bool, ApiError> {
    let (cx, id) = (app.clone(), session_id.to_owned());
    let work = async move {
        let ended = end(&cx.db, &id, account_id, by).await?;
        if ended {
            let db = cx.db.clone();
            db.spawn_tracked("classroom.feedback.after", REPORT, async move {
                report(&cx.db, || build_feedback(&cx, &id, DbTime::now())).await;
            });
        }
        Ok(ended)
    };
    let ended: Result<bool, End> = app.db.run_to_end(work).await;
    Ok(ended?)
}

/// Why nothing was ended.
pub(crate) enum End {
    NotFound,
    Db(DbError),
}

impl From<End> for ApiError {
    fn from(end: End) -> Self {
        match end {
            End::NotFound => Self::new(code!("session_not_found"), StatusCode::NOT_FOUND),
            End::Db(error) => Error::from(error).into(),
        }
    }
}

impl From<DbError> for End {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for End {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

pub(crate) async fn end(
    db: &Db,
    session_id: &str,
    account_id: Uuid,
    by: EndBy,
) -> Result<bool, End> {
    if session_id.contains('\0') {
        return Err(End::NotFound);
    }
    let owners: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT s."testerId", l."ownerId"
           FROM "ClassroomSession" s LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
           WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    let me = Some(account_id);
    if !owners.is_some_and(|(tester, owner)| tester == me || owner == me) {
        return Err(End::NotFound);
    }
    // A sweep that ends many may hold the budget lock a moment.
    let options = TxOptions {
        wait: Duration::from_secs(10),
        ..TxOptions::limit(Duration::from_secs(20))
    };
    let id = session_id.to_owned();
    let ended: Result<u64, DbError> = db
        .transaction_with(options, move |tx| {
            Box::pin(async move {
                // ⛔ The budget, then the session: a turn takes the session's alone. A turn is either reserved before this end, and the
                // report waits for it, or sees the session ended.
                tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
                tx.lock(&session_lock(&id)).await?;
                let done = sqlx::query(
                    r#"UPDATE "ClassroomSession"
                          SET status = 'ended', "endedAt" = (now() AT TIME ZONE 'UTC'), "endReason" = $2,
                              "usedSeconds" = LEAST(GREATEST(0, EXTRACT(EPOCH FROM (LEAST((now() AT TIME ZONE 'UTC'), "endsAt") - "startedAt"))::int), "reservedMinutes" * 60),
                              "updatedAt" = (now() AT TIME ZONE 'UTC')
                        WHERE id = $1 AND status = 'live'"#,
                )
                .bind(&id)
                .bind(by.as_str())
                .execute(&mut **tx)
                .await?;
                Ok(done.rows_affected())
            })
        })
        .await;
    Ok(ended? > 0)
}

/// Builds the report, again and again while a score is still on its way. Whatever else comes out ends it: the sweep tries once more.
async fn report<F>(db: &Db, build: impl Fn() -> F)
where
    F: Future<Output = Result<BuildOutcome, DbError>>,
{
    let start = Instant::now();
    loop {
        match build().await {
            Ok(BuildOutcome::Waiting) if start.elapsed() <= SETTLE => {}
            Ok(_) => return,
            Err(error) => {
                tracing::error!(%error, op = "classroom.feedback.after");
                return;
            }
        }
        tokio::select! {
            () = sleep(AGAIN) => {}
            () = db.stopping() => return,
        }
    }
}

#[cfg(test)]
#[path = "session_end_tests.rs"]
mod tests;
