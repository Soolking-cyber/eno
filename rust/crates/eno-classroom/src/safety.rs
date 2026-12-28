//! `src/lib/classroom/safety.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.

use crate::limits::AgeBand;
use eno_core::cx::Cx;

pub async fn alert_safety_team(app: &Cx, session_id: &str) {
    todo!()
}

pub fn safety_reply(age_band: AgeBand) -> &'static str {
    todo!()
}

pub fn safety_support(age_band: AgeBand, level: &str) -> Option<&'static str> {
    todo!()
}
