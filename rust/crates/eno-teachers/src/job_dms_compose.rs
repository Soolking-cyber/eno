//! `src/lib/teachers/job-dms/compose.ts`; unit `shared:lib/teachers/job-dms#1`, note `shared-lib_teachers_job-dms-1.md`.
//!
//! The text of a job message, in English only.
//!
//! ⛔ eno's own words: a post is never quoted, each job is a line made of the facts that were read, so nothing a poster wrote reaches a
//! teacher through eno's account. The one exception is the "How to apply" line, which the team wrote. ⛔ No visa wording on eno.vn: a job
//! that would bring some is left out. ⛔ Every message says that it was matched automatically and how to stop it.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::fold::fold;
use eno_base::teachers_places::{HCMC, place_label};
use eno_base::vnd::{MoneyLocale, compact_vnd, format_money_full};
use js_compat::text::{is_space, to_upper_case, trim, utf16_len, utf16_truncate};
use regress::Regex;

use crate::job_dms_extract::{Employment, Need, Pay, PayUnit, Requirements};
use crate::job_dms_gates::specific_places;
use crate::job_dms_ingest::mask_contacts;
use crate::match_emails::is_visa_worded;

/// One job of a message, in eno's words.
#[derive(Clone, Debug)]
pub struct DmItem {
    /// `post:…` or `listing:…`.
    pub key: String,
    pub title: String,
    pub when: Option<String>,
    pub pay: Option<String>,
    pub asks: Vec<String>,
    pub source: String,
    pub link: Option<String>,
    pub apply: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmKind {
    Jobs,
    Cover,
}

impl DmKind {
    /// As `TeacherJobDm.kind` has it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Jobs => "jobs",
            Self::Cover => "cover",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSource {
    Fb,
    Linkedin,
    Intake,
    /// A listing of our own.
    Eno,
}

/// In UTF-16 units, as all lengths here.
const LONGEST_MESSAGE: usize = 1900;
const LONGEST_NAME: usize = 30;
const LONGEST_GROUP: usize = 60;
const LONGEST_APPLY: usize = 200;

/// Visa and permit words as a link or a squashed name runs them together: `/groups/workpermitteachersvn/`.
const VISA_SLUGS: [&str; 10] = [
    "visa",
    "thithuc",
    "workpermit",
    "giayphep",
    "laodong",
    "tamtru",
    "residencecard",
    "residence",
    "immigration",
    "xuatnhapcanh",
];

fn has_visa_slug(text: &str) -> bool {
    let mut letters = fold(text);
    letters.retain(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    VISA_SLUGS.iter().any(|word| letters.contains(word))
}

fn has(list: &[String], value: &str) -> bool {
    list.iter().any(|v| v == value)
}

/// "Binh Thanh District, Ho Chi Minh City", "Hanoi", "Online", or nothing.
#[must_use]
pub fn place_text(places: &[String]) -> String {
    let specific = specific_places(places);
    let online = has(places, "online");
    if specific.is_empty() {
        return if online { "Online" } else { "" }.to_owned();
    }
    let names: Vec<&str> = specific
        .iter()
        .take(2)
        .map(|key| place_label(key, "en"))
        .collect();
    let mut text = names.join(" / ");
    if has(places, HCMC) && !specific.contains(&HCMC) {
        text.push_str(", Ho Chi Minh City");
    }
    if online {
        text.push_str(" (or online)");
    }
    text
}

/// A figure without its "đ": "25M" from a million up, "400,000" below.
#[allow(clippy::cast_precision_loss)]
fn money(n: i64) -> String {
    let n = n as f64;
    let text = if n >= 1_000_000.0 {
        compact_vnd(n, "en")
    } else {
        format_money_full(n, "₫", MoneyLocale::En)
    };
    match text.strip_suffix(" đ") {
        Some(figure) => figure.to_owned(),
        None => text,
    }
}

/// "400,000 đ / hour", "25M–30M đ / month".
#[must_use]
pub fn pay_text(p: Option<&Pay>) -> Option<String> {
    let p = p?;
    let unit = match p.unit {
        PayUnit::Hour => "hour",
        PayUnit::Session => "class",
        PayUnit::Day => "day",
        PayUnit::Month => "month",
        PayUnit::Unknown => return None,
    };
    let max = money(p.max);
    Some(if p.min == p.max {
        format!("{max} đ / {unit}")
    } else {
        format!("{}–{max} đ / {unit}", money(p.min))
    })
}

/// What the post requires, as the message says it. What it only prefers is not said.
#[must_use]
pub fn asks_of(r: &Requirements) -> Vec<String> {
    let years = r.min_years.filter(|years| *years > 0);
    let years = years.map(|years| format!("{years}+ years' experience"));
    let when = |need: Need, words: &str| (need == Need::Required).then(|| words.to_owned());
    [
        when(r.degree, "a degree"),
        // A PGCE or a teaching licence counts too.
        when(
            r.tefl,
            "a teaching certificate (TEFL/TESOL/CELTA or similar)",
        ),
        years,
        when(r.native, "native English speakers"),
        when(r.proficiency.unwrap_or(Need::None), "C1/C2-level English"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct TitleFacts<'a> {
    pub cover_request: bool,
    pub employment: &'a [Employment],
    pub age_groups: &'a [String],
    pub subjects: &'a [String],
    pub places: &'a [String],
    pub languages: &'a [String],
}

fn subject_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "ielts" => "IELTS",
        "toefl-toeic" => "TOEIC/TOEFL",
        "cambridge" => "Cambridge",
        "phonics" => "phonics",
        "business-english" => "Business English",
        "stem" => "STEM",
        _ => return None,
    })
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(|c| to_upper_case(&c.to_string()));
    first.unwrap_or_default() + chars.as_str()
}

/// The line of a job: "Cover lesson · kids · phonics — Binh Thanh District, Ho Chi Minh City".
#[must_use]
pub fn title_of(f: &TitleFacts<'_>) -> String {
    let kinds = [
        (Employment::FullTime, "Full-time teaching job"),
        (Employment::PartTime, "Part-time teaching job"),
        (Employment::Private, "Private tutoring"),
        (Employment::Online, "Online teaching job"),
    ];
    let head = if f.cover_request {
        "Cover lesson"
    } else {
        kinds
            .iter()
            .find(|(kind, _)| f.employment.contains(kind))
            .map_or("Teaching job", |(_, label)| *label)
    };
    let mut bits = vec![head.to_owned()];
    // The language stands before the ages: of four parts it is the one a teacher must see.
    bits.extend(f.languages.iter().take(2).map(|l| capitalised(l)));
    let ages = f.age_groups.iter();
    bits.extend(
        ages.filter(|age| ["kids", "teens", "adults"].contains(&age.as_str()))
            .cloned(),
    );
    let subjects = f.subjects.iter().filter_map(|key| subject_label(key));
    bits.extend(subjects.map(str::to_owned));
    bits.truncate(4);
    let place = place_text(f.places);
    let dash = if place.is_empty() { "" } else { " — " };
    format!("{}{dash}{place}", bits.join(" · "))
}

struct Patterns {
    /// Letters, digits, spaces and light punctuation.
    plain_name: Regex,
    /// A long run of digits, a link, an address, in ASCII lower case: with its flag `i` this engine takes ſ for an s, JavaScript does not.
    contact: Regex,
    /// A scheme, `www.` or a domain, never an e-mail; in ASCII lower case too.
    web_address: Regex,
    /// What a first name is not made of.
    not_a_name: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        plain_name: Regex::with_flags(r"^[\p{L}\p{M}\p{N} &'’().,:|/+–-]+$", "u").ok()?,
        contact: Regex::new(r"\d{5,}|https?:|www\.|\.(com|vn|net|me)\b|@").ok()?,
        web_address: Regex::new(r"^[^@]*(?:://|www\.|[a-z0-9-]\.[a-z]{2,}(?:[/?#:]|[^a-z0-9]*$))")
            .ok()?,
        not_a_name: Regex::with_flags(r"[^\p{L}\p{M}'-]", "u").ok()?,
    })
});

fn is_web_address(word: &str) -> bool {
    PATTERNS
        .as_ref()
        .is_none_or(|p| p.web_address.find(&word.to_ascii_lowercase()).is_some())
}

/// A group's name is the one text of a stranger that could reach a teacher, so it must be plainly a name.
fn is_plain_name(name: &str) -> bool {
    let Some(p) = PATTERNS.as_ref() else {
        return false;
    };
    (1..=LONGEST_GROUP).contains(&utf16_len(name))
        && p.plain_name.find(name).is_some()
        && mask_contacts(name) == name
        && p.contact.find(&name.to_ascii_lowercase()).is_none()
        && !is_visa_worded(name)
        && !has_visa_slug(name)
}

/// Runs of white space as one space each, none at the ends.
fn on_one_line(text: &str) -> String {
    let words = trim(text).split(is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// Where the job was found.
#[must_use]
pub fn source_line(s: LineSource, name: Option<&str>) -> String {
    match s {
        LineSource::Linkedin => "Posted on LinkedIn".to_owned(),
        LineSource::Eno => "Listed on eno.vn".to_owned(),
        LineSource::Intake => "Shared with us by the eno.vn team".to_owned(),
        LineSource::Fb => {
            let name = on_one_line(name.unwrap_or_default());
            if is_plain_name(&name) {
                format!("Posted in the Facebook group \"{name}\"")
            } else {
                "Posted in a Facebook teaching-jobs group".to_owned()
            }
        }
    }
}

/// Without a job that may be sent, `text` and `included` are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Composed {
    pub text: String,
    pub included: Vec<String>,
    /// Left out: visa wording, or no room.
    pub skipped: Vec<String>,
}

fn join_and(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

fn filled(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

fn block(number: usize, it: &DmItem) -> String {
    let mut lines = vec![format!("{number}. {}", it.title)];
    let meta = [filled(it.when.as_ref()), filled(it.pay.as_ref())];
    let meta: Vec<&str> = meta.into_iter().flatten().collect();
    if !meta.is_empty() {
        lines.push(meta.join(" · "));
    }
    if !it.asks.is_empty() {
        lines.push(format!("The post asks for {}.", join_and(&it.asks)));
    }
    lines.push(it.source.clone());
    if let Some(apply) = filled(it.apply.as_ref()) {
        let breaks = |c| matches!(c, '\r' | '\n');
        let mut line = String::new();
        let mut last = ' ';
        for c in apply.chars() {
            if !breaks(c) {
                line.push(c);
            } else if !breaks(last) {
                line.push(' ');
            }
            last = c;
        }
        lines.push(format!(
            "How to apply: {}",
            utf16_truncate(&line, LONGEST_APPLY)
        ));
    }
    lines.extend(filled(it.link.as_ref()).map(str::to_owned));
    lines.join("\n   ")
}

fn greeting(first_name: Option<&str>, first: bool) -> String {
    let name = first_name
        .and_then(|name| name.split(is_space).next())
        .zip(PATTERNS.as_ref())
        .map(|(name, p)| utf16_truncate(&p.not_a_name.replace_all(name, ""), LONGEST_NAME))
        .unwrap_or_default();
    let space = if name.is_empty() { "" } else { " " };
    let intro = if first {
        " Job messages are on for your eno.vn teacher profile, so we send you jobs and cover lessons that fit it. To stop them, reply STOP or switch them off at https://eno.vn/teachers/job-messages"
    } else {
        ""
    };
    format!("Hi{space}{name}, this is Alex from eno.vn.{intro}")
}

fn whole(greeting: &str, kind: DmKind, blocks: &[String]) -> String {
    let one = blocks.len() == 1;
    let lead = match (kind, one) {
        (DmKind::Cover, true) => {
            "We've found a cover lesson that matches your free periods and areas:"
        }
        (DmKind::Cover, false) => {
            "We've found cover lessons that match your free periods and areas:"
        }
        (DmKind::Jobs, true) => "We've found a job that matches your profile:",
        (DmKind::Jobs, false) => "We've found these jobs that match your profile:",
    };
    let wish = if one {
        "Try applying — best of luck!"
    } else {
        "Try applying for those — best of luck!"
    };
    format!(
        "{greeting}\n\n{lead}\n\n{}\n\n{wish}\nNever pay a fee to get a job.\n\nMatched automatically from your eno.vn profile. Reply STOP to stop these messages.",
        blocks.join("\n\n")
    )
}

/// The whole message. `first`: the first one this teacher ever gets, which says why it comes. A job that does not fit any more is left
/// out, and a shorter one after it may still go in.
#[must_use]
pub fn compose_dm(
    first_name: Option<&str>,
    items: &[DmItem],
    kind: DmKind,
    first: bool,
) -> Composed {
    let greeting = greeting(first_name, first);
    let mut done = Composed::default();
    let mut blocks: Vec<String> = Vec::new();
    for it in items {
        let block = block(blocks.len() + 1, it);
        // In a web address the visa word may stand inside another word.
        let apply = it.apply.as_deref().unwrap_or_default().split(is_space);
        let mut addresses = it
            .link
            .as_deref()
            .into_iter()
            .chain(apply.filter(|word| is_web_address(word)));
        let barred = addresses.any(has_visa_slug) || is_visa_worded(&block);
        blocks.push(block);
        if barred || utf16_len(&whole(&greeting, kind, &blocks)) > LONGEST_MESSAGE {
            blocks.pop();
            done.skipped.push(it.key.clone());
        } else {
            done.included.push(it.key.clone());
        }
    }
    if blocks.is_empty() {
        return done;
    }
    let text = whole(&greeting, kind, &blocks);
    // The teacher's own name can still read as one. Then nothing is sent.
    if is_visa_worded(&text) {
        done.skipped.append(&mut done.included);
    } else {
        done.text = text;
    }
    done
}

#[cfg(test)]
#[path = "job_dms_compose_tests.rs"]
mod tests;
