//! `src/lib/core/account-erasure.ts`; unit `shared:lib/core#1`, note `shared-lib_core-1.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PurgeCounts {}

pub const NIL_UUID: Uuid = Uuid::nil();

pub const APPLE_ERASURE_BUDGET_MS: i64 = 9_000;

#[derive(Clone, Debug, PartialEq)]
pub enum EraseActor {
    Itself,
    Admin { email: String, reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleEraseStatus {
    None,
    Revoked,
    Queued,
    Manual,
}

#[derive(Clone, Debug)]
pub enum EraseOutcome {
    Erased {
        purge: PurgeCounts,
        apple: AppleEraseStatus,
    },
    NotFound,
    UnderReview,
}

pub async fn erase_account(
    cx: &Cx,
    profile: Uuid,
    actor: EraseActor,
    apple_linked: bool,
) -> Result<EraseOutcome, Error> {
    todo!()
}

pub async fn apple_status_after_erasure(
    cx: &Cx,
    user: Uuid,
    apple_linked: bool,
    email: Option<&str>,
) -> Option<AppleEraseStatus> {
    todo!()
}
