//! `src/lib/calls/server/events.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use crate::protocol::{ParseError, Payload, ServerEvent};
use eno_db::DbError;
use eno_db::Tx;
use serde::Serialize;

pub fn ring_topic(profile_id: &str) -> String {
    todo!()
}

pub fn call_topic(c: &str) -> String {
    todo!()
}

pub fn box_event(call_id: &str, payload: Payload) -> Result<ServerEvent, ParseError> {
    todo!()
}

pub async fn broadcast<E: Serialize>(tx: &mut Tx<'_>, topic: &str, e: &E) -> Result<(), DbError> {
    todo!()
}
