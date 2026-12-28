//! `src/lib/classroom/backgrounds-upload.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.

use crate::backgrounds::Background;
use axum::body::Bytes;
use eno_ai::claude_first::Ai;
use eno_db::Db;
use eno_db::DbError;
use serde_json::Value;
use std::collections::HashSet;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PhotoProcess {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct NotAnImage {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct RoomCheckError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Checked,
    Any,
}

#[derive(Clone, Debug)]
pub struct Room {
    pub background: Background,
    pub background_url: Option<String>,
    pub background_thumb_url: Option<String>,
}

pub fn room_of(traits: &Value, background_id: Option<&str>, ok: &HashSet<String>) -> Room {
    todo!()
}

pub async fn ok_room_ids(
    db: &Db,
    ids: impl IntoIterator<Item = Option<String>>,
) -> Result<HashSet<String>, DbError> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomReason {
    Unsafe,
    Person,
    PersonalDetails,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RoomVerdict {
    Ok,
    Refused(RoomReason),
}

pub fn room_verdict(raw: &Value) -> Option<RoomVerdict> {
    todo!()
}

pub fn both_agree(v: &[RoomVerdict]) -> RoomVerdict {
    todo!()
}

pub async fn check_room(ai: &Ai, jpeg: Bytes) -> Result<RoomVerdict, RoomCheckError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PreparedBackground {
    pub image: Bytes,
    pub thumb: Bytes,
    pub check: Bytes,
}

pub async fn prepare_background(
    photos: &PhotoProcess,
    bytes: Bytes,
) -> Result<PreparedBackground, NotAnImage> {
    todo!()
}
