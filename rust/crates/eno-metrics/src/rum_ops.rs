//! `src/lib/rum/ops.ts`; unit `area:page-speed#1`, note `area-page-speed-1.md`.

use eno_core::rum_store::RumOp;
use serde_json::Value;

pub const RUM_MAX_OPS: usize = 32;

pub fn rum_ops(body: &Value, now_ms: i64) -> Option<Vec<RumOp>> {
    todo!()
}
