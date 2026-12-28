//! `src/lib/reported-content.ts`; unit `gap-lib#5`, note `gap-lib-5.md`.

use eno_base::log::Severity;
use eno_base::reported_content_pointer::ContentKind;
use eno_core::cx::Cx;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_trust::dispute_window_row::TakeDown;
use eno_trust::dispute_window_row::TakenDown;
use std::borrow::Cow;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub struct ReportedContent {
    pub kind: ContentKind,
    pub id: String,
    pub description: String,
    pub href: Option<String>,
    pub present: bool,
    pub author_profile_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ContentReport {
    Created(String),
    Duplicate(String),
    Suppressed,
    NotFound,
    CannotReportSelf,
}

pub async fn file_content_report(
    app: &Cx,
    reporter: Uuid,
    strikes: i32,
    kind: ContentKind,
    id: &str,
    reason: &str,
    detail: Option<&str>,
) -> Result<ContentReport, DbError> {
    todo!()
}

/// The token; the caller builds the EXISTS test (1.4). None = not a content case.
pub async fn content_case_token(db: &Db, report: &str) -> Result<Option<String>, DbError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Decision<'a> {
    pub severity: Severity,
    pub resolved_by: &'a str,
    pub resolved_at: DbTime,
    pub decision_note: Option<Option<&'a str>>,
}

pub async fn take_down_reported_content(
    app: &Cx,
    report: &str,
    admin: &str,
    o: TakeDown<'_>,
) -> Result<Option<TakenDown>, DbError> {
    todo!()
}

pub fn review_removal_note(
    review: &str,
    conversation: Option<&str>,
    report: &str,
    admin: &str,
) -> String {
    todo!()
}

pub fn removed_review_conversation_needle(conversation: &str) -> String {
    todo!()
}

pub fn clip(s: &str) -> Cow<'_, str> {
    todo!()
}

pub fn review_pointer(id: &str, shop: &str, rating: i32, author: &str, text: &str) -> String {
    todo!()
}
