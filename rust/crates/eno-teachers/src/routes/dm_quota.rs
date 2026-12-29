//! `src/app/api/teachers/dm-quota/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `GET ?listingId=`: how many new teachers the account may still write to today, and what raises that.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, http::StatusCode, response::Response};
use eno_base::teachers_constants::{TeacherDmNext, TeacherDmTier};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ClientIp, Limit, exports};
use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use uuid::Uuid;

use super::video::{Door, Refusal, asked_for, not_stored};
use crate::dm_quota::{DmReason, PoolSecret, Standing, teacher_dm_standing};

const QUOTA: Limit = Limit {
    bucket: "teacher-dm-quota",
    max: 120,
    window_sec: 3600,
    strict: false,
};
/// In UTF-16 units.
const MAX_ID: usize = 64;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/dm-quota");
    let get = door.user(&QUOTA, quota);
    Router::new().route(door.path, exports().get(get).done())
}

/// `clientIp(req)`
pub(super) fn visitor(request: &Request) -> ClientIp {
    let ip = request.extensions().get::<ClientIp>().cloned();
    ip.unwrap_or_else(|| ClientIp("anon".into()))
}

/// Neither `needsPhone` nor `pooled` is told.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    tier: TeacherDmTier,
    limit: i64,
    used: i64,
    remaining: i64,
    reset_at: DbTime,
    next: TeacherDmNext,
    next_limit: Option<i64>,
    reason: Option<DmReason>,
    has_thread: bool,
    thread_id: Option<String>,
}

impl From<Standing> for Shown {
    fn from(standing: Standing) -> Self {
        Self {
            tier: standing.info.tier,
            limit: standing.info.limit,
            used: standing.used,
            remaining: standing.remaining,
            reset_at: standing.reset_at,
            next: standing.info.next,
            next_limit: standing.info.next_limit,
            reason: standing.reason,
            has_thread: standing.has_thread(),
            thread_id: standing.thread_id,
        }
    }
}

async fn quota(cx: Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let listing = utf16_truncate(trim(&asked_for(request.uri(), "listingId")), MAX_ID);
    // No listing has a NUL in its name (DECISIONS-2 27).
    let listing = Some(listing.as_str()).filter(|id| !id.is_empty() && !id.contains('\0'));
    let ClientIp(ip) = visitor(&request);
    let keys = PoolSecret::new(&cx.config);
    let standing = teacher_dm_standing(&cx.db, &keys, me, Some(&ip), listing, DbTime::now());
    Ok(not_stored(StatusCode::OK, Shown::from(standing.await?)))
}
