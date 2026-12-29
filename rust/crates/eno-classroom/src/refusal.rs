//! `src/lib/classroom/refusal.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! A refusal that says when the learner may practise again. The session routes answer it as `{ error, nextAt }` with 409.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;

use crate::constants::words;
use crate::limits::StartRefusal;

words! {
    NextAtCode { WeekLimit = "week_limit", DayLimit = "day_limit", TestLimit = "test_limit" }
}

impl From<StartRefusal> for NextAtCode {
    fn from(refusal: StartRefusal) -> Self {
        match refusal {
            StartRefusal::WeekLimit => Self::WeekLimit,
            StartRefusal::DayLimit => Self::DayLimit,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", code.as_str())]
pub struct NextAtRefusal {
    pub code: NextAtCode,
    pub next_at: DbTime,
}
