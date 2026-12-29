//! `src/lib/classroom/tutors.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.
//!
//! A teacher's tutors: a tutor is a `ClassroomAvatar` row. A teacher keeps up to `LIMITS.tutors_per_teacher` at once and every seat names its
//! own. One lock per teacher for everything that counts or moves seats and tutors. A tutor is archived, never deleted: its seats cascade on
//! delete, and its sessions and reports keep naming it.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::http::StatusCode;
use eno_core::cx::Error;
use eno_db::{Db, DbError, DbTime, LockKey, cuid};
use eno_guard::{ApiError, code};
use js_compat::text::{self, utf16_len, utf16_truncate};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgExecutor;
use sqlx::types::Json;

use crate::avatar::{AvatarInput, AvatarRow, avatar_data};
use crate::budget::BUDGET_LOCK;
use crate::constants::LIMITS;
use crate::persona::{Traits, default_traits};
use crate::voices::{default_voice, voice_by_id, voice_for};

/// `AVATAR_SELECT`
macro_rules! avatar_columns {
    () => {
        r#"id, name, "bestFor", "backgroundId", "ownVoiceId", persona, greeting, traits, voice, look, "libraryAvatarId", "customStatus", "photoConsentAt", "createdAt", "updatedAt""#
    };
}

/// A whole row.
macro_rules! tutor_select {
    ($rest:literal) => {
        concat!(
            r#"SELECT id, "teacherProfileId", name, persona, traits, greeting, voice, look, "libraryAvatarId", "customStatus", "spatiusAvatarId", "photoConsentVersion", "photoConsentAt", "photoWithdrawnAt", "createdAt", "updatedAt", "bestFor", "archivedAt", "backgroundId", "ownVoiceId" FROM "ClassroomAvatar" "#,
            $rest
        )
    };
}

/// A `ClassroomAvatar` as it is stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Tutor {
    pub id: String,
    pub teacher_profile_id: String,
    pub name: String,
    pub persona: String,
    pub traits: Value,
    pub greeting: String,
    pub voice: String,
    pub look: String,
    pub library_avatar_id: Option<String>,
    pub custom_status: String,
    pub spatius_avatar_id: Option<String>,
    pub photo_consent_version: Option<String>,
    pub photo_consent_at: Option<DbTime>,
    pub photo_withdrawn_at: Option<DbTime>,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub best_for: String,
    pub archived_at: Option<DbTime>,
    pub background_id: Option<String>,
    pub own_voice_id: Option<String>,
}

/// A tutor on the teacher's list.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ListedTutor {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub avatar: AvatarRow,
    /// Its seats that are not removed.
    pub students: i64,
}

/// What a new tutor starts from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TutorDefaults {
    pub name: String,
    pub voice: &'static str,
    pub traits: Traits,
}

#[must_use]
pub fn teacher_lock(tp: &str) -> String {
    format!("eno-classroom-teacher:{tp}")
}

/// Why a transaction did not go through.
enum Fail {
    Db(DbError),
    Refused(ApiError),
}

impl From<DbError> for Fail {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Fail {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<Fail> for ApiError {
    fn from(fail: Fail) -> Self {
        match fail {
            Fail::Db(error) => db_fault(error),
            Fail::Refused(refusal) => refusal,
        }
    }
}

fn db_fault(error: DbError) -> ApiError {
    ApiError::from(Error::from(error))
}

const fn not_found() -> ApiError {
    ApiError::new(code!("tutor_not_found"), StatusCode::NOT_FOUND)
}

/// One of the teacher's own uploaded rooms that is still `ok`; the picture's bytes are not read.
pub async fn background_of_teacher(
    db: impl PgExecutor<'_>,
    background_id: &str,
    teacher_profile_id: &str,
) -> Result<Option<String>, DbError> {
    let id = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomBackground" WHERE id = $1 AND "teacherProfileId" = $2 AND status = 'ok' LIMIT 1"#,
    )
    .bind(background_id)
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await?;
    Ok(id)
}

/// The teacher's tutors, oldest first, each with how many students it has.
pub async fn list_tutors(
    db: impl PgExecutor<'_>,
    teacher_profile_id: &str,
) -> Result<Vec<ListedTutor>, DbError> {
    let tutors = sqlx::query_as(concat!(
        "SELECT ",
        avatar_columns!(),
        r#", (SELECT count(*) FROM "ClassroomEnrollment" e WHERE e."avatarId" = a.id AND e.status <> 'removed') AS students FROM "ClassroomAvatar" a WHERE a."teacherProfileId" = $1 AND a."archivedAt" IS NULL ORDER BY a."createdAt", a.id"#
    ))
    .bind(teacher_profile_id)
    .fetch_all(db)
    .await?;
    Ok(tutors)
}

/// One of the teacher's own tutors that is not archived. An id that is no text of 1 to 64 units is not asked for.
pub async fn tutor_of_teacher(
    db: impl PgExecutor<'_>,
    tutor_id: &Value,
    teacher_profile_id: &str,
) -> Result<Option<Tutor>, DbError> {
    let Some(id) = tutor_id
        .as_str()
        .filter(|id| !id.is_empty() && utf16_len(id) <= 64)
    else {
        return Ok(None);
    };
    let tutor = sqlx::query_as(tutor_select!(
        r#"WHERE id = $1 AND "teacherProfileId" = $2 AND "archivedAt" IS NULL LIMIT 1"#
    ))
    .bind(id)
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await?;
    Ok(tutor)
}

/// The teacher's oldest tutor that is not archived: a new seat's tutor and a try's when none is named.
pub async fn default_tutor(
    db: impl PgExecutor<'_>,
    teacher_profile_id: &str,
) -> Result<Option<Tutor>, DbError> {
    let tutor = sqlx::query_as(tutor_select!(
        r#"WHERE "teacherProfileId" = $1 AND "archivedAt" IS NULL ORDER BY "createdAt", id LIMIT 1"#
    ))
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await?;
    Ok(tutor)
}

/// The teacher's tutor that holds their own face (a likeness requested or ready), archived or not.
pub async fn likeness_tutor(
    db: impl PgExecutor<'_>,
    teacher_profile_id: &str,
) -> Result<Option<Tutor>, DbError> {
    let tutor = sqlx::query_as(tutor_select!(
        r#"WHERE "teacherProfileId" = $1 AND "customStatus" IN ('requested', 'ready') ORDER BY "createdAt", id LIMIT 1"#
    ))
    .bind(teacher_profile_id)
    .fetch_optional(db)
    .await?;
    Ok(tutor)
}

/// Makes a tutor, under the teacher's lock.
///
/// # Errors
/// `tutor_limit`, or the database.
pub async fn create_tutor(
    db: &Db,
    teacher_profile_id: &str,
    v: &AvatarInput,
) -> Result<AvatarRow, ApiError> {
    let tp = teacher_profile_id.to_owned();
    let v = v.clone();
    let made: Result<AvatarRow, Fail> = db
        .transaction(move |tx| {
            Box::pin(async move {
                tx.lock(&LockKey::extended(teacher_lock(&tp))).await?;
                let n: i64 = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "ClassroomAvatar" WHERE "teacherProfileId" = $1 AND "archivedAt" IS NULL"#,
                )
                .bind(&tp)
                .fetch_one(&mut **tx)
                .await?;
                if n >= LIMITS.tutors_per_teacher {
                    let refusal = ApiError::new(code!("tutor_limit"), StatusCode::CONFLICT);
                    return Err(Fail::Refused(refusal));
                }
                let data = avatar_data(&v);
                let now = DbTime::now();
                let row = sqlx::query_as(concat!(
                    r#"INSERT INTO "ClassroomAvatar" (id, "teacherProfileId", name, "bestFor", "backgroundId", "ownVoiceId", persona, greeting, traits, voice, look, "libraryAvatarId", "customStatus", "createdAt", "updatedAt") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'none', $13, $13) RETURNING "#,
                    avatar_columns!()
                ))
                .bind(cuid())
                .bind(&tp)
                .bind(data.name)
                .bind(data.best_for)
                .bind(data.background_id.flatten())
                .bind(data.own_voice_id.flatten())
                .bind(data.persona)
                .bind(data.greeting)
                .bind(Json(data.traits))
                .bind(data.voice)
                .bind(data.look)
                .bind(data.library_avatar_id)
                .bind(now)
                .fetch_one(&mut **tx)
                .await?;
                Ok(row)
            })
        })
        .await;
    Ok(made?)
}

/// Saves a tutor, only while it is still the teacher's and not archived.
///
/// # Errors
/// `tutor_not_found`, or the database.
pub async fn update_tutor(
    db: &Db,
    teacher_profile_id: &str,
    tutor_id: &str,
    v: &AvatarInput,
) -> Result<AvatarRow, ApiError> {
    let tp = teacher_profile_id.to_owned();
    let id = tutor_id.to_owned();
    let v = v.clone();
    let own = db.clone();
    // The write is finished even when the caller leaves.
    let saved: Result<AvatarRow, Fail> = db
        .run_to_end(async move {
            let data = avatar_data(&v);
            let done = sqlx::query(
                r#"UPDATE "ClassroomAvatar" SET name = $1, "bestFor" = $2, "backgroundId" = CASE WHEN $3 THEN $4 ELSE "backgroundId" END, "ownVoiceId" = CASE WHEN $5 THEN $6 ELSE "ownVoiceId" END, persona = $7, greeting = $8, traits = $9, voice = $10, look = $11, "libraryAvatarId" = $12, "updatedAt" = $13 WHERE id = $14 AND "teacherProfileId" = $15 AND "archivedAt" IS NULL"#,
            )
            .bind(data.name)
            .bind(data.best_for)
            .bind(data.background_id.is_some())
            .bind(data.background_id.flatten())
            .bind(data.own_voice_id.is_some())
            .bind(data.own_voice_id.flatten())
            .bind(data.persona)
            .bind(data.greeting)
            .bind(Json(data.traits))
            .bind(data.voice)
            .bind(data.look)
            .bind(data.library_avatar_id)
            .bind(DbTime::now())
            .bind(&id)
            .bind(&tp)
            .execute(own.one_write())
            .await?;
            if done.rows_affected() == 0 {
                return Err(Fail::Refused(not_found()));
            }
            let row = sqlx::query_as(concat!(
                "SELECT ",
                avatar_columns!(),
                r#" FROM "ClassroomAvatar" WHERE id = $1"#
            ))
            .bind(&id)
            .fetch_one(&own)
            .await?;
            Ok(row)
        })
        .await;
    Ok(saved?)
}

/// Archives a tutor. Refused while a seat that is not removed still names it, while it holds the teacher's own face, and while a try of it
/// runs.
///
/// # Errors
/// `tutor_not_found`, `tutor_has_likeness`, `tutor_has_students`, `session_live`, or the database.
pub async fn archive_tutor(
    db: &Db,
    teacher_profile_id: &str,
    tutor_id: &str,
) -> Result<(), ApiError> {
    let tp = teacher_profile_id.to_owned();
    let id = tutor_id.to_owned();
    let done: Result<(), Fail> = db
        .transaction(move |tx| {
            Box::pin(async move {
                let refused = |code| Err(Fail::Refused(ApiError::new(code, StatusCode::CONFLICT)));
                tx.lock(&LockKey::extended(teacher_lock(&tp))).await?;
                let tutor: Option<(String, String)> = sqlx::query_as(
                    r#"SELECT id, "customStatus" FROM "ClassroomAvatar" WHERE id = $1 AND "teacherProfileId" = $2 AND "archivedAt" IS NULL LIMIT 1"#,
                )
                .bind(&id)
                .bind(&tp)
                .fetch_optional(&mut **tx)
                .await?;
                let Some((id, custom_status)) = tutor else {
                    return Err(Fail::Refused(not_found()));
                };
                if matches!(custom_status.as_str(), "requested" | "ready") {
                    return refused(code!("tutor_has_likeness"));
                }
                let seats: i64 = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "ClassroomEnrollment" WHERE "avatarId" = $1 AND status <> 'removed'"#,
                )
                .bind(&id)
                .fetch_one(&mut **tx)
                .await?;
                if seats > 0 {
                    return refused(code!("tutor_has_students"));
                }
                // Every new try takes the budget lock before it is made: none is made on a tutor archived meanwhile.
                tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
                let live: i64 = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "ClassroomSession" WHERE "avatarId" = $1 AND status = 'live' AND "endsAt" >= $2"#,
                )
                .bind(&id)
                .bind(DbTime::now())
                .fetch_one(&mut **tx)
                .await?;
                if live > 0 {
                    return refused(code!("session_live"));
                }
                sqlx::query(r#"UPDATE "ClassroomAvatar" SET "archivedAt" = $1, "updatedAt" = $1 WHERE id = $2"#)
                    .bind(DbTime::now())
                    .bind(&id)
                    .execute(&mut **tx)
                    .await?;
                Ok(())
            })
        })
        .await;
    Ok(done?)
}

/// A voice saved before eno's own voices is on no list now: the wizard shows the voice the lessons speak with.
pub fn with_listed_voice(voice: &mut String, nationality: &str) {
    if voice_by_id(voice).is_none() {
        let listed = voice_for(voice).unwrap_or_else(|| default_voice(Some(nationality)));
        listed.id.clone_into(voice);
    }
}

/// The teacher's first name, the voice of their own accent, the default character.
#[must_use]
pub fn tutor_defaults(full_name: &str, nationality: &str) -> TutorDefaults {
    let first = text::trim(full_name).split(text::is_space).next();
    TutorDefaults {
        name: utf16_truncate(first.unwrap_or_default(), 40),
        voice: default_voice(Some(nationality)).id,
        traits: default_traits(),
    }
}

#[cfg(test)]
#[path = "tutors_tests.rs"]
mod tests;
