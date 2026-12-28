//! The refusals: a post that is refused whole is never matched. ⛔ This never becomes a fact about the job: only the reason is kept.

use eno_core::job_listing::{JobDeny, job_deny_reason};

use super::pattern::{Pattern, Units, before, cut, units};
use super::{DenyReason, Mention, fold_post, patterns as p};

static MENTIONS: [(Mention, &Pattern); 6] = [
    (Mention::Nation, &p::MENTION_NATION),
    (Mention::Country, &p::MENTION_COUNTRY),
    (Mention::Passport, &p::MENTION_PASSPORT),
    (Mention::Gender, &p::MENTION_GENDER),
    (Mention::Age, &p::MENTION_AGE),
    (Mention::Looks, &p::MENTION_LOOKS),
];

/// `demographicMention`: the first person-directed demographic word that the refusals had no form for. Such a post is held, never sent.
pub fn demographic_mention(t: &Units) -> Option<Mention> {
    let s = p::NAMED_THING.blank(t);
    let around = |at: usize, end: usize, n: usize| cut(&s, at.saturating_sub(n), end + n);
    for (name, pattern) in MENTIONS {
        let person = pattern.all(&s).any(|m| match name {
            Mention::Gender => !p::GENDER_OTHER.test(around(m.start(), m.end(), 25)),
            Mention::Age => !p::AGE_OTHER.test(around(m.start(), m.end(), 30)),
            _ => true,
        });
        if person {
            return Some(name);
        }
    }
    None
}

/// `denyReason`, on the text as it was written.
pub fn deny_reason(text: &str) -> Option<DenyReason> {
    if let Some(deny) = job_deny_reason(Some(text)) {
        return Some(match deny {
            JobDeny::Discriminatory => DenyReason::Discriminatory,
            JobDeny::AdultVenue => DenyReason::AdultVenue,
            JobDeny::Fee => DenyReason::Fee,
        });
    }
    let t = &units(&fold_post(text));
    if p::EXCLUSIVE_GENDER.test(t)
        || ((p::VI_GENDER_ASK.test(t) || p::GENDER_ASK.test(t)) && !p::INCLUSIVE_GENDER.test(t))
    {
        return Some(DenyReason::Gender);
    }
    if p::NATIONALITY_ASK.test(t) {
        return Some(DenyReason::Nationality);
    }
    if p::TEACHER_PAYS.test(t) {
        return Some(DenyReason::Fee);
    }
    // An age counts unless the students stand just before it.
    let candidates_age = || {
        p::PERSON_AGE
            .all(t)
            .any(|m| !p::STUDENTS_BEFORE.test(before(t, m.start(), 30)))
    };
    if p::PERSON_ASK.test(t) || candidates_age() {
        return Some(DenyReason::Discriminatory);
    }
    (p::WORK_ABROAD.test(t) && !p::IN_VIETNAM_WORD.test(t)).then_some(DenyReason::NotVietnam)
}
