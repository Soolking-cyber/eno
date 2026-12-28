//! `src/lib/classroom/session-turn.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.

use crate::pace::VoicePace;
use crate::turn_stream::TurnStream;
use axum::body::Bytes;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::ApiError;
use std::time::Duration;
use uuid::Uuid;

pub const BUSY_MS: i64 = 120_000;

pub const LIVE_TEXT_MAX: usize = 1_000;

pub const TUTOR_BUDGET: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct LiveHeard {
    pub text: String,
    pub ms: f64,
    pub pace: Option<VoicePace>,
}

pub enum TurnResult {
    Silence,
    Answer(TurnStream),
}

pub async fn process_turn(
    app: &Cx,
    session_id: String,
    account_id: Uuid,
    client_turn_id: String,
    wav: Option<Bytes>,
    now: DbTime,
    live: Option<LiveHeard>,
) -> Result<TurnResult, ApiError> {
    todo!()
}
