//! `src/lib/concierge/guards.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.

use crate::i18n_index::SpokenLanguage;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Offer {}

pub fn speakable(s: &str, teacher_turn: bool) -> bool {
    todo!()
}

pub fn spoken_digits(s: &str) -> u32 {
    todo!()
}

pub const PHONE_DIGITS: u32 = 8;

pub fn fixed_line_for(t: &str, lang: SpokenLanguage) -> Option<(&'static str, Option<Offer>)> {
    todo!()
}

pub fn edition_banned(s: &str) -> bool {
    todo!()
}
