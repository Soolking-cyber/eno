//! `src/lib/concierge/turn.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.

use eno_base::i18n_langs::Language;
use eno_classroom::turn_stream::Speaker;
use eno_classroom::turn_stream::TurnLine;
use futures_util::stream::BoxStream;
use serde_json::Value;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Role {}

pub const LOOKING_PAD_S: f64 = 2.2;

pub const ANSWER_DEADLINE_MS: u64 = 10_000;

#[derive(Clone, Debug)]
pub enum ConciergeLine {
    Turn(TurnLine),
    Go {
        href: String,
        label: String,
        closes: bool,
    },
    Chips {
        chips: Vec<String>,
    },
    Bye,
}

#[derive(Clone, Debug)]
pub struct HistoryItem {
    pub role: Role,
    pub text: String,
}

/// The note gives no type for `history`, `deps`.
pub struct ConciergeArgs {
    pub transcript: String,
    pub history: Value,
    pub page: Option<crate::page_state::PageState>,
    pub lang: Language,
    pub speak: Option<Arc<dyn Speaker>>,
    pub accepted_offer: bool,
    pub hidden: Vec<String>,
    pub kyc_hidden: bool,
    pub on_offer: Option<Box<dyn FnOnce() + Send>>,
    pub answer_ms: Option<u64>,
    pub deps: String,
}

/// The note gives no type for `stop`.
pub struct ConciergeStream {
    pub lines: BoxStream<'static, ConciergeLine>,
    pub stop: JoinHandle<()>,
    pub done: JoinHandle<()>,
}

pub fn concierge_turn(a: ConciergeArgs) -> ConciergeStream {
    todo!()
}
