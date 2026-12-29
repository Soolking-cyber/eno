//! `src/lib/calls/server/cards.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use eno_base::calls_types::CallMedia;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use serde_json::Value;
use uuid::Uuid;

/// The call that rings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RingRow {
    pub id: Uuid,
    pub conversation_id: String,
    pub caller_id: Option<Uuid>,
    pub callee_id: Option<Uuid>,
    pub media: CallMedia,
}

pub async fn send_ring_push(app: &Cx, row: RingRow) {
    todo!()
}

pub async fn replace_ring_push(app: &Cx, row: &Value, body: &str, named: bool) {
    todo!()
}

pub async fn write_call_request(
    cx: &Cx,
    conversation_id: &str,
    requester_id: Uuid,
    recipient_id: Uuid,
) -> Result<bool, Error> {
    todo!()
}
