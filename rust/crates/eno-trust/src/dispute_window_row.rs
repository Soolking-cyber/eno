//! `src/lib/dispute-window-row.ts`; unit `area:admin-moderate#1`, note `area-admin-moderate-1.md`.

use eno_db::DbTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Severity {}

pub fn window_extended_body(until: DbTime) -> String {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SetNote,
    AppendNote,
    DismissTarget,
    BulkDismiss,
    BulkConfirm,
    Approve,
    Reject,
    Unpublish,
    ConfirmReport,
    DismissReport,
    AbusiveReport,
    ExtendWindow,
    DisputeMessage,
    Remediated,
    WithdrawDeal,
}

#[derive(Clone, Debug)]
pub struct Held(pub u64);
