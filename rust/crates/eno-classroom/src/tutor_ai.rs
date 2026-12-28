//! `src/lib/classroom/tutor-ai.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.

use crate::constants::Strictness;
use crate::limits::AgeBand;
use crate::pace::PaceChange;
use crate::pace::VoicePace;
use crate::plans::PlanFocus;
use futures_util::stream::BoxStream;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Vertex {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Who {}

#[derive(Clone, Debug)]
pub struct HistoryLine {
    pub who: Who,
    pub text: Option<String>,
    pub support: Option<String>,
}

/// The note gives no type for `now`.
#[derive(Clone, Debug)]
pub struct PaceOptions {
    pub now: VoicePace,
    pub slower: bool,
    pub faster: bool,
}

#[derive(Clone, Debug)]
pub struct TutorContext {
    pub avatar_name: String,
    pub persona: String,
    pub level: String,
    pub band: AgeBand,
    pub strictness: Strictness,
    pub focus_note: PlanFocus,
    pub plan_brief: PlanFocus,
    pub focus: PlanFocus,
    pub working_on: Vec<String>,
    pub history: Vec<HistoryLine>,
    pub learner_text: f64,
    pub seconds_left: f64,
    pub drill_left: Vec<String>,
    pub pace: PaceOptions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeardAs {
    pub heard: String,
    pub meant: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorReply {
    pub reply: String,
    pub support: Option<String>,
    pub hint: String,
    pub hint_vi: String,
    pub expect: Option<String>,
    pub heard_as: Vec<HeardAs>,
    pub safety: bool,
    pub pace: Option<PaceChange>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TutorEvent {
    Safety {
        harm: bool,
    },
    Pace {
        change: PaceChange,
    },
    Say {
        text: String,
        vi: bool,
        help: bool,
    },
    Spoken {
        expect: Option<String>,
    },
    Final {
        reply: TutorReply,
        model: String,
        calls: u32,
    },
}

#[derive(Clone, Debug)]
pub struct BrainError {
    pub message: &'static str,
    pub calls: Option<u32>,
    pub safety: bool,
    pub status: Option<u16>,
}

pub fn support_limits(level: &str, band: &AgeBand) -> (usize, usize) {
    todo!()
}

pub fn accept_tutor_reply(v: &Value, band: &AgeBand, level: &str) -> Option<TutorReply> {
    todo!()
}

pub fn tutor_turn_stream(
    ai: Option<Vertex>,
    c: TutorContext,
    cancel: CancellationToken,
) -> BoxStream<'static, Result<TutorEvent, BrainError>> {
    todo!()
}

pub fn warm_tutor_brain() {
    todo!()
}

pub const HEDGE_FIRST_MS: u64 = 2500;

pub fn hedged_deltas<E>(
    make: impl FnMut(CancellationToken) -> BoxStream<'static, Result<String, E>>,
    hedge: Duration,
    outer: CancellationToken,
) -> BoxStream<'static, Result<String, E>> {
    todo!()
}
