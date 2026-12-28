//! `src/lib/openers.ts`; unit `area:messages#2`, note `area-messages-2.md`.
//!
//! Building an opener for a listing is the browser's work and stays in TypeScript. The server needs the finished sentences, so that a
//! message that is exactly one of them is shown in the reader's own language: `contract/one-tap.json`, exported from the TypeScript.
//! The pairs of `src/lib/guest-questions.ts` are its last entries.

use std::sync::LazyLock;

use serde::Deserialize;

/// One sentence in eno's two languages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bilingual {
    pub en: Box<str>,
    pub vi: Box<str>,
}

/// What `quickChatOpener` and `teacherOpener` can answer.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FirstMessages {
    pub item: Bilingual,
    pub job: Bilingual,
    pub person: Bilingual,
    pub school_hire: Bilingual,
    pub school_cover: Bilingual,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OneTap {
    first_message: FirstMessages,
    phrases: Vec<Bilingual>,
}

fn read_texts() -> serde_json::Result<OneTap> {
    serde_json::from_str(include_str!("../../../contract/one-tap.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never served.
static TEXTS: LazyLock<OneTap> = LazyLock::new(|| {
    read_texts().unwrap_or_else(|error| {
        tracing::error!(%error, "one-tap.json");
        OneTap::default()
    })
});

/// `ONE_TAP_PHRASES` of `src/lib/chat-phrases.ts`, in its order: the first messages, the two answers to a job message,
/// `OPENER_TEXTS`, the chips and `GUEST_QUESTION_PAIRS`. A sentence can stand in it more than once; the last one counts.
#[must_use]
pub fn one_tap_phrases() -> &'static [Bilingual] {
    &TEXTS.phrases
}

pub(crate) fn first_messages() -> &'static FirstMessages {
    &TEXTS.first_message
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_texts_are_read() {
        assert_eq!(read_texts().unwrap().phrases.len(), 61);
    }

    #[test]
    fn the_same_sentences_in_the_same_order() {
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/area-messages-2-texts.json"))
                .unwrap();
        let pairs = |name: &str| -> Vec<Bilingual> {
            serde_json::from_value(recorded[name].clone()).unwrap()
        };
        let (openers, guests) = (pairs("openerTexts"), pairs("guestQuestionPairs"));
        let all = one_tap_phrases();
        assert_eq!(all, pairs("oneTapPhrases"));
        // 5 first messages and 2 answers stand before the openers, 8 chips between them and the guest questions.
        assert_eq!(all[7..7 + openers.len()], openers);
        assert_eq!(all[7 + openers.len() + 8..], guests);
    }
}
