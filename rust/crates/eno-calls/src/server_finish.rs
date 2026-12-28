//! `src/lib/calls/server/finish.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use crate::server_session::EndedCallRow;
use eno_base::calls_types::CallEndReason;
use eno_core::cx::Cx;

pub async fn after_call_ended(app: &Cx, before: EndedCallRow, reason: CallEndReason) {
    todo!()
}
