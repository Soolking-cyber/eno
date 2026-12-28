//! `src/lib/dispute-window-row.ts`; unit `area:admin-moderate#1`, note `area-admin-moderate-1.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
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

#[derive(Clone, Debug)]
pub struct Decision<'a> {
    pub severity: Severity,
    pub resolved_by: &'a str,
    pub resolved_at: DbTime,
    pub decision_note: Option<Option<&'a str>>,
}

#[derive(Clone, Debug)]
pub struct TakeDown<'a> {
    pub keep_open: &'a [String],
    pub decide: Option<Decision<'a>>,
}

#[derive(Clone, Debug)]
pub struct TakenDown {
    pub removed: bool,
    pub decided: bool,
    pub held: u64,
}

pub async fn take_down_reported_content(
    app: &Cx,
    report: &str,
    admin: &str,
    o: TakeDown<'_>,
) -> Result<Option<TakenDown>, Error> {
    todo!()
}

pub async fn content_case_token(db: &Db, report: &str) -> Result<Option<String>, DbError> {
    todo!()
}
