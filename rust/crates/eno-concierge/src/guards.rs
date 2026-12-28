//! `src/lib/concierge/guards.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! What the voice never says, checked in code before a sentence reaches the speech server, and eno's own fixed line for a person
//! who asks for what eno.vn does not offer. The words are never logged. The expressions are in `rust/contract/concierge-guards.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::{
    copy_rules::{retired_trust_claim, teachers_counsel_word},
    fold::fold,
    phone::contains_phone_number,
    publish_guard::contains_contact_info,
};
use js_compat::text::{nfc, trim};

pub use crate::config::Offer;
use crate::i18n_index::{
    Ask, Js, List, SpokenLanguage, Text, contract, digitize, digitize_runs, i18n_ask,
    i18n_unspeakable, lines_for, strip_invisible,
};

/// VN mobiles and landlines are 10 to 11 digits, hotlines 8.
pub const PHONE_DIGITS: u32 = 8;

struct Patterns {
    edition_banned: Js,
    eno_address: Js,
    web_address: Js,
    domain: Js,
    spoken_domain: Js,
    handle: Js,
    chat_id: Js,
    not_a_phone: List,
    digit_run: Js,
    card: Js,
    visa: List,
    trip: List,
    pay: List,
    not_letter_or_number: Js,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let s = &contract()?.guards;
    Some(Patterns {
        edition_banned: Js::from(&s.edition_banned)?,
        eno_address: Js::from(&s.eno_address)?,
        web_address: Js::from(&s.web_address)?,
        domain: Js::from(&s.domain)?,
        spoken_domain: Js::from(&s.spoken_domain)?,
        handle: Js::from(&s.handle)?,
        chat_id: Js::from(&s.chat_id)?,
        not_a_phone: List::from(&s.not_a_phone)?,
        digit_run: Js::from(&s.digit_run)?,
        card: Js::from(&s.card)?,
        visa: List::from(&s.visa_asks)?,
        trip: List::from(&s.trip_asks)?,
        pay: List::from(&s.pay_asks)?,
        not_letter_or_number: Js::class(r"[^\p{L}\p{N}]+", "u")?,
    })
});

pub(crate) fn warm() {
    LazyLock::force(&PATTERNS);
}

/// The rules of other files that a sentence is held to.
struct Outside<'a> {
    phone: &'a dyn Fn(&str) -> bool,
    contact: &'a dyn Fn(&str) -> bool,
    trust_claim: &'a dyn Fn(&str) -> bool,
    counsel_word: &'a dyn Fn(&str) -> bool,
}

const OUTSIDE: Outside<'static> = Outside {
    phone: &contains_phone_number,
    contact: &contains_contact_info,
    trust_claim: &retired_trust_claim,
    counsel_word: &teachers_counsel_word,
};

impl Patterns {
    fn masked(&self, text: &str) -> Text {
        self.not_a_phone.replace_all(Text::new(text), " # ")
    }

    /// Whether some run of digits in the masked text holds [`PHONE_DIGITS`] or more.
    fn long_digit_run(&self, text: &str) -> bool {
        let masked = self.masked(text);
        self.digit_run
            .all(&masked)
            .into_iter()
            .any(|run| digits(masked.units(run)) >= PHONE_DIGITS)
    }

    fn carries_phone(&self, outside: &Outside, sentence: &str) -> bool {
        (outside.phone)(sentence) || self.long_digit_run(sentence)
    }

    /// An email, a web address other than eno.vn's pages, a chat handle or id, a house number.
    fn carries_contact(&self, outside: &Outside, sentence: &str) -> bool {
        let s = self.eno_address.replace(sentence, "eno");
        let text = Text::new(&s);
        (outside.contact)(&s)
            || [
                &self.web_address,
                &self.domain,
                &self.spoken_domain,
                &self.handle,
                &self.chat_id,
            ]
            .iter()
            .any(|re| re.test(&text))
    }

    fn speakable(&self, outside: &Outside, sentence: &str, teacher_turn: bool) -> bool {
        // NFC first, and no invisible character inside a word.
        let s = strip_invisible(&nfc(sentence));
        if self.carries_phone(outside, &s)
            || self.carries_phone(outside, &digitize(&s))
            || self.carries_contact(outside, &s)
        {
            return false;
        }
        if self.edition_banned.test(&Text::new(&s)) || (outside.trust_claim)(&s) {
            return false;
        }
        if teacher_turn && (outside.counsel_word)(&s) {
            return false;
        }
        !i18n_unspeakable(&s, teacher_turn)
    }

    fn bare_digits(&self, text: &str) -> u32 {
        digits(self.masked(&nfc(text)).all_units())
    }

    /// The transcript as the patterns read it: accents folded, anything but letters and digits one space.
    fn plain(&self, s: &str) -> String {
        trim(&self.not_letter_or_number.replace(&fold(&nfc(s)), " ")).to_owned()
    }

    fn ask(&self, transcript: &str) -> Option<Ask> {
        let t = self.card.replace(&self.plain(transcript), "card");
        if t.is_empty() {
            return i18n_ask(transcript);
        }
        let t = Text::new(&t);
        if self.visa.test(&t) {
            Some(Ask::Visa)
        } else if self.trip.test(&t) {
            Some(Ask::Trip)
        } else if self.pay.test(&t) {
            Some(Ask::Pay)
        } else {
            i18n_ask(transcript)
        }
    }
}

/// ASCII digits, as `\d` counts them.
fn digits(text: &[u16]) -> u32 {
    text.iter()
        .filter(|&&u| (u16::from(b'0')..=u16::from(b'9')).contains(&u))
        .fold(0, |n, _| n + 1)
}

/// May this sentence be voiced? `teacher_turn`: the person is finding a teacher.
#[must_use]
pub fn speakable(s: &str, teacher_turn: bool) -> bool {
    PATTERNS
        .as_ref()
        .is_some_and(|p| p.speakable(&OUTSIDE, s, teacher_turn))
}

/// `bareDigits`: the digits left once prices, year spans and amounts with their currency are masked.
#[must_use]
pub fn bare_digits(text: &str) -> u32 {
    PATTERNS.as_ref().map_or(u32::MAX, |p| p.bare_digits(text))
}

/// `spokenDigits`: the digits a person hears.
#[must_use]
pub fn spoken_digits(s: &str) -> u32 {
    bare_digits(&digitize_runs(s))
}

/// eno's fixed line when the person asks for what eno.vn does not offer, and the offer it may make. Only a visa ask offers one.
#[must_use]
pub fn fixed_line_for(t: &str, lang: SpokenLanguage) -> Option<(&'static str, Option<Offer>)> {
    let kind = PATTERNS.as_ref()?.ask(t)?;
    let lines = lines_for(lang);
    Some(match kind {
        Ask::Visa => (lines.not_offered.as_str(), Some(Offer::Evisa)),
        Ask::Trip => (lines.no_trips.as_str(), None),
        Ask::Pay => (lines.no_payments.as_str(), None),
    })
}

/// `EDITION_BANNED.test`.
#[must_use]
pub fn edition_banned(s: &str) -> bool {
    PATTERNS
        .as_ref()
        .is_none_or(|p| p.edition_banned.test(&Text::new(s)))
}

#[cfg(test)]
#[path = "guards_tests.rs"]
mod tests;
