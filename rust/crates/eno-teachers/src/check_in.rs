//! `src/lib/teachers/check-in.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! The teachers' weekly check-in. Asking writes one bell row, never a push. A "yes" is recorded and nothing else moves: no status,
//! no `postedAt`. One bell a week also under a double run: the selection is made again under the teacher's lock, the one every save of
//! a profile takes, and the row is written in the same transaction.

use eno_base::teachers_constants::{HOME_HIDDEN_TEACHER_LISTING_IDS, TEACHER_LISTING_TYPE};
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::LockKey;
use eno_db::cuid;
use eno_db::sqlx;
use eno_session::admin::Own;
use js_compat::date::to_iso_string;
use serde::Serialize;
use serde::Serializer;
use serde::ser::SerializeStruct;
use uuid::Uuid;

use crate::check_in_copy::{
    CHECK_IN_EVERY_DAYS, CHECK_IN_TITLE, CHECK_IN_TYPE, CHECK_IN_URL, CheckInOffer, check_in_body,
};

/// Bells a run; the others wait for the next day, oldest profiles first.
pub const CHECK_IN_MAX_PER_RUN: i64 = 300;

const HOUR_MS: i64 = 3_600_000;

/// What the page shows. No contact data, nothing private.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckInView {
    pub teacher: bool,
    /// Schools can find it: the profile is live and its listing active and verified.
    pub live: bool,
    /// The teacher's own switch is off.
    pub hidden: bool,
    pub job_types: Vec<String>,
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    /// The last "yes".
    pub confirmed_at: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CronCount {
    pub notified: u32,
    /// Always 0: this job never pushes.
    pub pushed: u32,
}

/// A week ago less 12 hours. The bell and the "yes" are written a little after the run's `now`, so seven days to the millisecond
/// would skip a teacher at the same hour next week.
fn week_ago(now: DbTime) -> DbTime {
    let since = now.millis() - CHECK_IN_EVERY_DAYS * 24 * HOUR_MS + 12 * HOUR_MS;
    DbTime::from_millis(since).unwrap_or(now)
}

fn iso(time: DbTime) -> Option<String> {
    // Whole milliseconds, far below the 53 bits of a double.
    #[allow(clippy::cast_precision_loss)]
    to_iso_string(time.millis() as f64)
}

/// `checkInDue`: who is due this week, with $1 = a week ago, $2 = the listing type, $3 = the ids never asked, $4 = the bell's type.
macro_rules! due {
    ($select:literal, $rest:literal) => {
        concat!(
            $select,
            r#" FROM public."TeacherProfile" tp
                JOIN public."Listing" l ON l.id = tp."listingId"
                JOIN public."Profile" p ON p.id = tp."profileId"
               WHERE tp.status = 'live' AND tp."createdAt" < $1
                 AND l.status = 'active' AND l.verified AND l."listingType" = $2 AND l.id <> ALL($3)
                 AND (l."availabilityConfirmedAt" IS NULL OR l."availabilityConfirmedAt" < $1)
                 AND p."dailyReminderOptIn"
                 AND NOT EXISTS (SELECT 1 FROM public."Notification" n
                                  WHERE n."recipientId" = p.id AND n.type = $4 AND n."createdAt" > $1) "#,
            $rest
        )
    };
}

/// Asks every due teacher, one after the other. A failed one is logged and left out; it is due again tomorrow.
pub async fn send_teacher_check_ins(db: &Db, now: DbTime) -> Result<CronCount, DbError> {
    let due: Vec<Uuid> = sqlx::query_scalar(due!(
        r#"SELECT tp."profileId""#,
        r#"ORDER BY tp."createdAt", tp.id LIMIT $5"#
    ))
    .bind(week_ago(now))
    .bind(TEACHER_LISTING_TYPE)
    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
    .bind(CHECK_IN_TYPE)
    .bind(CHECK_IN_MAX_PER_RUN)
    .fetch_all(db)
    .await?;
    let mut count = CronCount::default();
    for profile in due {
        if db.is_stopping() {
            break;
        }
        match claim_and_ask(db, profile, now).await {
            Ok(asked) => count.notified += u32::from(asked),
            Err(error) => {
                tracing::error!(%profile, %error, "[cron] teacher check-in failed for");
            }
        }
    }
    Ok(count)
}

/// `true` only when it asked.
pub async fn claim_and_ask(db: &Db, profile_id: Uuid, now: DbTime) -> Result<bool, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("teacher:{profile_id}")))
                .await?;
            let offer: Option<(Vec<String>, bool)> = sqlx::query_as(due!(
                r#"SELECT coalesce(tp."jobTypes", '{}'), tp."coverOpen""#,
                r#"AND tp."profileId" = $5"#
            ))
            .bind(week_ago(now))
            .bind(TEACHER_LISTING_TYPE)
            .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
            .bind(CHECK_IN_TYPE)
            .bind(profile_id)
            .fetch_optional(&mut **tx)
            .await?;
            let Some((job_types, cover_open)) = offer else {
                return Ok(false);
            };
            let body = check_in_body(&CheckInOffer {
                job_types: &job_types,
                cover_open,
            });
            sqlx::query(
                r#"INSERT INTO public."Notification" (id, "recipientId", type, title, body, url, read, "createdAt")
                   VALUES ($1, $2, $3, $4, $5, $6, false, $7)"#,
            )
            .bind(cuid())
            .bind(profile_id)
            .bind(CHECK_IN_TYPE)
            .bind(CHECK_IN_TITLE)
            .bind(body)
            .bind(CHECK_IN_URL)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            Ok(true)
        })
    })
    .await
}

#[derive(sqlx::FromRow)]
struct ViewRow {
    status: String,
    job_types: Vec<String>,
    cover_open: bool,
    cover_slots: Vec<String>,
    listed: bool,
    confirmed_at: Option<DbTime>,
}

/// Somebody without a teacher profile gets the empty view.
pub async fn check_in_view(db: &Db, me: Own) -> Result<CheckInView, DbError> {
    let row: Option<ViewRow> = sqlx::query_as(
        "SELECT status, job_types, cover_open, cover_slots, listed, confirmed_at FROM public.own_check_in($1, $2)",
    )
    .bind(me.id)
    .bind(me.session)
    .fetch_optional(db)
    .await?;
    Ok(row.map_or_else(CheckInView::default, |tp| CheckInView {
        teacher: true,
        live: tp.status == "live" && tp.listed,
        hidden: tp.status == "hidden",
        job_types: tp.job_types,
        cover_open: tp.cover_open,
        // Cover switched off keeps its periods in the row; they are not shown.
        cover_slots: if tp.cover_open {
            tp.cover_slots
        } else {
            Vec::new()
        },
        confirmed_at: tp.confirmed_at.and_then(iso),
    }))
}

/// The answer to a "yes": `{ ok: true, confirmedAt, cover }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    pub confirmed_at: String,
    pub cover: bool,
}

impl Serialize for Confirmed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut answer = serializer.serialize_struct("Confirmed", 3)?;
        answer.serialize_field("ok", &true)?;
        answer.serialize_field("confirmedAt", &self.confirmed_at)?;
        answer.serialize_field("cover", &self.cover)?;
        answer.end()
    }
}

/// `Missing` is a 404 of the route, `NotLive` a 409.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckInError {
    Missing,
    NotLive,
}

impl CheckInError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "teacher_profile_missing",
            Self::NotLive => "teacher_profile_not_live",
        }
    }
}

/// "Yes, I'm still available": stamps the listing and, while cover is on, the free periods, now. Only on a live profile; this is never a
/// way back for a hidden or held one.
pub async fn confirm_teacher_check_in(
    db: &Db,
    me: Own,
) -> Result<Result<Confirmed, CheckInError>, DbError> {
    let own = db.clone();
    let done = db.run_to_end(async move {
        sqlx::query_as("SELECT outcome, confirmed_at, cover FROM public.own_check_in_yes($1, $2)")
            .bind(me.id)
            .bind(me.session)
            .fetch_one(own.one_write())
            .await
            .map_err(DbError::from)
    });
    let (outcome, at, cover): (String, DbTime, Option<bool>) = done.await?;
    Ok(match outcome.as_str() {
        "ok" => Ok(Confirmed {
            confirmed_at: iso(at).unwrap_or_default(),
            cover: cover == Some(true),
        }),
        "missing" => Err(CheckInError::Missing),
        _ => Err(CheckInError::NotLive),
    })
}

#[cfg(test)]
#[path = "check_in_tests.rs"]
mod tests;
