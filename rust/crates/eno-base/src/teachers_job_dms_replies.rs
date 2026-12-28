//! `src/lib/teachers/job-dms/replies.ts`; unit `shared:lib/teachers/job-dms#3`, note `shared-lib_teachers_job-dms-3.md`.
//!
//! How the server reads a teacher's reply to the jobs desk: stop, go on, or perhaps a stop. The browser has its own copy (the chips and
//! the thread page), so both are held to the same recorded answers.
//!
//! Every phrase here was argued over with real sentences: change one only together with the TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{nfc, to_lower_case, trim};
use regress::Regex;

use crate::fold::fold;

/// What a chip in the thread sends, in the teacher's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChipTexts {
    pub en: &'static str,
    pub vi: &'static str,
}

/// Read as a withdrawal.
pub const JOB_DM_STOP_TEXTS: ChipTexts = ChipTexts {
    en: "Stop job messages",
    vi: "Dừng tin nhắn việc làm",
};
/// Any reply lets the desk write again; this one says so, and lifts a pause.
pub const JOB_DM_KEEP_TEXTS: ChipTexts = ChipTexts {
    en: "Keep sending jobs",
    vi: "Gửi tiếp việc làm",
};

impl ChipTexts {
    fn is(self, folded: &str) -> bool {
        folded == fold(self.en) || folded == fold(self.vi)
    }
}

/// A longer reply is a stop only when it opens with the word.
const SHORT_REPLY: usize = 60;
/// "Turn it off" means the messages only in a reply this short.
const VERY_SHORT_REPLY: usize = 40;

/// Read on [`folded`].
const KEEP: [&str; 2] = [
    r"^(please |yes |ok |okay )?(keep|continue|carry on|resume) (sending|send)( (me|us))?( (jobs?|job messages?|them|these|please|pls|thanks|thank you))*$",
    r"^(vui long |xin |cu )?gui tiep( (viec lam|cho (toi|minh|em)|nhe|nha|a|giup|giup minh))*$",
];

/// The opening of a long reply, with its marks: the word as a sentence of its own. "Stop, I meant job 3 …" is none; with a particle
/// ("Dừng lại nhé, …", a request) a comma ends it too.
const STOP_OPENING: [&str; 3] = [
    r"^(stop|unsubscribe)( (please|pls|now|it|this|these|them|thanks|thank you))*\s*([.!]|$)",
    r"^(dừng lại|ngừng lại|hủy đăng ký|huỷ đăng ký|dừng|ngừng)( (nhé|nha|ạ|đi|giúp|giùm|giúp mình))+\s*([.!,]|$)",
    r"^(dừng lại|ngừng lại|hủy đăng ký|huỷ đăng ký|dừng|ngừng)\s*([.!]|$)",
];

/// A short reply, with its marks. ⛔ Without them "dừng" (stop) is "đúng" (right) or the name Dũng, "hủy" the name Huy, and "đừng gửi"
/// (do not send) "Dũng gửi".
const STOP_TYPED: [&str; 2] = [
    r"^(xin )?(dừng|hủy|huỷ)( (lại|gửi|nhé|nha|ạ|giúp|giúp mình|giùm|tin nhắn|việc làm|đăng ký|nhắn))*$",
    r"^(xin )?đừng (gửi|nhắn)( (nữa|tin|tin nhắn|việc|việc làm|nhé|nha|ạ|cho mình|cho tôi|cho em))*$",
];

/// A short reply, [`folded`]. Always the whole of it: "Stop teaching kids, I prefer adults" is no stop, and "không nhận" alone declines
/// one lesson.
const STOP_FOLDED: [&str; 4] = [
    r"^(please )?(stop|unsubscribe|no more|ngung( gui| nhan)?|dung (lai|gui|nhan|tin nhan)|huy dang ky)( (it|this|these|them|please|pls|thanks|thank you|messages?|job messages?|jobs?|tin nhan( viec lam)?|nhe|giup|giup minh|nha))*$",
    r"^(please |pls |kindly )?(stop|unsubscribe|opt out)( (sending|messaging|texting|contacting))?( (me|us))?( (jobs?|job messages?|these|this|them|messages?|now|please|pls|thanks|thank you|any more|anymore|again))*$",
    r"^(please |pls )?(do not|don t|dont) (send|message|text|contact)( (me|us))?( (jobs?|job messages?|these|this|them|messages?|any more|anymore|again|please|thanks|thank you))*$",
    r"^(xin |vui long )?(khong|ko|k) (nhan|muon nhan)( (tin|viec|viec lam))?( (tin nhan|nua|them))( (nua|them|a|nhe|nha|cam on|tin nhan))*$",
];

// From here on: what may be a stop.

/// The messages by name, or "them/these/those"; never a bare "it/this", which in a long reply is a phone or a projector.
const MSGS: &str = "(them|these|those|(the |these |those |my |your |all |all the |all these |all those |all your |all my |all of the |all of these |all of those |all of your |all of my |eno |eno s )?(job |eno )?(messages|alerts|offers|notifications|texts|emails|dms|updates))";
const NOT_A_SUBJECT: &str = r"(?<!\b(you|u|they|it|eno|why|who|which|that) )";
const DONT: &str = "(please )?((don t|do not|dont)( ever| you dare)?|never( ever)?)";

/// A wish to go on: "please don't stop the job alerts", "why did you stop …?", "I hope you won't stop them".
fn keep_asks() -> String {
    [
        format!(r"{NOT_A_SUBJECT}\b{DONT} stop (the|these|sending|your|them)\b"),
        format!(
            r"{NOT_A_SUBJECT}\b{DONT} (turn|switch|shut) (off ({MSGS}|it|this)|({MSGS}|it|this) off)\b"
        ),
        r"\bwhy (did|would|have) you (stop|stopped)\b".to_owned(),
        r"\b(hope|wish) (that )?(you |eno )?(won t|will not|don t|do not|never) (ever )?stop\b"
            .to_owned(),
    ]
    .join("|")
}

/// A threat or a complaint about these messages. It leaves every "stop" where it is.
const THREATS: [&str; 2] = [
    r"\b(report|block|sue)(ed|ing)? (you|this|these|it|eno|your)\b|\b(police|lawyer|harass\w*)\b",
    r"(?<!\b(aren t|are not|isn t|is not|not|never|no|any) )\b(complain\w*|spam(my|ming|med)?)\b",
];

/// Taken out one after another before the rest is read: what is about a lesson, a school or what the teacher sends.
const NOT_ABOUT_US: [&str; 6] = [
    r"\bbus stop\b|\bstop by\b|\bstop (teaching|working|doing)\b|\b(never|didn t|did not|doesn t|does not|don t|do not) (text|message|reply|answer|call|write|email)s? (me )?back\b",
    r"\bstop (sending|applying|messaging|contacting|emailing) (cvs?|resumes?|applications?|my|to (schools?|centres?|centers?|them|employers?))\b",
    r"\b(stop|do not|don t|dont) (sending|send|messaging|message|texting|text|emailing|email) me (the|your|an?|that|this|my) (address|link|cv|details|location|map|number|phone|email|info|form|contract|schedule)\b",
    r"\bno more (\w+ )?(messages|texts|replies|news) from\b",
    r"\bremove me from (the|this|that|your) (shortlist|interview|application|class|schedule|roster|timetable|group chat)\b",
    r"\bopt (me )?out of (nights?|weekends?|mornings?|evenings?|afternoons?|the (night|weekend|morning|evening|afternoon))\b",
];

/// Any of these in what is left may be a stop.
fn opt_outs() -> Vec<String> {
    let mut all: Vec<String> = [
        r"\bstop (sending|messaging|texting|contacting|emailing) ((me|us)\b|(these|this|the|your|any|all)( job)? (messages|alerts|offers|jobs|texts|emails)\b)",
        r"\bstop (the|these|this|your|all|any)( job)? (messages|alerts|offers|texts|emails|notifications)\b",
        r"\b(did|have|has) (you|eno) (stop|stopped) (sending|messaging|texting|contacting|emailing|the|these|this|your|all|any)\b",
        r"\b(unsubscribe|opt (me )?out|remove me|delete me|take me off|leave me alone|no longer interested|(revoke|withdraw) (my )?consent|do not consent|don t consent)\b",
        r"\bno more (job |of )?(these |this |your )?(messages|jobs|alerts|offers|texts)\b",
        r"\b(don t|do not|dont) (want|wish|need) (to (receive|get) )?(these|this|your|any|the|job)( job)? (messages|jobs|alerts|offers|texts)\b",
        r"\b(no|any) (further|more) (contact|messages|texts)\b|\b(don t|do not|dont) (want|wish) (to be )?contact(ed)?\b",
        r"\b(do not|don t|dont|never) ((continue|keep) )?(send|message|text|contact|email|spam)(ing)? (me|us)\b",
    ]
    .map(str::to_owned)
    .into();
    all.push(format!(
        r"\b(keep|leave) {MSGS}( switched| turned)? (stopped|off)\b"
    ));
    all.push(format!(r"\b(turn|switch|shut) ({MSGS} off|off {MSGS})\b"));
    all
}

/// Only in a [`VERY_SHORT_REPLY`].
const TURN_IT_OFF: &str =
    r"\b(turn|switch|shut) (it|this) off\b|\b(turn|switch|shut) off (it|this)\b";
/// Both in the whole reply: it is about one job. Never a bare "applied" or "interview".
const ABOUT_A_JOB: [&str; 2] = [
    r"\bjob \d+\b",
    r"\b(send|details|address|link|info|location|meant|still (open|available)|apply|applying)\b",
];
/// Not when the reply is about one job.
const WEAK_OPT_OUTS: [&str; 2] = [
    r"\bstop\b[^.!?]{0,40}\b(message|messages|messaging|texting|sending|send|jobs?|job (messages|alerts|offers)|alerts?|offers?|these|this|them|it|contacting|emails?|notifications?)\b",
    r"\b(never|did not|didn t|didnt) (consent|consented|agree|agreed|sign up|signed up|opt in|opted in|ask for|asked for)\b",
];
/// The same, read on the whole reply.
const OPENS_WITH_STOP: &str = r"^(?!stop (by|at)\b)(stop|unsubscribe)\b";
/// "Not interested" is as often about one job, so not beside a wish to go on.
const NOT_INTERESTED: &str = r"\bnot interested (in (these|this|your|the) (messages|jobs|job messages|offers)|any ?more|at all|thanks|thank you)\b";
const GO_ON: &str = r"\b(keep|continue|please do) (sending|send)\b";
const NOT_GO_ON: &str = r"\b(do not|don t|dont|never|why do you|why are you|stop) (keep|continue)";

/// With its marks. ⚠️ `\b` knows ASCII letters only, hence the look behind. "Thôi gửi CV cho trường đó" is the teacher's own sending.
const VIETNAMESE_TYPED: &str = r"(?<![\p{L}\p{N}])((đừng|ngừng|dừng) (gửi|nhắn)|thôi (gửi|nhắn) (tin|cho (tôi|mình|em))|không (muốn )?nhận (thêm |tin nhắn |tin |việc làm |việc )?nữa|(hủy|huỷ) đăng ký|không (muốn|cần) nhận (tin nhắn|tin|việc))";
/// [`folded`], where the words are not also names. "Ko nhan tin lai" is "did not text back".
const VIETNAMESE_FOLDED: &str = r"\b(ngung (gui|nhan)|huy dang ky|khong muon nhan|(khong|ko) nhan (tin nhan |tin |viec lam )?nua)\b";

struct Patterns {
    letters: Regex,
    keep: Vec<Regex>,
    stop_opening: Vec<Regex>,
    stop_typed: Vec<Regex>,
    stop_folded: Vec<Regex>,
    keep_asks: Regex,
    threats: Vec<Regex>,
    not_about_us: Vec<Regex>,
    opt_outs: Vec<Regex>,
    turn_it_off: Regex,
    about_a_job: Vec<Regex>,
    weak_opt_outs: Vec<Regex>,
    opens_with_stop: Regex,
    not_interested: Regex,
    go_on: Regex,
    not_go_on: Regex,
    vietnamese_typed: Regex,
    vietnamese_folded: Regex,
}

/// `None` only if a pattern does not compile, and a test says they do. Every reply is then perhaps a stop, which costs a pause.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    fn all<S: AsRef<str>>(sources: &[S]) -> Option<Vec<Regex>> {
        sources.iter().map(|s| one(s.as_ref())).collect()
    }
    fn one(source: &str) -> Option<Regex> {
        Regex::with_flags(source, "u").ok()
    }
    Some(Patterns {
        letters: one(r"[^\p{L}\p{N} ]")?,
        keep: all(&KEEP)?,
        stop_opening: all(&STOP_OPENING)?,
        stop_typed: all(&STOP_TYPED)?,
        stop_folded: all(&STOP_FOLDED)?,
        keep_asks: one(&keep_asks())?,
        threats: all(&THREATS)?,
        not_about_us: all(&NOT_ABOUT_US)?,
        opt_outs: all(&opt_outs())?,
        turn_it_off: one(TURN_IT_OFF)?,
        about_a_job: all(&ABOUT_A_JOB)?,
        weak_opt_outs: all(&WEAK_OPT_OUTS)?,
        opens_with_stop: one(OPENS_WITH_STOP)?,
        not_interested: one(NOT_INTERESTED)?,
        go_on: one(GO_ON)?,
        not_go_on: one(NOT_GO_ON)?,
        vietnamese_typed: one(VIETNAMESE_TYPED)?,
        vietnamese_folded: one(VIETNAMESE_FOLDED)?,
    })
});

fn finds(re: &Regex, s: &str) -> bool {
    re.find(s).is_some()
}

fn any(list: &[Regex], s: &str) -> bool {
    list.iter().any(|re| finds(re, s))
}

fn words(s: &str) -> String {
    let words: Vec<&str> = s.split(' ').filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// Words of `a-z` and `0-9` with one space between them; an apostrophe is a space too: "don t".
fn folded(text: &str) -> String {
    let known = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    words(&fold(text).replace(|c| !known(c), " "))
}

/// As typed, in lower case.
fn typed(text: &str) -> String {
    to_lower_case(&nfc(text))
}

/// The teacher asks to go on: the chip, or the same in other words.
#[must_use]
pub fn is_keep_reply(s: &str) -> bool {
    let t = folded(s);
    JOB_DM_KEEP_TEXTS.is(&t) || PATTERNS.as_ref().is_some_and(|p| any(&p.keep, &t))
}

/// The teacher asks to stop: the chip, a short reply that says nothing else, or a long one that opens with the word as a sentence of its
/// own. This withdraws the consent, so it is narrow; the rest is for [`may_be_opt_out`].
#[must_use]
pub fn is_stop_reply(s: &str) -> bool {
    PATTERNS
        .as_ref()
        .is_some_and(|p| is_stop(p, &folded(s), &typed(s)))
}

fn is_stop(p: &Patterns, t: &str, typed: &str) -> bool {
    if t.is_empty() {
        return false;
    }
    if t.len() > SHORT_REPLY {
        return any(&p.stop_opening, trim(typed));
    }
    JOB_DM_STOP_TEXTS.is(t)
        || any(&p.stop_folded, t)
        || any(&p.stop_typed, &words(&p.letters.replace_all(typed, " ")))
}

/// The reply may ask to stop: broad on purpose, because a miss is the costly error. The teacher gets nothing more until somebody of the
/// team has answered.
///
/// The patterns have no limit of steps; the chat takes no message above 2,000 characters.
#[must_use]
pub fn may_be_opt_out(s: &str) -> bool {
    let t = folded(s);
    if t.is_empty() {
        return false;
    }
    let Some(p) = PATTERNS.as_ref() else {
        return true;
    };
    let typed = typed(s);
    is_stop(p, &t, &typed) || long_opt_out(p, &t, &typed)
}

fn long_opt_out(p: &Patterns, t: &str, typed: &str) -> bool {
    let mut left = t.to_owned();
    if !any(&p.threats, t) {
        left = p.keep_asks.replace_all(&left, " ");
    }
    for re in &p.not_about_us {
        left = re.replace_all(&left, " ");
    }
    let about_a_job = || p.about_a_job.iter().all(|re| finds(re, t));
    let goes_on = || finds(&p.go_on, t) && !finds(&p.not_go_on, t);
    any(&p.opt_outs, &left)
        || (t.len() <= VERY_SHORT_REPLY && finds(&p.turn_it_off, &left))
        || ((any(&p.weak_opt_outs, &left) || finds(&p.opens_with_stop, t)) && !about_a_job())
        || (finds(&p.not_interested, &left) && !goes_on())
        || finds(&p.vietnamese_typed, typed)
        || finds(&p.vietnamese_folded, t)
}

#[cfg(test)]
#[path = "teachers_job_dms_replies_tests.rs"]
mod tests;
