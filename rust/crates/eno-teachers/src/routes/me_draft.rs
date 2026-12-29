//! `src/app/api/teachers/me/draft/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! The signed-in teacher's unfinished profile. `GET`: the draft. `PUT {t, step, rev, gen}`: saves it. `DELETE ?rev=&gen=`: "Start over".

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{BodyFault, Limit, exports, read_bytes};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::video::{Door, Me, Refusal, asked_for, not_stored};
use crate::{
    draft::{
        Deleted, DraftRefusal, OptInRefusal, TEACHER_DRAFT_MAX_BYTES, TeacherDraft,
        delete_teacher_draft, parse_draft_gen, read_teacher_draft, save_teacher_draft,
    },
    profile::{TeacherInput, TeacherStep},
};

/// Not strict: a save every few seconds is normal, and a strict one would count the refused ones too.
const DRAFT: Limit = Limit {
    bucket: "teacher-draft",
    max: 600,
    window_sec: 3600,
    strict: false,
};
/// ⚠️ More than the 64 KB of other routes: a draft alone may have those, and what is sent holds blank answers and its place in the form too.
pub(super) const MAX_BODY: usize = TEACHER_DRAFT_MAX_BYTES * 2;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/draft");
    let (get, put) = (door.profile(None, read), door.profile(&DRAFT, save));
    let delete = door.profile(&DRAFT, start_over);
    let all = exports().get(get).put(put).delete(delete);
    Router::new().route(door.path, all.done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    t: TeacherInput,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    opt_ins_off: Vec<OptInRefusal>,
    step: TeacherStep,
    rev: i32,
    r#gen: Uuid,
    updated_at: DbTime,
}

impl From<TeacherDraft> for Shown {
    fn from(draft: TeacherDraft) -> Self {
        Self {
            t: draft.t,
            opt_ins_off: draft.opt_ins_off,
            step: draft.step,
            rev: draft.rev,
            r#gen: draft.r#gen,
            updated_at: draft.updated_at,
        }
    }
}

#[derive(Serialize)]
struct Read {
    draft: Option<Shown>,
}

fn refused(status: StatusCode, code: &str) -> Response {
    not_stored(status, json!({ "error": code }))
}

async fn read(cx: Cx, me: Me, _: Request) -> Result<Response, Refusal> {
    let draft = read_teacher_draft(&cx.db, me.own()).await?;
    let draft = draft.map(Shown::from);
    Ok(not_stored(StatusCode::OK, Read { draft }))
}

/// Why a body read by hand is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoJson {
    TooLarge,
    Broken,
}

/// `JSON.parse(await readCapped(req, MAX_BODY_BYTES))`. ⚠️ Unlike `req.json()` it does not drop a byte-order mark, which is then no JSON.
pub(super) async fn json_by_hand(request: Request) -> Result<Value, NoJson> {
    let bytes = read_bytes(request, MAX_BODY).await;
    let bytes = bytes.map_err(|fault| match fault {
        BodyFault::TooLarge => NoJson::TooLarge,
        _ => NoJson::Broken,
    })?;
    if bytes.starts_with(b"\xef\xbb\xbf") {
        return Err(NoJson::Broken);
    }
    js_compat::json::parse_bytes(&bytes).map_err(|_| NoJson::Broken)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    rev: i32,
    r#gen: Uuid,
    updated_at: DbTime,
}

async fn save(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let too_large = || refused(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");
    let bad_request = || refused(StatusCode::BAD_REQUEST, "bad_request");
    let body = match json_by_hand(request).await {
        Ok(body) => body,
        Err(NoJson::TooLarge) => return Ok(too_large()),
        Err(NoJson::Broken) => return Ok(bad_request()),
    };
    Ok(match save_teacher_draft(&cx.db, me.own(), &body).await? {
        Ok(saved) => {
            let saved = Saved {
                rev: saved.rev,
                r#gen: saved.r#gen,
                updated_at: saved.updated_at,
            };
            not_stored(StatusCode::OK, saved)
        }
        Err(DraftRefusal::BadRequest) => bad_request(),
        Err(DraftRefusal::TooLarge) => too_large(),
        Err(DraftRefusal::TeacherExists) => refused(StatusCode::CONFLICT, "teacher_exists"),
        Err(DraftRefusal::Gone) => refused(StatusCode::CONFLICT, "draft_gone"),
        Err(DraftRefusal::Stale) => refused(StatusCode::CONFLICT, "draft_stale"),
    })
}

/// `^\d{1,9}$`
fn revision(text: &str) -> Option<i32> {
    let plain = (1..=9).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    plain.then(|| text.parse().ok())?
}

async fn start_over(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let (rev, r#gen) = {
        let asked = |name| asked_for(request.uri(), name);
        (revision(&asked("rev")), parse_draft_gen(&asked("gen")))
    };
    // ⛔ Never the "whatever is there" of the account's own cleanups: an older tab must not delete a newer draft.
    let Some(seen) = rev.zip(r#gen) else {
        return Ok(refused(StatusCode::BAD_REQUEST, "bad_request"));
    };
    Ok(match delete_teacher_draft(&cx.db, me.own(), seen).await? {
        Deleted::Stale => refused(StatusCode::CONFLICT, "draft_stale"),
        Deleted::Deleted => not_stored(StatusCode::OK, json!({ "ok": true })),
    })
}
