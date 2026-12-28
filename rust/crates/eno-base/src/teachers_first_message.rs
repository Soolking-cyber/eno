//! `src/lib/teachers/first-message.ts`; unit `area:messages#2`, note `area-messages-2.md`.
//!
//! The TypeScript takes the caller's language function; here the caller gets both languages and takes its half.

use crate::openers::{Bilingual, first_messages};
use crate::teachers_constants::TEACHER_LISTING_TYPE;

/// The voice of the account that writes: a business speaks as the school, anyone else as a person. The default is the person's,
/// true for a school too: never "we are hiring" in a person's mouth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenerVoice {
    School,
    #[default]
    Person,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TeacherAsk {
    #[default]
    Hire,
    Cover,
}

/// The first words to a teacher. A person has no words for a cover lesson: only the employer holding the work permit asks for one.
#[must_use]
pub fn teacher_opener(ask: TeacherAsk, voice: OpenerVoice) -> &'static Bilingual {
    let texts = first_messages();
    match (voice, ask) {
        (OpenerVoice::Person, _) => &texts.person,
        (OpenerVoice::School, TeacherAsk::Cover) => &texts.school_cover,
        (OpenerVoice::School, TeacherAsk::Hire) => &texts.school_hire,
    }
}

/// The one-tap chat's first message on any listing: a teacher is hired, a job is applied for, anything else is asked after.
#[must_use]
pub fn quick_chat_opener(listing_type: Option<&str>, voice: OpenerVoice) -> &'static Bilingual {
    match listing_type {
        Some(TEACHER_LISTING_TYPE) => teacher_opener(TeacherAsk::Hire, voice),
        Some("job") => &first_messages().job,
        _ => &first_messages().item,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn voice(name: &Value) -> OpenerVoice {
        match name.as_str() {
            Some("school") => OpenerVoice::School,
            Some("person") => OpenerVoice::Person,
            None => OpenerVoice::default(),
            Some(other) => panic!("{other}"),
        }
    }

    #[test]
    fn every_first_message() {
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/area-messages-2-texts.json"))
                .unwrap();
        let answer =
            |case: &Value| -> Bilingual { serde_json::from_value(case[2].clone()).unwrap() };
        let quick = recorded["quickChatOpener"].as_array().unwrap();
        for case in quick {
            let got = quick_chat_opener(case[0].as_str(), voice(&case[1]));
            assert_eq!(*got, answer(case), "{case}");
        }
        let teacher = recorded["teacherOpener"].as_array().unwrap();
        for case in teacher {
            let ask = match case[0].as_str() {
                Some("cover") => TeacherAsk::Cover,
                Some("hire") => TeacherAsk::Hire,
                None => TeacherAsk::default(),
                Some(other) => panic!("{other}"),
            };
            assert_eq!(
                *teacher_opener(ask, voice(&case[1])),
                answer(case),
                "{case}"
            );
        }
        assert_eq!((quick.len(), teacher.len()), (33, 9));
    }
}
