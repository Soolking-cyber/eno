//! `src/lib/classroom/refusal.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use eno_db::DbTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextAtCode {
    WeekLimit,
    DayLimit,
    TestLimit,
}

#[derive(Clone, Debug)]
pub struct NextAtRefusal {
    pub code: NextAtCode,
    pub next_at: DbTime,
}
