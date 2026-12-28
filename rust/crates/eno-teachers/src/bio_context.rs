//! `src/lib/teachers/bio-context.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! "Improve with AI" on a teacher's About text, the part without a model call (`bio_ai.rs`): what the model is told, and whether its
//! answer may stand. The name, phone, photo, video, CV, salary, start month, cover lessons and every consent never go out, so the
//! answers are read one by one and never as a whole.
//!
//! The check of the claims is a backstop: it sees numbers, certificates, a degree, "native" and "certified", not an invented method
//! in plain words. The teacher reads the text before anything is published.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::sync::LazyLock;

use eno_base::feed_text::decode_entities;
use eno_base::publish_guard::contains_contact_info;
use eno_base::strip_md::strip_markdown;
use eno_base::taxonomy::{CATEGORY_BY_SLUG, FacetOption};
use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_base::teachers_countries::country_name;
use eno_base::teachers_places::place_label;
use eno_listings::teachers_search_floor::{ABOUT_WORDS_FLOOR, word_count};
use js_compat::number::{from_text, parse_float, parse_int, to_string};
use js_compat::text::{is_space, nfc, to_lower_case, utf16_len, utf16_slice};
use regress::Regex;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::import_map::{TextField, import_text_refused, publishable_bio};
use crate::language_list::stored_language_label;
use crate::profile::{
    EnglishLevel, ExperienceEntry, TeacherInput, normalize_for_save, normalize_teacher_input,
};
use crate::profile_view::{LivesInLine, lives_in_line, public_situation, teach_area_rows};

/// The teacher's own text needs so many characters, or the route answers `too_short`.
pub const BIO_OWN_TEXT_MIN: i64 = 3;

/// A longer answer is asked again, never cut.
pub const BIO_MAX_WORDS: usize = 200;

/// `LIMITS.bio` of the profile, in UTF-16 units.
const BIO_MAX_LENGTH: usize = 2000;

/// Why an answer of the model may not stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BioRejection {
    #[serde(rename = "empty")]
    Empty,
    #[serde(rename = "thin")]
    Thin,
    #[serde(rename = "long")]
    Long,
    #[serde(rename = "placeholder")]
    Placeholder,
    #[serde(rename = "ungrounded")]
    Ungrounded,
    #[serde(rename = "same")]
    Same,
}

/// What an answer claims without a ground: the kind, never the words, so that it may be logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Claim {
    Number,
    /// A certificate, exam or curriculum by its name.
    Named,
    /// The certificate, not the Mekong Delta.
    Delta,
    Native,
    Degree,
    Certified,
}

/// What a claim in the answer may rest on.
#[derive(Clone)]
pub struct BioGrounds {
    /// Every fact and the teacher's own text, in small letters.
    pub text: String,
    /// Every number of the input in one spelling ("8.0" is "8"), the number words of the own text, and the years a job's dates make.
    pub numbers: HashSet<String>,
    pub native: bool,
    pub degree: bool,
    pub certified: bool,
}

/// It holds what a person wrote about themselves.
impl fmt::Debug for BioGrounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BioGrounds")
    }
}

#[derive(Clone)]
pub struct TeacherBioRequest {
    /// "Label: value", labels in English, values as the teacher gave them.
    pub facts: Vec<String>,
    /// The own About text without the sentences with contact details.
    pub own_bio: String,
    pub grounds: BioGrounds,
}

/// It holds what a person wrote about themselves.
impl fmt::Debug for TeacherBioRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TeacherBioRequest")
    }
}

/// The certificates, exams and curricula a school checks.
const NAMED_CLAIMS: [&str; 13] = [
    "CELTA",
    "TEFL",
    "TESOL",
    "TESL",
    "TKT",
    "PGCE",
    "QTS",
    "IELTS",
    "TOEIC",
    "TOEFL",
    "Cambridge",
    "IGCSE",
    "Montessori",
];

struct Rules {
    year_span: Regex,
    domain_end: Regex,
    letter_or_number: Regex,
    short_link: Regex,
    messenger: AsciiFold,
    number: Regex,
    word: Regex,
    degree_words: AsciiFold,
    degree_acronyms: Regex,
    native_claim: AsciiFold,
    not_native: Regex,
    named: Vec<Regex>,
    named_delta: Regex,
    delta_claim: Regex,
    not_letters: Regex,
}

/// A pattern with flag `i` and without `u`. JavaScript then never takes a letter outside ASCII for one inside it, but `regress` reads
/// `ſ`, `K` (Kelvin) and `ı` as s, k and i: they are put out of its sight. No pattern here names or excludes them.
struct AsciiFold(Regex);

impl AsciiFold {
    fn is_in(&self, text: &str) -> bool {
        const FOLDED: [char; 3] = ['\u{17f}', '\u{212a}', '\u{131}'];
        if text.contains(FOLDED) {
            self.0.find(&text.replace(FOLDED, "\u{fffd}")).is_some()
        } else {
            self.0.find(text).is_some()
        }
    }
}

/// `None` only if one does not compile, and a test says they do. Then nothing is sent and no answer stands.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    let fold = |source: &str| re(source, "i").map(AsciiFold);
    let named = |name: &str| {
        re(
            &format!(r"(?<![\p{{L}}\p{{N}}]){name}(?![\p{{L}}\p{{N}}])"),
            "iu",
        )
    };
    Some(Rules {
        year_span: re(r"(?<!\d)(?:19|20)\d{2}\s?[-–—]\s?(?:19|20)\d{2}(?!\d)", "")?,
        // The ending in small letters only: "kids.Online" is a missing space, not a domain.
        domain_end: re(
            r"\.(?:vn|me|com|net|org|edu|io|info|co|shop|store|xyz|asia|biz|online|site|page|link|app)(?![\p{L}\p{N}])",
            "u",
        )?,
        letter_or_number: re(r"[\p{L}\p{N}]", "u")?,
        short_link: re(r"(?<![\p{L}\p{N}])(?:t|wa|zalo|m)\.me\/", "iu")?,
        messenger: fold(
            r"\b(?:zalo|whats\s?app|telegram|wechat|viber|messenger|facebook|instagram|tiktok|skype|kakao(?:talk)?)\b[\s:@#-]+[a-z0-9._:-]{3,}",
        )?,
        number: re(
            r"(?<![\d.,])\d{1,3}(?:[.,]\d{3})+(?![.,]?\d)|\d+(?:[.,]\d+)?",
            "",
        )?,
        word: re(r"[\p{L}\p{M}]+", "u")?,
        degree_words: fold(
            r"\b(?:bachelor(?:s|'s|’s)?|master(?:s|'s|’s)|master of|doctorate|ph\.?\s?d|degree)\b|cử nhân|thạc sĩ|tiến sĩ|bằng đại học",
        )?,
        degree_acronyms: re(
            r"(?<![\p{L}\p{N}])(?:BA|BSc|BEd|MA|MSc|MEd|MBA|PhD)(?![\p{L}\p{N}])",
            "u",
        )?,
        native_claim: fold(
            r"\bnative[\s-]+(?:english[\s-]+)?speaker|\bnative english\b|\benglish native\b|bản ngữ|bản xứ",
        )?,
        // With flags `iu` JavaScript's `\b` also counts ſ and K (Kelvin) as letters of a word; `regress` does not, so it is written out.
        not_native: re(
            r"(?<![0-9A-Za-z_\u017f\u212a])(?:non|not(?:\s+an?)?)[\s-]*native(?![0-9A-Za-z_\u017f\u212a])|không\s+phải\s+(?:là\s+)?(?:người\s+)?bản\s+(?:ngữ|xứ)",
            "iu",
        )?,
        named: NAMED_CLAIMS
            .iter()
            .map(|name| named(name))
            .collect::<Option<_>>()?,
        named_delta: named("delta")?,
        delta_claim: re(
            r"(?<![\p{L}\p{N}])DELTA(?![\p{L}\p{N}])|\bDelta\b(?=[\s-]+(?:certificate|qualification|qualified|module|holder))|\bCambridge Delta\b",
            "u",
        )?,
        not_letters: re(r"[^\p{L}\p{N}]+", "u")?,
    })
});

// ── What is sent ──

/// `PHONE_RUN`, `(?:\+?\d[ .\-()]*){9,}`: nine digits with nothing but these signs between them.
fn has_phone_run(text: &str) -> bool {
    let mut digits = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => digits += 1,
            ' ' | '.' | '-' | '(' | ')' => {}
            '+' if chars.peek().is_some_and(char::is_ascii_digit) => {}
            _ => digits = 0,
        }
        if digits == 9 {
            return true;
        }
    }
    false
}

/// `DOMAIN`, whose one pattern `(?<![\p{L}\p{N}@.])[A-Za-z0-9][A-Za-z0-9-]*(?:\.[A-Za-z0-9-]+)*` before the ending starts again at every
/// hyphen of "a-a-a-…" and reads to the end each time. Here the endings are looked for and the name before one is read backwards,
/// at most to the ending before: a start further back would have made that one a domain too.
fn names_a_domain(rules: &Rules, text: &str) -> bool {
    let mut from = 0;
    for end in rules.domain_end.find_iter(text) {
        let dot = end.start();
        let mut after = '.';
        let mut whole = true;
        for c in text[from..dot].chars().rev() {
            if c == '.' && after == '.' {
                whole = false;
                break;
            }
            if !(c.is_ascii_alphanumeric() || c == '.') {
                let may_start = after.is_ascii_alphanumeric()
                    && c != '@'
                    && rules
                        .letter_or_number
                        .find(c.encode_utf8(&mut [0; 4]))
                        .is_none();
                if may_start {
                    return true;
                }
                if c != '-' {
                    whole = false;
                    break;
                }
            }
            after = c;
        }
        // The name begins with the text. Anywhere else a dot is before `from`, and no name starts after one.
        if whole && from == 0 && after.is_ascii_alphanumeric() {
            return true;
        }
        from = dot + 1;
    }
    false
}

/// Contact details in a text on its way to the model. A false find costs one sentence that the model does not see.
/// `known`: `contains_contact_info`, the reader of the publish guard.
fn contact_in(text: &str, known: &dyn Fn(&str) -> bool) -> bool {
    let Some(rules) = RULES.as_ref() else {
        return true;
    };
    // Two years joined by a dash are never a phone number.
    known(text)
        || has_phone_run(&rules.year_span.replace_all(text, "Y"))
        || names_a_domain(rules, text)
        || rules.short_link.find(text).is_some()
        || rules.messenger.is_in(text)
}

/// The label of a value of one of the teachers' facets.
fn option_label(facet: &str, value: &str) -> &'static str {
    let options: &'static [FacetOption] = CATEGORY_BY_SLUG
        .get(TEACHERS_CATEGORY_SLUG)
        .and_then(|category| category.facets.iter().find(|f| f.key == facet))
        .map_or(&[], |f| &f.options);
    options
        .iter()
        .find(|o| o.value == value)
        .map_or("", |o| &o.label)
}

fn band_words(band: &str) -> Option<&'static str> {
    Some(match band {
        "under-1-year" => "under 1 year",
        "1-3-years" => "1–3 years",
        "3-5-years" => "3–5 years",
        "5-10-years" => "5–10 years",
        "over-10-years" => "over 10 years",
        _ => return None,
    })
}

fn certificate_words(kind: &str) -> &'static str {
    match kind {
        "other-cert" => "another teaching certificate",
        "teaching-license" => "a teaching licence",
        _ => option_label("cert", kind),
    }
}

/// The parts that say something, with commas.
fn join<S: AsRef<str>>(parts: &[S]) -> String {
    let parts: Vec<&str> = parts.iter().map(AsRef::as_ref).collect();
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

/// `x ? String(x) : ''`: 0 says nothing.
fn number_or_nothing(n: Option<f64>) -> String {
    n.filter(|n| *n != 0.0 && !n.is_nan())
        .map(to_string)
        .unwrap_or_default()
}

/// The form's answers (untrusted, the body of the request) as the data block for the model: kept as a save keeps them, then read field by
/// field. `this_year` in UTC counts the years of a job that has not ended.
///
/// ⛔ Call it in `spawn_blocking`, with the few places of decision 28. The patterns of this file read a text once, but `publishable_bio`
/// asks about the whole bio again for every sentence it drops, and `contains_contact_info` then reads it
/// each time.
pub fn teacher_bio_request(raw: &Value, this_year: i32) -> TeacherBioRequest {
    let answers = normalize_for_save(&normalize_teacher_input(raw));
    let refused = |text: &str| contact_in(text, &contains_contact_info);
    let own_bio = publishable_bio(&answers.bio, refused);
    request_of(&answers, own_bio, this_year, &contains_contact_info)
}

/// The lines of the data block.
#[derive(Default)]
struct Facts(Vec<String>);

impl Facts {
    /// A line only when there is something to say.
    fn add(&mut self, label: &str, value: &str) {
        if !value.is_empty() {
            self.0.push(format!("{label}: {value}"));
        }
    }
}

/// `known` as in [`contact_in`].
fn request_of(
    t: &TeacherInput,
    own_bio: String,
    this_year: i32,
    known: &dyn Fn(&str) -> bool,
) -> TeacherBioRequest {
    // A short text on one line, or nothing when it carries contact details.
    let clean = |s: &str| {
        let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
        let line = words.join(" ");
        if line.is_empty() || contact_in(&line, known) {
            String::new()
        } else {
            line
        }
    };
    let mut facts = Facts::default();
    let labels = |facet: &str, values: &[String]| {
        let labels: Vec<_> = values.iter().map(|v| option_label(facet, v)).collect();
        join(&labels)
    };

    let mut subjects: Vec<Cow<'_, str>> = Vec::new();
    for subject in &t.subjects {
        let before = subjects.len();
        if subject == "other-language" {
            let taught = t.teach_languages.iter();
            let taught = taught.map(|n| clean(&stored_language_label(n, false)));
            let taught = taught.filter(|name| !name.is_empty());
            subjects.extend(taught.map(|name| Cow::Owned(format!("{name} (as a language)"))));
        }
        if subjects.len() == before {
            subjects.push(Cow::Borrowed(option_label("subject", subject)));
        }
    }
    facts.add("Subjects", &join(&subjects));
    facts.add("Age groups", &labels("ageGroup", &t.age_groups));
    if let Some(words) = t.experience_band.as_deref().and_then(band_words) {
        facts.add("Teaching experience", words);
    }

    // The jobs the model is told of: only their years count later.
    let mut jobs = Vec::new();
    for job in &t.experience {
        let (role, employer) = (clean(&job.role), clean(&job.employer));
        let what = match (role.is_empty(), employer.is_empty()) {
            (true, true) => continue,
            (false, false) => format!("{role} at {employer}"),
            _ => role + &employer,
        };
        let when = match (job.from.as_str(), job.to.as_str()) {
            ("", _) => String::new(),
            (from, "") => format!("from {from} to now"),
            (from, to) => format!("from {from} to {to}"),
        };
        facts.add("Teaching job", &join(&[what, clean(&job.city), when]));
        jobs.push(job);
    }

    let degree = t.degree_level.as_deref();
    let degree = degree.filter(|level| !level.is_empty() && *level != "no-degree");
    if let Some(level) = degree {
        let parts = [
            option_label("degree", level).to_owned(),
            clean(&t.degree_major),
            clean(&t.degree_institution),
            number_or_nothing(t.degree_year),
        ];
        facts.add("Degree", &join(&parts));
    }

    let mut certified = false;
    for certificate in &t.certificates {
        let name = certificate_words(&certificate.r#type);
        if name.is_empty() {
            continue;
        }
        let mut hours = number_or_nothing(certificate.hours);
        if !hours.is_empty() {
            hours.push_str(" hours");
        }
        let provider = clean(&certificate.provider);
        let year = number_or_nothing(certificate.year);
        facts.add("Certificate", &join(&[name, &hours, &provider, &year]));
        certified = true;
    }

    facts.add("Nationality", &country_name(&t.nationality, false));
    if let Some(level) = t.english_level {
        let words = match level {
            EnglishLevel::Native => "native speaker",
            EnglishLevel::Fluent => "fluent",
            EnglishLevel::Working => "working level",
        };
        facts.add("English", words);
    }
    let spoken = t.languages.iter();
    let spoken: Vec<String> = spoken
        .map(|n| clean(&stored_language_label(n, false)))
        .collect();
    facts.add("Other languages spoken", &join(&spoken));

    let mut situation = public_situation(
        None,
        Some(&t.current_city),
        Some(&t.current_district_key),
        Some(&t.current_province),
        Some(&t.teach_areas),
    );
    situation.lives_in = t.lives_in;
    let (can_teach, would_move) = teach_area_rows(&situation);
    let places = |keys: &[String]| {
        let names: Vec<&str> = keys.iter().map(|k| place_label(k, "en")).collect();
        join(&names)
    };
    match lives_in_line(&situation, "en") {
        Some(LivesInLine::Place { place }) => facts.add("Lives in", &place),
        Some(LivesInLine::Abroad { .. }) => facts.0.push("Lives outside Vietnam".to_owned()),
        None => {}
    }
    facts.add("Can teach in", &places(&can_teach));
    facts.add("Would move to", &places(&would_move));
    facts.add("Looking for", &labels("jobType", &t.job_types));
    facts.add("Headline", &clean(&t.headline));
    let Facts(facts) = facts;

    let own_native = t.english_level == Some(EnglishLevel::Native);
    let grounds = grounds_of(&facts, &own_bio, &jobs, this_year);
    TeacherBioRequest {
        grounds: BioGrounds {
            native: grounds.native || own_native,
            degree: grounds.degree || degree.is_some(),
            certified: grounds.certified || certified,
            ..grounds
        },
        facts,
        own_bio,
    }
}

// ── What a claim may rest on ──

/// One spelling for each number: "2,000" and "2.000" are "2000", "8.0" is "8", "7,5" is "7.5", "01" is "1".
fn canonical(number: &str) -> String {
    let mut groups = number.split(['.', ',']);
    let first = groups.next().unwrap_or_default();
    let mut groups = groups.peekable();
    let grouped = first.len() <= 3 && groups.peek().is_some() && groups.all(|g| g.len() == 3);
    to_string(if grouped {
        from_text(&number.replace(['.', ','], ""))
    } else {
        parse_float(&number.replacen(',', ".", 1))
    })
}

/// The number words read in both texts. "one" is not one of them: "one-to-one lessons".
fn number_word(word: &str) -> Option<u8> {
    Some(match word {
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" | "mười" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "hundred" => 100,
        _ => return None,
    })
}

/// Those only the teacher's own text may use as a ground: in an answer "năm" is mostly "year" and "ba" or "hai" part of a name.
fn own_number_word(word: &str) -> Option<u8> {
    Some(match word {
        "one" | "một" => 1,
        "hai" => 2,
        "ba" => 3,
        "bốn" | "tư" => 4,
        "năm" => 5,
        "sáu" => 6,
        "bảy" => 7,
        "tám" => 8,
        "chín" => 9,
        _ => return number_word(word),
    })
}

/// The numbers of a text, in figures and in the words `read` knows.
fn numbers_in(rules: &Rules, text: &str, read: impl Fn(&str) -> Option<u8>) -> Vec<String> {
    let figures = rules.number.find_iter(text);
    let mut numbers: Vec<String> = figures.map(|m| canonical(m.as_str(text))).collect();
    let small = to_lower_case(&nfc(text));
    let words = rules.word.find_iter(&small);
    numbers.extend(words.filter_map(|m| read(m.as_str(&small)).map(|n| n.to_string())));
    numbers
}

fn names_a_degree(rules: &Rules, text: &str) -> bool {
    rules.degree_words.is_in(text) || rules.degree_acronyms.find(text).is_some()
}

/// "Native English speaker". Somebody who writes that they are not one neither claims nor grounds it.
fn claims_native(rules: &Rules, text: &str) -> bool {
    let text = nfc(text);
    rules
        .native_claim
        .is_in(&rules.not_native.replace_all(&text, " "))
}

/// `small` in any case. No letter outside ASCII stands for one inside it, as with JavaScript's flag `i` without `u`.
fn contains_ascii(text: &str, small: &str) -> bool {
    text.to_ascii_lowercase().contains(small)
}

/// What the facts and the own text give; the answers add to it.
fn grounds_of(
    facts: &[String],
    own_bio: &str,
    jobs: &[&ExperienceEntry],
    this_year: i32,
) -> BioGrounds {
    let text = format!("{}\n{own_bio}", facts.join("\n"));
    let mut grounds = BioGrounds {
        text: to_lower_case(&text),
        numbers: HashSet::new(),
        native: false,
        degree: false,
        certified: contains_ascii(own_bio, "certif")
            || contains_ascii(own_bio, "qualif")
            || contains_certificate_vi(own_bio),
    };
    let Some(rules) = RULES.as_ref() else {
        return grounds;
    };
    // Words only from the own text: "Two Rivers School" in a fact is a name.
    let numbers = &mut grounds.numbers;
    numbers.extend(numbers_in(rules, &text, |_| None));
    numbers.extend(numbers_in(rules, own_bio, own_number_word));
    // "From 2019-01 to now" is 7 years in 2026, or 8 counted with both ends.
    for job in jobs {
        let year = |month: &str| parse_int(&utf16_slice(month, 0, Some(4)), Some(10));
        let from = year(&job.from);
        let to = if job.to.is_empty() {
            f64::from(this_year)
        } else {
            year(&job.to)
        };
        if from.is_finite() && to.is_finite() && to >= from {
            let years = [to - from, to - from + 1.0];
            numbers.extend(years.map(to_string));
        }
    }
    grounds.native = claims_native(rules, own_bio);
    grounds.degree = names_a_degree(rules, own_bio);
    grounds
}

/// `/chứng chỉ/i`. Each of its letters has one capital, and no other letter shares it.
fn contains_certificate_vi(text: &str) -> bool {
    text.chars()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .contains("chứng chỉ")
}

/// What `bio` states and the input does not. Empty: nothing found.
pub fn ungrounded_claims(bio: &str, g: &BioGrounds) -> Vec<Claim> {
    let Some(rules) = RULES.as_ref() else {
        return vec![Claim::Number];
    };
    let has = |re: &Regex, text: &str| re.find(text).is_some();
    let numbers = numbers_in(rules, bio, number_word);
    let found = [
        (
            Claim::Number,
            numbers.iter().any(|n| !g.numbers.contains(n)),
        ),
        (
            Claim::Named,
            rules
                .named
                .iter()
                .any(|name| has(name, bio) && !has(name, &g.text)),
        ),
        (
            Claim::Delta,
            has(&rules.delta_claim, bio) && !has(&rules.named_delta, &g.text),
        ),
        (Claim::Native, !g.native && claims_native(rules, bio)),
        (Claim::Degree, !g.degree && names_a_degree(rules, bio)),
        (Claim::Certified, !g.certified && says_certified(bio)),
    ];
    found
        .into_iter()
        .filter_map(|(claim, made)| made.then_some(claim))
        .collect()
}

/// `/\bcertified\b/i`. "certificate" is no claim of its own: a named one is checked by its name.
fn says_certified(text: &str) -> bool {
    const WORD: &str = "certified";
    let small = text.to_ascii_lowercase();
    let bytes = small.as_bytes();
    let in_word = |at: Option<usize>| {
        at.and_then(|at| bytes.get(at))
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    };
    small
        .match_indices(WORD)
        .any(|(at, _)| !in_word(at.checked_sub(1)) && !in_word(Some(at + WORD.len())))
}

// ── The answer ──

/// A slot in brackets, a brace or a tag with at most 60 UTF-16 units in it, or a heading of the data block.
fn has_placeholder(text: &str) -> bool {
    let slot = |(at, open): (usize, char)| {
        let close = match open {
            '[' => ']',
            '{' => '}',
            '<' => '>',
            _ => return false,
        };
        let mut units = 0;
        for c in text[at + 1..].chars() {
            if c == close {
                return true;
            }
            units += c.len_utf16();
            if c == '\n' || units > 60 {
                return false;
            }
        }
        false
    };
    let headings = ["profile answers", "own about text", "teacher data"];
    text.char_indices().any(slot) || headings.iter().any(|h| contains_ascii(text, h))
}

/// Letters and digits only, small: one text whatever its spacing, case and punctuation.
fn squashed(text: &str) -> String {
    let small = to_lower_case(&nfc(text));
    match RULES.as_ref() {
        Some(rules) => rules.not_letters.replace_all(&small, ""),
        None => small,
    }
}

/// List marks and trailing blanks out, line by line: the page prints the text as it is.
fn without_marks(text: &str) -> String {
    let blank = [' ', '\t'];
    let mut out = String::with_capacity(text.len());
    // The ends of a line for JavaScript's flag `m`.
    for line in text.split_inclusive(['\n', '\r', '\u{2028}', '\u{2029}']) {
        let body = line.trim_end_matches(['\n', '\r', '\u{2028}', '\u{2029}']);
        let mark = body
            .trim_start_matches(blank)
            .strip_prefix(['-', '•', '*'])
            .filter(|rest| rest.starts_with(blank))
            .map_or(body, |rest| rest.trim_start_matches(blank));
        out.push_str(mark.trim_end_matches(blank));
        out.push_str(&line[body.len()..]);
    }
    out
}

/// The model's text as a bio that Publish accepts, or why it is not one. Never the teacher's own text handed back as a success.
///
/// ⛔ In `spawn_blocking` too, as [`teacher_bio_request`]: it asks the whole screen of Publish in the same way.
pub fn accept_teacher_bio(text: &str, req: &TeacherBioRequest) -> Result<String, BioRejection> {
    accept(
        &strip_markdown(&decode_entities(text)),
        &req.own_bio,
        &req.grounds,
        &|text| word_count(Some(text)),
        // The whole screen of Publish: a refused sentence is dropped, and the text is cut at the end of one.
        &|text| publishable_bio(text, |t| import_text_refused(t, TextField::Text)),
    )
}

fn accept(
    plain: &str,
    own_bio: &str,
    grounds: &BioGrounds,
    words: &dyn Fn(&str) -> usize,
    publishable: &dyn Fn(&str) -> String,
) -> Result<String, BioRejection> {
    let plain = without_marks(plain);
    // Before the screen, which would cut it: a long answer is asked again.
    if words(&plain) > BIO_MAX_WORDS || utf16_len(&plain) > BIO_MAX_LENGTH {
        return Err(BioRejection::Long);
    }
    let bio = publishable(&plain);
    if bio.is_empty() {
        return Err(BioRejection::Empty);
    }
    if has_placeholder(&bio) {
        return Err(BioRejection::Placeholder);
    }
    if !own_bio.is_empty() && squashed(&bio) == squashed(own_bio) {
        return Err(BioRejection::Same);
    }
    if words(&bio) < ABOUT_WORDS_FLOOR {
        return Err(BioRejection::Thin);
    }
    if !ungrounded_claims(&bio, grounds).is_empty() {
        return Err(BioRejection::Ungrounded);
    }
    Ok(bio)
}

#[cfg(test)]
#[path = "bio_context_tests.rs"]
mod tests;
