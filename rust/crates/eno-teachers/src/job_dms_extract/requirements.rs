//! What a post requires or prefers of the teacher, and the ages it teaches.

use js_compat::number::from_text;

use super::pattern::{Pattern, Units, after, before, cut, group};
use super::{Need, Requirements, patterns as p};

/// Where the clauses of a text break, looked for once: every mention and every figure asks for its clause.
pub struct Clauses {
    breaks: Vec<(usize, usize)>,
    len: usize,
}

impl Clauses {
    pub fn of(t: &Units) -> Self {
        let breaks = p::CLAUSE_BREAK.all(t).map(|m| (m.start(), m.end()));
        Self {
            breaks: breaks.collect(),
            len: t.len(),
        }
    }

    /// `clauseAround`: the clause a match sits in: a sentence, a list item, a part between commas. Never the whole post.
    pub fn around(&self, at: usize, end: usize) -> (usize, usize) {
        let ahead = self.breaks.partition_point(|(start, _)| *start < at);
        let next = self.breaks.partition_point(|(start, _)| *start < end);
        let from = ahead.checked_sub(1).and_then(|i| self.breaks.get(i));
        let to = self.breaks.get(next.max(ahead));
        (
            from.map_or(0, |(_, after)| *after),
            to.map_or(self.len, |(start, _)| *start),
        )
    }
}

/// The words of preference and requirement, clause by clause. The clause read last is kept: one can hold hundreds of mentions.
struct Cues<'t> {
    /// The text in which they are looked for, with the positions of the post.
    text: &'t Units,
    clauses: &'t Clauses,
    clause: Option<(usize, usize)>,
    preferred: Vec<(usize, usize)>,
    required: Vec<(usize, usize)>,
}

impl<'t> Cues<'t> {
    fn new(text: &'t Units, clauses: &'t Clauses) -> Self {
        Self {
            text,
            clauses,
            clause: None,
            preferred: Vec::new(),
            required: Vec::new(),
        }
    }

    /// How far the nearest word of preference and of requirement are from a mention, in its clause.
    fn distances(&mut self, at: usize, end: usize) -> (Option<usize>, Option<usize>) {
        let clause = self.clauses.around(at, end);
        if self.clause != Some(clause) {
            let (from, to) = clause;
            let words = |word: &Pattern| {
                word.all(cut(self.text, from, to))
                    .map(|m| (from + m.start(), from + m.end()))
                    .collect()
            };
            (self.preferred, self.required) = (words(&p::PREFERRED), words(&p::REQUIRED));
            self.clause = Some(clause);
        }
        let nearest = |words: &[(usize, usize)]| {
            words
                .iter()
                .map(|&(i, j)| {
                    if j <= at {
                        at - j
                    } else {
                        i.saturating_sub(end)
                    }
                })
                .min()
        };
        (nearest(&self.preferred), nearest(&self.required))
    }
}

/// What one mention's clause says of it. `within`: how near a word of preference must stand to count. The negations always read `t`.
fn mention_need(t: &Units, at: usize, end: usize, within: usize, cues: &mut Cues<'_>) -> Need {
    // "TEFL not required", "we provide free TEFL training": the post does not ask for it.
    let (ahead, next) = (before(t, at, 40), after(t, end, 40));
    if p::NEGATED_BEFORE.test(ahead)
        || p::NEGATED_AFTER.test(next)
        || p::PROVIDED_BEFORE.test(ahead)
        || p::PROVIDED_AFTER.test(next)
    {
        return Need::None;
    }
    let (preferred, required) = cues.distances(at, end);
    let preferred = preferred.filter(|d| *d <= within);
    if preferred.is_some_and(|near| required.is_none_or(|r| near < r)) {
        Need::Preferred
    } else {
        Need::Required
    }
}

/// Every mention counts and a required one wins.
fn strongest(needs: impl Iterator<Item = Need>) -> Need {
    let mut out = Need::None;
    for need in needs {
        match need {
            Need::Required => return need,
            Need::Preferred => out = need,
            Need::None => {}
        }
    }
    out
}

fn need(
    t: &Units,
    clauses: &Clauses,
    pattern: &Pattern,
    skip: impl Fn(usize, usize) -> bool,
) -> Need {
    let mut cues = Cues::new(t, clauses);
    strongest(
        pattern
            .all(t)
            .filter(|m| !skip(m.start(), m.end()))
            .map(|m| mention_need(t, m.start(), m.end(), usize::MAX, &mut cues)),
    )
}

/// The least years of experience that a hard mention asks, at most 20.
fn read_min_years(t: &Units, clauses: &Clauses) -> Option<u8> {
    // "(secondary preferred)" prefers something of its own, not the years before it. Blanked, the positions stay.
    let plain = p::ASIDE.replace(t, |aside| {
        if p::BARE_PREFERENCE.test(aside) {
            aside.to_vec()
        } else {
            vec![u16::from(b' '); aside.len()]
        }
    });
    let mut cues = Cues::new(&plain, clauses);
    p::MIN_YEARS
        .all(t)
        .filter_map(|m| {
            let at = m.start();
            let years = from_text(&group(t, &m, 2)?);
            let mut ahead = before(t, at, 40).to_vec();
            let whole = cut(t, at, m.end());
            if let Some(quantifier) = p::QUANTIFIER.first(whole) {
                ahead.extend_from_slice(cut(whole, 0, quantifier.end()));
            }
            let (from, _) = clauses.around(at, at);
            let asks = || p::REQUIREMENTS_WORD.test(cut(t, from, at));
            // The writer's own years, or a school's history.
            let own = || {
                p::OWN_YEARS.test(&ahead)
                    || p::SCHOOL_WITH.test(&ahead)
                    || (years >= 8.0 && p::WITH_OVER.test(&ahead))
            };
            if p::AGED_BEFORE.test(&ahead) || (own() && !asks()) {
                return None;
            }
            match mention_need(t, at, m.end(), usize::MAX, &mut cues) {
                Need::Required => {}
                Need::Preferred if m.group(1).is_some() => {}
                _ => return None,
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "two digits, at most 20"
            )]
            Some(years.min(20.0) as u8)
        })
        .min()
}

/// An English certificate at C1 or C2 asked of the teacher, never the level of a course.
fn read_proficiency(t: &Units, clauses: &Clauses) -> Need {
    let mut cues = Cues::new(t, clauses);
    // A clause can hold many levels and is read once for them all.
    let mut read = None;
    let mut asks = |(from, to)| match read {
        Some((clause, asks)) if clause == (from, to) => asks,
        _ => {
            let clause = cut(t, from, to);
            let asked = p::CERTIFICATE_WORD.test(clause)
                || (p::ENGLISH_WORD.test(clause) && p::ASKING_WORD.test(clause));
            let asks = asked && !p::LOWER_LEVEL.test(clause);
            read = Some(((from, to), asks));
            asks
        }
    };
    strongest(p::C1_LEVEL.all(t).filter_map(|m| {
        let (at, end) = (m.start(), m.end());
        if !asks(clauses.around(at, end))
            || !p::LEVEL_NEAR.test(cut(t, at.saturating_sub(30), end + 30))
            || p::BUILDING_BEFORE.test(before(t, at, 12))
            || p::COURSE_BEFORE.test(before(t, at, 40))
            || p::TEACH_BEFORE.test(before(t, at, 20))
            || p::COURSE_AFTER.test(after(t, end, 30))
        {
            return None;
        }
        // "Teachers with C1 English are welcome" offers.
        Some(if p::WELCOME_AFTER.test(after(t, end, 45)) {
            Need::Preferred
        } else {
            mention_need(t, at, end, 30, &mut cues)
        })
    }))
}

/// Whether the degree is one that students hold or pursue: the noun nearest before it, in its clause, is a student's.
fn students_degree(t: &Units, clauses: &Clauses, at: usize, end: usize) -> bool {
    if p::REQUIRED_AFTER.test(after(t, end, 24)) {
        return false;
    }
    let (from, _) = clauses.around(at, end);
    let ahead = cut(t, from.max(at.saturating_sub(40)), at);
    let last = |noun: &Pattern| noun.all(ahead).last().map(|m| m.start());
    let Some(student) = last(&p::STUDENT_NOUN) else {
        return false;
    };
    last(&p::APPLICANT_NOUN).is_none_or(|applicant| student > applicant)
        && !p::HEADING_WORD.test(cut(ahead, student, ahead.len()))
}

/// `readRequirements`. Any mention of non-natives, other than shutting them out, means that the post takes them.
pub fn read_requirements(t: &Units, clauses: &Clauses) -> Requirements {
    let open_to_all = !p::NON_NATIVE_SHUT.test(t)
        && (p::NON_NATIVE.test(t) || p::NATIVE_NOT_NEEDED.test(t) || p::NATIVE_OR_OTHER.test(t));
    let every = |_, _| false;
    Requirements {
        native: if open_to_all {
            Need::None
        } else {
            need(t, clauses, &p::NATIVE_ASK, every)
        },
        degree: need(t, clauses, &p::DEGREE_ASK, |at, end| {
            students_degree(t, clauses, at, end)
        }),
        tefl: need(t, clauses, &p::TEFL_ASK, every),
        min_years: read_min_years(t, clauses),
        proficiency: Some(read_proficiency(t, clauses)),
        in_vietnam: p::MUST_BE_IN_VIETNAM.test(t),
        abroad_ok: p::ABROAD_OK.test(t),
    }
}

/// `readAgeGroups`: the students' ages, from a range or from the word of a stage. Staff's own children are a benefit.
pub fn read_age_groups(t: &Units) -> Vec<String> {
    let t = &p::STAFF_CHILDREN.blank(t);
    let digit = |unit: &u16| (u16::from(b'0')..=u16::from(b'9')).contains(unit);
    let (mut kids, mut teens, mut adults) = (false, false, false);
    for m in p::AGE_RANGE.all(t) {
        let words = cut(t, m.start(), m.end()).iter().position(digit);
        let figure = m.start() + words.unwrap_or(0);
        if !p::STUDENT_WORD.test(cut(t, m.start().saturating_sub(40), figure)) {
            continue;
        }
        let number = |a, b| {
            let words = group(t, &m, a).or_else(|| group(t, &m, b));
            words.map_or(f64::NAN, |s| from_text(&s))
        };
        let (lo, hi) = (number(1, 3), number(2, 4));
        if lo > hi || hi > 80.0 {
            continue;
        }
        kids |= lo <= 11.0;
        teens |= lo <= 17.0 && hi >= 13.0;
        adults |= hi >= 20.0 || lo >= 18.0;
    }
    [
        (kids || p::KIDS_WORD.test(t), "kids"),
        (teens || p::TEENS_WORD.test(t), "teens"),
        (adults || p::ADULTS_WORD.test(t), "adults"),
    ]
    .into_iter()
    .filter(|(taught, _)| *taught)
    .map(|(_, group)| group.to_owned())
    .collect()
}
