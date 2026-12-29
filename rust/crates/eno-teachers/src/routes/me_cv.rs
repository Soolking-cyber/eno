//! `src/app/api/teachers/me/cv/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! The signed-in teacher's CV. `POST` stores a PDF and puts it in the place of the old one; `POST ?pending=1` stores one for a profile that
//! is not published yet and answers its token. `DELETE` removes it. ⛔ Every file is noted for deletion before it exists, and the note goes
//! in the transaction that names the file: whatever stops in between, the sweep finds it.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    body::Bytes,
    extract::Request,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::TEACHER_CVS_BUCKET,
};
use eno_db::{DbError, DbTime, LockKey, Tx, sqlx};
use eno_guard::{
    ApiError, BodyFault, ClientIp, Json, Limit, RateLimiter, code, exports, read_bytes,
};
use eno_session::admin::Profile;
use eno_trust::storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;
use uuid::Uuid;

use super::{
    cv::no_storage,
    dm_quota::visitor,
    me_cover_zalo::no_profile,
    video::{Door, Refusal, asked_for},
};
use crate::cv_store::{
    MAX_CV_BYTES, cv_path_for, looks_like_pdf, safe_cv_file_name, upload_teacher_cv,
};

const CV: Limit = Limit {
    bucket: "teacher-cv",
    max: 20,
    window_sec: 3600,
    strict: true,
};
/// Of its own, because it is open to an account without a profile.
const PENDING: Limit = Limit {
    bucket: "teacher-cv-pending",
    max: 6,
    window_sec: 3600,
    strict: true,
};
/// Wide: a school or a carrier has many teachers behind one address.
const PENDING_IP: Limit = Limit {
    bucket: "teacher-cv-pending-ip",
    max: 200,
    window_sec: 24 * 3600,
    strict: true,
};
/// The file and the form around it.
const MAX_BODY: usize = MAX_CV_BYTES + 64 * 1024;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/cv");
    let (post, delete) = (door.profile(&CV, store), door.profile(&CV, remove));
    Router::new().route(door.path, exports().post(post).delete(delete).done())
}

fn cv_missing() -> ApiError {
    ApiError::new(code!("cv_missing"), StatusCode::NOT_FOUND)
}

struct Own {
    /// The teacher profile's.
    id: String,
    cv_path: Option<String>,
}

async fn own_profile(cx: &Cx, me: Uuid) -> Result<Own, Refusal> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT t."id", p."cvPath" FROM "TeacherProfile" t
           LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t."id" WHERE t."profileId" = $1"#,
    )
    .bind(me)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let (id, cv_path) = row.ok_or(no_profile())?;
    Ok(Own { id, cv_path })
}

async fn store(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let pending = asked_for(request.uri(), "pending") == "1";
    if pending {
        // One after another: a refused attempt counts too.
        if !cx.db.check(&PENDING, &me.id.to_string()).await.allowed {
            let code = code!("rate_limited");
            return Err(ApiError::new(code, StatusCode::TOO_MANY_REQUESTS).into());
        }
        let ClientIp(ip) = visitor(&request);
        if !cx.db.check(&PENDING_IP, &ip).await.allowed {
            let code = code!("cv_capacity");
            return Err(ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE).into());
        }
    }
    let teacher = if pending {
        None
    } else {
        Some(own_profile(&cx, me.id).await?.id)
    };
    let too_big = ApiError::new(code!("cv_size"), StatusCode::PAYLOAD_TOO_LARGE);
    let kind = request.headers().get(header::CONTENT_TYPE);
    let kind = kind
        .map(|kind| kind.as_bytes().to_vec())
        .unwrap_or_default();
    let body = read_bytes(request, MAX_BODY).await;
    let body = body.map_err(|fault| match fault {
        BodyFault::TooLarge => too_big,
        _ => ApiError::bad_request(),
    })?;
    let file = spawn_blocking(move || file_of(&kind, &body)).await;
    let file = file.map_err(|error| Error::Other(error.to_string()))?;
    let file = file.ok_or(ApiError::bad_request())?;
    if file.bytes.len() > MAX_CV_BYTES {
        return Err(too_big.into());
    }
    if !looks_like_pdf(&file.bytes) {
        let status = StatusCode::UNSUPPORTED_MEDIA_TYPE;
        return Err(ApiError::new(code!("cv_type"), status).into());
    }
    let own = cx.clone();
    // Also when the visitor leaves: a file that is stored gets its row.
    cx.db
        .run_to_end(async move { keep(own, me.id, teacher, file).await })
        .await
}

/// `teacher`: the profile the CV goes to, `None` for one that is not published yet.
async fn keep(cx: Cx, me: Uuid, teacher: Option<String>, file: File) -> Result<Response, Refusal> {
    let name = safe_cv_file_name(Some(&file.name));
    let mut token = [0; 16];
    getrandom::fill(&mut token).map_err(|error| Error::Other(error.to_string()))?;
    let token = uuid::Builder::from_random_bytes(token).into_uuid();
    let cv = in_bucket(cv_path_for(&me.to_string(), &token.to_string()));
    let (own, noted) = (cx.clone(), cv.clone());
    let note = cx.db.transaction(move |tx| {
        Box::pin(async move { tombstone(&own, tx, noted, TombstoneReason::TeacherCvPending).await })
    });
    note.await?;
    let storage = cx.storage.as_ref().ok_or_else(no_storage)?;
    if !upload_teacher_cv(storage, &cv.path, file.bytes).await {
        return Err(ApiError::new(code!("cv_store_failed"), StatusCode::BAD_GATEWAY).into());
    }
    let Some(teacher) = teacher else {
        // ⛔ The token alone, never the path: the save that names it builds the path from its own account.
        let stored = json!({ "ok": true, "cvUpload": token, "cvFileName": name });
        return Ok(Json(stored).into_response());
    };
    let (own, stored) = (cx.clone(), json!({ "ok": true, "cvFileName": name }));
    let attach = cx
        .db
        .transaction(move |tx| Box::pin(attach(own, tx, me, teacher, cv, name)));
    attach.await?;
    Ok(Json(stored).into_response())
}

fn in_bucket(path: String) -> TombstoneRef {
    TombstoneRef {
        bucket: TEACHER_CVS_BUCKET.to_owned(),
        path,
    }
}

async fn tombstone(
    cx: &Cx,
    tx: &mut Tx<'_>,
    file: TombstoneRef,
    reason: TombstoneReason,
) -> Result<(), Refusal> {
    let (now, usual) = (DbTime::now(), Value::Null);
    write_tombstones(cx, tx, &[file], &reason, now, &usual).await?;
    Ok(())
}

/// The path that is there now. ⛔ Read under the lock every write of a CV takes: two tabs would each note the same old file, and the file of
/// the first would stay for ever.
async fn locked_path(tx: &mut Tx<'_>, me: Uuid, teacher: &str) -> Result<Option<String>, DbError> {
    tx.lock(&LockKey::text(format!("teacher:{me}"))).await?;
    let path: Option<Option<String>> = sqlx::query_scalar(
        r#"SELECT "cvPath" FROM "TeacherPrivate" WHERE "teacherProfileId" = $1"#,
    )
    .bind(teacher)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(path.flatten().filter(|path| !path.is_empty()))
}

async fn attach(
    cx: Cx,
    tx: &mut Tx<'_>,
    me: Uuid,
    teacher: String,
    cv: TombstoneRef,
    name: String,
) -> Result<(), Refusal> {
    let old = locked_path(tx, me, &teacher).await?;
    if let Some(old) = old.filter(|old| *old != cv.path) {
        let reason = TombstoneReason::TeacherCvReplaced;
        tombstone(&cx, tx, in_bucket(old), reason).await?;
    }
    sqlx::query(
        r#"INSERT INTO "TeacherPrivate" ("teacherProfileId", "cvPath", "cvFileName", "updatedAt") VALUES ($1, $2, $3, $4)
           ON CONFLICT ("teacherProfileId") DO UPDATE SET "cvPath" = excluded."cvPath", "cvFileName" = excluded."cvFileName",
               "updatedAt" = excluded."updatedAt""#,
    )
    .bind(teacher)
    .bind(&cv.path)
    .bind(name)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;
    sqlx::query(r#"DELETE FROM "StorageTombstone" WHERE "bucket" = $1 AND "path" = $2"#)
        .bind(cv.bucket)
        .bind(cv.path)
        .execute(&mut **tx)
        .await
        .map_err(DbError::from)?;
    Ok(())
}

async fn remove(cx: Cx, me: Profile, _: Request) -> Result<Response, Refusal> {
    let own = own_profile(&cx, me.id).await?;
    if own.cv_path.is_none_or(|path| path.is_empty()) {
        return Err(cv_missing().into());
    }
    let (teacher, db) = (own.id, cx.db.clone());
    let gone = db.transaction(move |tx| {
        Box::pin(async move {
            // ⛔ The CV that is there now, which may be newer than the one just read.
            let path = locked_path(tx, me.id, &teacher).await?;
            let path = path.ok_or(cv_missing())?;
            let reason = TombstoneReason::TeacherCvReplaced;
            tombstone(&cx, tx, in_bucket(path), reason).await?;
            sqlx::query(
                r#"UPDATE "TeacherPrivate" SET "cvPath" = NULL, "cvFileName" = NULL, "updatedAt" = $2 WHERE "teacherProfileId" = $1"#,
            )
            .bind(teacher)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
            Ok::<_, Refusal>(())
        })
    });
    gone.await?;
    Ok(Json(json!({ "ok": true })).into_response())
}

// ---- The form

struct File {
    name: String,
    bytes: Bytes,
}

/// The `file` of a form as Bun reads it, its liberties included. `None` where `formData()` throws, and where the first field of that name is a
/// text or missing: the route answers both alike. ⚠️ The twin with all fields is in `eno-account`, `routes/upload.rs`.
fn file_of(kind: &[u8], body: &Bytes) -> Option<File> {
    let small = kind.to_ascii_lowercase();
    let says = |what: &[u8]| find(&small, what).is_some();
    if says(b"application/x-www-form-urlencoded") || !says(b"multipart/form-data") {
        return None;
    }
    // An empty boundary is one like any other. ⚠️ Not so in `req.formData()`, which reads a stream.
    let boundary = boundary(kind)?;
    let end = rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut first = None;
    for part in pieces(body.get(..end)?, &line).skip(1) {
        let at = find(part, b"\r\n\r\n")?;
        let (head, value) = (part.get(..at)?, part.get(at + 4..)?);
        let mut said = Head::default();
        for line in pieces(head, b"\r\n") {
            let at = line.iter().position(|byte| *byte == b':')?;
            if line[..at].eq_ignore_ascii_case(b"content-disposition") {
                said.disposition(&line[at + 1..]);
            }
        }
        if said.name == b"file" && first.is_none() {
            let value = value.strip_suffix(b"\r\n").unwrap_or(value);
            first = Some(said.file.map(|name| (name, value)));
        }
    }
    let (name, bytes) = first??;
    Some(File {
        name: String::from_utf8_lossy(name).into_owned(),
        bytes: body.slice_ref(bytes),
    })
}

/// The value of the parameter, which may be empty; None if the header ends at its `=`. Quotes count until it is found, and in it a `;`
/// ends it all the same.
fn boundary(kind: &[u8]) -> Option<&[u8]> {
    let (mut quoted, mut escaped) = (false, false);
    let mut parameters = kind.split(|byte| {
        if escaped {
            escaped = false;
        } else if quoted && *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            quoted = !quoted;
        }
        *byte == b';' && !quoted
    });
    parameters.next();
    let value = parameters.find_map(|parameter| {
        let (name, value) = parameter
            .trim_ascii_start()
            .split_at_checked(b"boundary=".len())?;
        name.eq_ignore_ascii_case(b"boundary=").then_some(value)
    })?;
    if value.is_empty() {
        parameters.next()?;
    }
    let value = value.split(|byte| *byte == b';').next()?;
    let bare = match value.strip_prefix(b"\"") {
        Some(rest) => rest.strip_suffix(b"\"")?,
        None => value,
    };
    (bare.len() <= 72).then_some(bare)
}

/// Where `mark`, which is not empty, stands first.
fn find(text: &[u8], mark: &[u8]) -> Option<usize> {
    let first = mark.first()?;
    let mut from = 0;
    loop {
        let rest = text.get(from..)?;
        let at = from + rest.iter().position(|byte| byte == first)?;
        if text[at..].starts_with(mark) {
            return Some(at);
        }
        from = at + 1;
    }
}

/// Where it stands last.
fn rfind(text: &[u8], mark: &[u8]) -> Option<usize> {
    text.windows(mark.len()).rposition(|some| some == mark)
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &[u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

/// Bun keeps a string of up to eight bytes in place, where a NUL ends it. A longer one, and one of eight whose last byte is not ASCII, stays
/// whole.
fn kept(value: &[u8]) -> &[u8] {
    let in_place = value.len() < 8 || (value.len() == 8 && value[7].is_ascii());
    let end = value.iter().position(|byte| *byte == 0);
    &value[..end.filter(|_| in_place).unwrap_or(value.len())]
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Head<'a> {
    name: &'a [u8],
    file: Option<&'a [u8]>,
}

impl<'a> Head<'a> {
    fn disposition(&mut self, line: &'a [u8]) {
        let mut rest = trim(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = trim(parameters, b" \t");
        }
        while let Some(at) = rest.iter().position(|byte| *byte == b'=') {
            let key = trim(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            let value = kept(&rest[..end]);
            if key.eq_ignore_ascii_case(b"name") {
                self.name = value;
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = Some(value);
            }
            if self.file.is_some() && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = rest.iter().position(|byte| *byte == b';') else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

fn trim<'a>(text: &'a [u8], what: &[u8]) -> &'a [u8] {
    let kept = |byte: &u8| !what.contains(byte);
    let start = text.iter().position(kept).unwrap_or(text.len());
    let end = text.iter().rposition(kept).map_or(start, |last| last + 1);
    &text[start..end]
}

#[cfg(test)]
#[path = "me_cv_tests.rs"]
mod tests;
