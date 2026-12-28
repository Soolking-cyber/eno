//! `src/lib/teachers/notify.ts`; unit `shared:lib/teachers#5`, note `shared-lib_teachers-5.md`.
//!
//! Somebody wrote to a teacher: the one chat message that rings the bell and the web push. It rings for a new thread and for one that was
//! quiet for six hours, at most 20 times a day for one teacher. ⛔ No name in the text: a sender chooses the own name, and a push shows on
//! a lock screen.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::teachers_alert_copy::{Bi, TEACHER_MESSAGE_BODY, TEACHER_MESSAGE_TITLE, composite};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, Window, cuid, sqlx};
#[cfg(not(test))]
use eno_trust::push::send_push_to_profile;
use eno_trust::push::{PushDelivery, PushInput, PushText};
use uuid::Uuid;

// A test's push stays on the computer.
#[cfg(test)]
use tests::stand_in::send_push_to_profile;

const QUIET_HOURS: i32 = 6;
/// From every writer together.
const RINGS_A_DAY: i32 = 20;

/// The thread's message before this one is at least six hours old, or there was none.
#[must_use]
pub fn is_quiet_gap(previous: Option<DbTime>, now: DbTime) -> bool {
    previous.is_none_or(|at| now.millis() - at.millis() >= i64::from(QUIET_HOURS) * 3_600_000)
}

/// Rings, or does not. A failure is logged and swallowed: it must never fail the message that caused it. The callers run it after their
/// answer, with `Db::spawn_tracked`.
pub async fn notify_teacher_of_message(
    ctx: &Cx,
    teacher: Uuid,
    conversation: &str,
    listing: Option<&str>,
) {
    if let Err(error) = ring(ctx, teacher, conversation, listing).await {
        tracing::error!(%error, "[teachers] notify");
    }
}

async fn ring(
    ctx: &Cx,
    teacher: Uuid,
    conversation: &str,
    listing: Option<&str>,
) -> Result<(), DbError> {
    let db = &ctx.db;
    // Read now: the teacher may have hidden the profile since the message was sent.
    let status: Option<String> =
        sqlx::query_scalar(r#"SELECT status FROM public."TeacherProfile" WHERE "profileId" = $1"#)
            .bind(teacher)
            .fetch_optional(db)
            .await?;
    if status.as_deref() != Some("live") {
        return Ok(());
    }
    // Two messages that both saw a quiet thread must not ring twice: the counter decides.
    let pair = format!("{teacher}:{conversation}");
    let gap = Window::hours(QUIET_HOURS);
    if !db
        .rate_limit("teacher-notify-pair", &pair, 1, gap)
        .await
        .success
    {
        return Ok(());
    }
    let key = teacher.to_string();
    let day = Window::days(1);
    if !db
        .rate_limit("teacher-notify", &key, RINGS_A_DAY, day)
        .await
        .success
    {
        return Ok(());
    }
    let (title, body) = (TEACHER_MESSAGE_TITLE, TEACHER_MESSAGE_BODY);
    sqlx::query(
        r#"INSERT INTO public."Notification" (id, "recipientId", type, title, body, "conversationId", "listingId", read, "createdAt")
           VALUES ($1, $2, 'teacher_message', $3, $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(teacher)
    .bind(composite(title.vi, title.en))
    .bind(composite(body.vi, body.en))
    .bind(conversation)
    .bind(listing)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    let pair = |text: Bi| PushText::Pair {
        vi: text.vi.to_owned(),
        en: text.en.to_owned(),
    };
    let push = PushInput {
        title: pair(title),
        body: Some(pair(body)),
        url: Some(format!("/messages/{conversation}")),
        tag: Some(format!("convo-{conversation}")),
        badge: None,
        silent: None,
        ring: None,
    };
    send_push_to_profile(ctx, teacher, push, &PushDelivery::default()).await?;
    Ok(())
}

#[cfg(test)]
#[path = "notify_tests.rs"]
pub(crate) mod tests;
