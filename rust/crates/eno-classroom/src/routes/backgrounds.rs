//! `src/app/api/classroom/backgrounds/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The rooms a teacher uploaded, and a new one: cut to the call screen, looked at, and kept only when it passes. ⛔ No answer of the check
//! refuses, and a refused picture is stored nowhere.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{Router, body::Bytes, http::StatusCode, response::Response};
use eno_ai::{claude_first::AiEnv, gemini::GeminiClients};
use eno_base::log::log_warn;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, Tx, cuid, sqlx};
use eno_guard::{ApiError, Limit, RateLimiter, code, exports, only_get};
use eno_photos::PhotoError;
use eno_session::admin::Account;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{
    me::{Asked, DAY, Door, Refusal, bad_request, bytes_of, conflict, no_store, plain, strict},
    seats::lock_teacher,
};
use crate::{
    backgrounds::{RoomSize, uploaded_room_url},
    backgrounds_upload::{
        PhotoProcess, PreparedBackground, RoomVerdict, check_room, prepare_background,
    },
    constants::{BACKGROUND_UPLOADS_OPEN, LIMITS},
    guards::{Open, require_teacher},
};

/// Closed, the upload answers 409 `look_invalid` before it asks who the teacher is: that has to be written here first.
const _: () = assert!(BACKGROUND_UPLOADS_OPEN);

const LIMIT: Limit = plain("classroom-background", 10, DAY);
/// Of the whole classroom: what a loop gone wrong could cost.
const CHECKS: Limit = strict("classroom-background-check", 600, DAY);
const MAX_UPLOAD: usize = 12 * 1024 * 1024;

type Tools = Arc<(PhotoProcess, OnceLock<GeminiClients>)>;

const PATH: &str = "/api/classroom/backgrounds";

/// Where no photo process can open an upload: the list needs none.
pub fn only_list() -> Router<Cx> {
    let get = Door::new(PATH).account(None, list);
    Router::new().route(PATH, only_get(get))
}

pub fn routes(photos: PhotoProcess) -> Router<Cx> {
    let door = Door::new(PATH);
    let get = door.account(None, list);
    // One for the process.
    let tools = Arc::new((photos, OnceLock::new()));
    let post = door.account(Some(&LIMIT), move |asked| upload(tools.clone(), asked));
    Router::new().route(door.path, exports().get(get).post(post).done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Room {
    id: String,
    url: String,
    thumb_url: String,
    created_at: DbTime,
}

/// The newest first, without those an admin took down.
async fn rooms_of(db: &Db, teacher: &str) -> Result<Vec<Room>, DbError> {
    let rows: Vec<(String, DbTime)> = sqlx::query_as(
        r#"SELECT id, "createdAt" FROM "ClassroomBackground"
           WHERE "teacherProfileId" = $1 AND status = 'ok' ORDER BY "createdAt" DESC, id"#,
    )
    .bind(teacher)
    .fetch_all(db)
    .await?;
    let room = |(id, created_at): (String, DbTime)| Room {
        url: uploaded_room_url(&id, RoomSize::Full),
        thumb_url: uploaded_room_url(&id, RoomSize::Thumb),
        id,
        created_at,
    };
    Ok(rows.into_iter().map(room).collect())
}

async fn list(asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let rooms = rooms_of(&asked.cx.db, &teacher.id).await?;
    let answer = json!({
        "backgrounds": rooms, "open": BACKGROUND_UPLOADS_OPEN, "limit": LIMITS.backgrounds_per_teacher,
    });
    Ok(no_store(StatusCode::OK, answer))
}

const COUNT: &str =
    r#"SELECT count(*) FROM "ClassroomBackground" WHERE "teacherProfileId" = $1 AND status = 'ok'"#;

fn room_for(count: i64) -> Result<(), Refusal> {
    if count >= LIMITS.backgrounds_per_teacher {
        return Err(conflict(code!("background_limit")).into());
    }
    Ok(())
}

fn unchecked() -> Refusal {
    let code = code!("background_check_unavailable");
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE).into()
}

async fn upload(tools: Tools, asked: Asked<Account>) -> Result<Response, Refusal> {
    let (cx, me) = (asked.cx, asked.me.id);
    let teacher = require_teacher(&cx, me, Open::Checked).await?.id;
    let bytes = bytes_of(asked.request, MAX_UPLOAD).await?;
    if bytes.is_empty() {
        return Err(bad_request().into());
    }
    let db = cx.db.clone();
    // A check that was paid for has its picture kept, also when the visitor leaves.
    db.run_to_end(async move { check_and_keep(&cx, &tools, teacher, bytes).await })
        .await
}

async fn check_and_keep(
    cx: &Cx,
    tools: &Tools,
    teacher: String,
    bytes: Bytes,
) -> Result<Response, Refusal> {
    // Cheap, before the picture is opened. Asked again under the lock.
    let count = sqlx::query_scalar(COUNT).bind(&teacher);
    room_for(count.fetch_one(&cx.db).await?)?;
    let (photos, clients) = &**tools;
    let prepared = eno_photos::for_one_request(prepare_background(photos, bytes)).await;
    let PreparedBackground {
        image,
        thumb,
        check,
    } = prepared.map_err(|error| match error {
        // No picture, or one too full of detail to fit: either way, "try another photo".
        PhotoError::Refused(_) => {
            let code = code!("background_not_image");
            ApiError::new(code, StatusCode::BAD_REQUEST).into()
        }
        // Nobody looked at it, so nothing is said about it.
        PhotoError::Unavailable(_) => unchecked(),
    })?;
    let clients = clients.get_or_init(|| GeminiClients::new(AiEnv::new(cx.config.clone())));
    let ai = clients.get_gemini_vertex().ok_or_else(unchecked)?;
    if !cx.db.check(&CHECKS, "all").await.allowed {
        return Err(unchecked());
    }
    let verdict = check_room(ai, check).await.map_err(|error| {
        let detail = [("error".to_owned(), Value::from(error.name()))];
        let message = "[classroom] a background could not be checked";
        log_warn(message, Map::from_iter(detail));
        unchecked()
    })?;
    if let RoomVerdict::Refused(reason) = verdict {
        let refused = json!({ "error": "background_refused", "reason": reason });
        return Ok(no_store(StatusCode::UNPROCESSABLE_ENTITY, refused));
    }
    let own = teacher.clone();
    let kept = cx
        .db
        .transaction(move |tx| Box::pin(keep(tx, own, image, thumb)));
    let id = kept.await?;
    let rooms = rooms_of(&cx.db, &teacher).await?;
    let answer = json!({ "id": id, "backgrounds": rooms });
    Ok(no_store(StatusCode::CREATED, answer))
}

async fn keep(
    tx: &mut Tx<'_>,
    teacher: String,
    image: Bytes,
    thumb: Bytes,
) -> Result<String, Refusal> {
    lock_teacher(tx, &teacher).await?;
    let count = sqlx::query_scalar(COUNT).bind(&teacher);
    room_for(count.fetch_one(&mut **tx).await?)?;
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "ClassroomBackground" (id, "teacherProfileId", image, thumb, "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(&id)
    .bind(&teacher)
    .bind(&image[..])
    .bind(&thumb[..])
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(id)
}
