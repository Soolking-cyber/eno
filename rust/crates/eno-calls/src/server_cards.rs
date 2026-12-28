//! `src/lib/calls/server/cards.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct RingRow {}

pub async fn send_ring_push(app: &Cx, row: RingRow) {
    todo!()
}

pub async fn replace_ring_push(app: &Cx, row: &Value, body: &str, named: bool) {
    todo!()
}

pub async fn write_call_request(
    cx: &Cx,
    conversation_id: &str,
    requester_id: &str,
    recipient_id: &str,
) -> Result<bool, Error> {
    todo!()
}
