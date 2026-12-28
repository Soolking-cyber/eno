//! `src/lib/ucp/vietqr-handler.ts`; unit `shared:lib/ucp#2`, note `shared-lib_ucp-2.md`.

use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PaymentRefusal {}

pub fn vietqr_profile_handlers() -> Value {
    todo!()
}

pub fn vietqr_checkout_handlers() -> Value {
    todo!()
}

pub fn payment_refusal(body: Option<&Value>) -> Option<PaymentRefusal> {
    todo!()
}

pub fn vietqr_schema() -> Value {
    todo!()
}

pub fn vietqr_spec() -> String {
    todo!()
}
