//! `src/lib/teachers/draft.ts` and what it and `src/lib/auth/carry.ts` need of `src/components/teachers/teacher-form-rules.ts`; unit
//! `shared:lib/teachers#2`, note `shared-lib_teachers-2.md`.
//!
//! A teacher's unfinished profile, one private row an account. ⛔ It never holds a consent, an upload, the cover switch or the phone: each
//! is asked again where it is given. It does hold which job-match switches the teacher switched off.
//!
//! A save names the revision and the generation it builds on, so the later of two devices is refused, and a draft that was deleted and
//! made again is never taken for the old one. Saves and deletes take the lock of the publish, which deletes the draft.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::log::{ErrorInfo, log_error};
use eno_db::{Db, DbError, DbTime, LockKey};
use js_compat::{base64, json as js_json};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::profile::{
    DRAFT_STEPS, EMPTY_TEACHER, Errors, TEACHER_STEP_FIELDS, TEACHER_STEPS, TeacherInput,
    TeacherStep, normalize_for_save, normalize_teacher_input, teacher_steps,
    validate_teacher_input,
};

/// After the last change; `/privacy` says so.
pub const TEACHER_DRAFT_RETENTION_DAYS: i64 = 90;
/// No teacher meets it: every field has a limit of its own, and all of them full are about 18 KB.
pub const TEACHER_DRAFT_MAX_BYTES: usize = 65_536;

const DAY_MS: i64 = 86_400_000;

/// A job-match switch the teacher switched off. They start on, so only a refusal is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OptInRefusal {
    MatchEmail,
    StaffCall,
}

/// `draftDataOf`: what is kept of a body, and applied again on every read.
fn draft_data_of(raw: &Value) -> TeacherInput {
    TeacherInput {
        photo_url: None,
        video_url: None,
        cover_open: false,
        cover_consent: false,
        match_email_opt_in: false,
        staff_contact_opt_in: false,
        phone: String::new(),
        ..normalize_teacher_input(raw)
    }
}

/// `draftRefusalsOf`: each known switch once, in the order they came.
fn draft_refusals_of(raw: &Value) -> Vec<OptInRefusal> {
    let mut out = Vec::new();
    let named = raw.get("optInsOff").and_then(Value::as_array);
    for name in named.into_iter().flatten() {
        let refusal = match name.as_str() {
            Some("matchEmail") => OptInRefusal::MatchEmail,
            Some("staffCall") => OptInRefusal::StaffCall,
            _ => continue,
        };
        if !out.contains(&refusal) {
            out.push(refusal);
        }
    }
    out
}

fn step_name(step: TeacherStep) -> &'static str {
    match step {
        TeacherStep::Plans => "plans",
        TeacherStep::Where => "where",
        TeacherStep::Teaching => "teaching",
        TeacherStep::About => "about",
        TeacherStep::Cover => "cover",
        TeacherStep::Finish => "finish",
    }
}

fn step_or_first(name: Option<&str>) -> TeacherStep {
    let known = TEACHER_STEPS
        .into_iter()
        .find(|step| name == Some(step_name(*step)));
    known.unwrap_or(TeacherStep::Plans)
}

/// A stored draft.
#[derive(Clone, Debug, PartialEq)]
pub struct TeacherDraft {
    pub t: TeacherInput,
    pub opt_ins_off: Vec<OptInRefusal>,
    /// Where the form opens again.
    pub step: TeacherStep,
    pub rev: i32,
    pub r#gen: Uuid,
    pub updated_at: DbTime,
}

/// The stored JSON, which this file wrote itself.
fn stored(data: &str) -> Value {
    js_json::parse(data).unwrap_or_default()
}

pub async fn read_teacher_draft(db: &Db, profile: Uuid) -> Result<Option<TeacherDraft>, DbError> {
    let row: Option<(String, String, i32, Uuid, DbTime)> = sqlx::query_as(
        r#"SELECT data::text, step, rev, gen, "updatedAt" FROM "TeacherDraft" WHERE "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(data, step, rev, r#gen, updated_at)| {
        let data = stored(&data);
        TeacherDraft {
            t: draft_data_of(&data),
            opt_ins_off: draft_refusals_of(&data),
            step: step_or_first(Some(&step)),
            rev,
            r#gen,
            updated_at,
        }
    }))
}

/// A generation as a client sends it back: a UUID with its hyphens, in any case.
#[must_use]
pub fn parse_draft_gen(value: &str) -> Option<Uuid> {
    // Of this length it is the only form the parser knows.
    if value.len() == 36 {
        Uuid::parse_str(value).ok()
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedDraft {
    pub rev: i32,
    pub r#gen: Uuid,
    pub updated_at: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftRefusal {
    /// Another tab or device saved in between.
    Stale,
    /// The draft it builds on is deleted: a late save never brings it back.
    Gone,
    TeacherExists,
    TooLarge,
    BadRequest,
}

/// What a body asks to be written.
struct Save {
    /// 0 for the first save.
    base: i32,
    /// Always there above 0. The first save may propose one.
    r#gen: Option<Uuid>,
    /// JSON.
    data: String,
    step: TeacherStep,
}

/// `Number.isInteger(rev) && rev >= 0 && rev < 2 ** 31 - 1`
fn revision(value: &Value) -> Option<i32> {
    let rev = value.as_f64()?;
    let valid = rev.fract() == 0.0 && (0.0..f64::from(i32::MAX)).contains(&rev);
    #[allow(clippy::cast_possible_truncation)]
    let whole = rev as i32;
    valid.then_some(whole)
}

fn read_save(body: &Value) -> Result<Save, DraftRefusal> {
    let bad = DraftRefusal::BadRequest;
    let base = body.get("rev").and_then(revision).ok_or(bad)?;
    let r#gen = body
        .get("gen")
        .and_then(Value::as_str)
        .and_then(parse_draft_gen);
    let answers = body.get("t").filter(|t| t.is_object() || t.is_array());
    let answers = answers.ok_or(bad)?;
    if base > 0 && r#gen.is_none() {
        return Err(bad);
    }
    let t = draft_data_of(answers);
    // Nothing answered is nothing to keep.
    if t == EMPTY_TEACHER {
        return Err(bad);
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Stored {
        #[serde(flatten)]
        t: TeacherInput,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        opt_ins_off: Vec<OptInRefusal>,
    }
    let opt_ins_off = draft_refusals_of(body);
    let data = js_json::stringify(&Stored { t, opt_ins_off }).map_err(|_| bad)?;
    if data.len() > TEACHER_DRAFT_MAX_BYTES {
        return Err(DraftRefusal::TooLarge);
    }
    Ok(Save {
        base,
        r#gen,
        data,
        step: step_or_first(body.get("step").and_then(Value::as_str)),
    })
}

/// `body` is the request's: `{ t, step, rev, gen, optInsOff }`.
pub async fn save_teacher_draft(
    db: &Db,
    profile: Uuid,
    body: &Value,
) -> Result<Result<SavedDraft, DraftRefusal>, DbError> {
    let save = match read_save(body) {
        Ok(save) => save,
        Err(refusal) => return Ok(Err(refusal)),
    };
    db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("teacher:{profile}"))).await?;
            let published: bool = sqlx::query_scalar(
                r#"SELECT EXISTS (SELECT 1 FROM "TeacherProfile" WHERE "profileId" = $1)"#,
            )
            .bind(profile)
            .fetch_one(&mut **tx)
            .await?;
            if published {
                return Ok(Err(DraftRefusal::TeacherExists));
            }
            let now = DbTime::now();
            let Some(old) = save.r#gen.filter(|_| save.base > 0) else {
                let made: Option<Uuid> = sqlx::query_scalar(
                    r#"INSERT INTO "TeacherDraft" ("profileId", "data", "step", "rev", "gen", "createdAt", "updatedAt")
                       VALUES ($1, $2::text::jsonb, $3, 1, coalesce($4, gen_random_uuid()), $5, $5)
                       ON CONFLICT DO NOTHING RETURNING "gen""#,
                )
                .bind(profile)
                .bind(save.data)
                .bind(step_name(save.step))
                .bind(save.r#gen)
                .bind(now)
                .fetch_optional(&mut **tx)
                .await?;
                return Ok(made
                    .map(|r#gen| SavedDraft {
                        rev: 1,
                        r#gen,
                        updated_at: now,
                    })
                    .ok_or(DraftRefusal::Stale));
            };
            let rev = save.base + 1;
            let written = sqlx::query(
                r#"UPDATE "TeacherDraft" SET "data" = $1::text::jsonb, "step" = $2, "rev" = $3, "updatedAt" = $4
                   WHERE "profileId" = $5 AND "rev" = $6 AND "gen" = $7"#,
            )
            .bind(save.data)
            .bind(step_name(save.step))
            .bind(rev)
            .bind(now)
            .bind(profile)
            .bind(save.base)
            .bind(old)
            .execute(&mut **tx)
            .await?;
            Ok(if written.rows_affected() == 1 {
                Ok(SavedDraft {
                    rev,
                    r#gen: old,
                    updated_at: now,
                })
            } else if draft_exists(tx, profile).await? {
                Err(DraftRefusal::Stale)
            } else {
                Err(DraftRefusal::Gone)
            })
        })
    })
    .await
}

async fn draft_exists(tx: &mut eno_db::Tx<'_>, profile: Uuid) -> Result<bool, DbError> {
    Ok(
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "TeacherDraft" WHERE "profileId" = $1)"#,
        )
        .bind(profile)
        .fetch_one(&mut **tx)
        .await?,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleted {
    /// Also when there was none.
    Deleted,
    /// Another device saved a newer one, which this tab has not shown.
    Stale,
}

/// "Start over". `at`: only the revision the tab saw. Without it, whatever is there: the account's own cleanups.
pub async fn delete_teacher_draft(
    db: &Db,
    profile: Uuid,
    at: Option<(i32, Uuid)>,
) -> Result<Deleted, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("teacher:{profile}")))
                .await?;
            let (rev, r#gen) = at.unzip();
            sqlx::query(
                r#"DELETE FROM "TeacherDraft" WHERE "profileId" = $1 AND ($2::int IS NULL OR ("rev" = $2 AND "gen" = $3))"#,
            )
            .bind(profile)
            .bind(rev)
            .bind(r#gen)
            .execute(&mut **tx)
            .await?;
            Ok(if draft_exists(tx, profile).await? {
                Deleted::Stale
            } else {
                Deleted::Deleted
            })
        })
    })
    .await
}

/// The daily job: drafts nobody touched for [`TEACHER_DRAFT_RETENTION_DAYS`]. Returns how many went. `e`: [`Db::one_write`], or a transaction.
pub async fn purge_stale_teacher_drafts(
    e: impl PgExecutor<'_>,
    now: DbTime,
) -> Result<u64, DbError> {
    let before = now.millis() - TEACHER_DRAFT_RETENTION_DAYS * DAY_MS;
    let Some(before) = DbTime::from_millis(before) else {
        return Ok(0);
    };
    let gone: i64 = sqlx::query_scalar("SELECT purge_teacher_drafts($1)")
        .bind(before)
        .fetch_one(e)
        .await?;
    Ok(gone.unsigned_abs())
}

/// "Step `index` of `total`".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub index: usize,
    pub total: usize,
}

/// For the dashboard, whose answer the browser keeps: never an answer of the teacher. ⛔ A failure costs this row, not the dashboard.
pub async fn teacher_draft_progress(db: &Db, profile: Uuid) -> Option<Progress> {
    // Of the draft only what the rules look at, the person's words made unreadable.
    let row: Result<Option<(String, String)>, _> =
        sqlx::query_as("SELECT step, answers FROM public.own_teacher_draft($1)")
            .bind(profile)
            .fetch_optional(db)
            .await;
    match row.map_err(DbError::from) {
        Ok(row) => row.map(|(step, answers)| {
            let year = DbTime::now().as_utc().year();
            let answers = draft_data_of(&stored(&answers));
            draft_resume_step(&answers, step_or_first(Some(&step)), year).1
        }),
        Err(error) => {
            let context = Map::from_iter([("op".to_owned(), "teachers.draftProgress".into())]);
            let error = ErrorInfo {
                name: Some("DbError".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, context);
            None
        }
    }
}

/// `stepOfField`: the step that asks for `experience` also has the error of `experience.2`.
fn step_has_error(step: TeacherStep, errors: &Errors) -> bool {
    let fields = TEACHER_STEP_FIELDS.iter().filter(|(s, _)| *s == step);
    let mut fields = fields.flat_map(|(_, fields)| fields.iter());
    fields.any(|field| {
        errors.0.iter().any(|(key, _)| {
            key.strip_prefix(field)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    })
}

/// Where a draft opens again: where the teacher was, but never past the first step that fails.
fn draft_resume_step(
    t: &TeacherInput,
    saved: TeacherStep,
    now_year: i32,
) -> (TeacherStep, Progress) {
    let steps = teacher_steps(t, false);
    let errors = validate_teacher_input(&normalize_for_save(t), &steps, now_year);
    let bad = steps.iter().position(|step| step_has_error(*step, &errors));
    let want = steps.iter().position(|step| *step == saved);
    let at = match (bad, want) {
        (Some(bad), Some(want)) => bad.min(want),
        (bad, want) => want.or(bad).unwrap_or(0),
    };
    let progress = Progress {
        index: at + 1,
        total: steps.len(),
    };
    (
        steps.get(at).copied().unwrap_or(TeacherStep::Plans),
        progress,
    )
}

/// The draft in an account export.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftExport {
    pub answers: TeacherInput,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opt_ins_off: Vec<OptInRefusal>,
    /// As stored.
    pub step: String,
    pub created_at: DbTime,
    pub updated_at: DbTime,
}

pub async fn teacher_draft_export(db: &Db, profile: Uuid) -> Result<Option<DraftExport>, DbError> {
    let row: Option<(String, String, DbTime, DbTime)> = sqlx::query_as(
        r#"SELECT "data"::text, "step", "createdAt", "updatedAt" FROM "TeacherDraft" WHERE "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(data, step, created_at, updated_at)| {
        let data = stored(&data);
        DraftExport {
            answers: draft_data_of(&data),
            opt_ins_off: draft_refusals_of(&data),
            step,
            created_at,
            updated_at,
        }
    }))
}

/// `handoffPart`: what a signed-out visitor gives, step 1 and the teaching areas it sets; every other answer empty.
fn handoff_part(t: TeacherInput) -> TeacherInput {
    TeacherInput {
        lives_in: t.lives_in,
        current_city: t.current_city,
        current_district_key: t.current_district_key,
        current_province: t.current_province,
        job_types: t.job_types,
        relocate: t.relocate,
        teach_areas: t.teach_areas,
        teach_areas_confirmed: t.teach_areas_confirmed,
        ..EMPTY_TEACHER
    }
}

/// `encodeHandoff`: the `#d=` value, base64url of `{ v: 2, t }`. `t` has the fields of all four draft steps, because a body without them
/// is read as one from before the redesign.
#[must_use]
pub fn encode_handoff(t: &TeacherInput) -> String {
    let answers = serde_json::to_value(handoff_part(t.clone())).unwrap_or_default();
    let fields = TEACHER_STEP_FIELDS
        .iter()
        .filter(|(step, _)| DRAFT_STEPS.contains(step))
        .flat_map(|(_, fields)| fields.iter());
    let part: Map<String, Value> = fields
        .map(|field| {
            let answer = answers.get(field).cloned().unwrap_or_default();
            ((*field).to_owned(), answer)
        })
        .collect();
    let text = js_json::stringify(&json!({ "v": 2, "t": part })).unwrap_or_default();
    base64::encode_url(text.as_bytes())
}

/// `decodeHandoff`: a `#d=` value read back, also one from before the redesign. ⛔ Whatever it carries, only step 1 comes through: a
/// crafted link brings no consent, no name and no phone. `None` for what cannot be read, and for any character that is not base64url's,
/// which `carry.ts` refuses before it asks.
#[must_use]
pub fn decode_handoff(value: &str) -> Option<TeacherInput> {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    // `atob` refuses a single character after the last group.
    if !value.bytes().all(known) || value.len() % 4 == 1 {
        return None;
    }
    let raw = js_json::parse_bytes(&base64::decode_lenient(value)).ok()?;
    let fields = raw.as_object()?;
    let two = fields.get("v").and_then(Value::as_f64) == Some(2.0);
    let answers = fields.get("t").filter(|t| t.is_object() || t.is_array());
    let body = answers.filter(|_| two).unwrap_or(&raw);
    Some(handoff_part(normalize_teacher_input(body)))
}

#[cfg(test)]
#[path = "draft_tests.rs"]
mod tests;
