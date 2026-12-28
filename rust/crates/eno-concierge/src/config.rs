//! `src/lib/concierge/config.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.

use eno_core::cx::Cx;

use eno_db::DbError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Staff,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Evisa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Account,
    Site,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub profile_id: String,
    pub deadline: i64,
    pub started_at: Option<i64>,
    pub budget_key: Option<String>,
    pub reserved: Option<i64>,
}

pub async fn read_concierge_mode(cx: &Cx, fresh: bool, now_ms: i64) -> Mode {
    todo!()
}

pub async fn concierge_open_for(cx: &Cx, profile_id: &str, ua: Option<&str>, fresh: bool) -> bool {
    todo!()
}

pub async fn start_session(
    cx: &Cx,
    profile_id: &str,
    now_ms: i64,
) -> Result<Result<Session, Cap>, DbError> {
    todo!()
}

pub async fn live_session(
    cx: &Cx,
    id: Option<&str>,
    profile_id: &str,
    now_ms: i64,
) -> Option<Session> {
    todo!()
}

pub async fn end_session(cx: &Cx, s: &Session, now_ms: i64) {
    todo!()
}

pub async fn remember_offer(cx: &Cx, session_id: &str) {
    todo!()
}

pub async fn take_offer(cx: &Cx, session_id: &str) -> Option<Offer> {
    todo!()
}
