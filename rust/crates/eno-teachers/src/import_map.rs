//! `src/lib/teachers/import-map.ts`; unit `shared:lib/teachers#3`, note `shared-lib_teachers-3.md`.
//!
//! What the model read in a teacher's own CV becomes answers for the form. ⛔ The model's output is untrusted: every value is checked
//! against the form's own lists and limits, and every text is screened as Publish screens it. What does not pass is dropped, never
//! "fixed" into a claim. The merge into the form (`mergeImport`) stays in the browser.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use eno_base::feed_text::decode_entities;
use eno_base::phone::extract_phone_number;
use eno_base::teachers_countries::ALL_COUNTRY_CODES;
use js_compat::number::{from_text, round};
use js_compat::text::{is_space, to_lower_case, to_upper_case, trim, utf16_len, utf16_truncate};
use regress::Regex;
use serde::Serialize;
use serde_json::Value;
use time::{OffsetDateTime, UtcOffset};

use crate::language_list::LANGUAGES;
pub use crate::language_list::LanguageEntry;
use crate::profile::{
    CertificateEntry, EnglishLevel, ExperienceEntry, FORM_AGE_GROUPS, LIMITS, experience_bucket,
    teacher_options,
};
use crate::text_screen::teacher_text_refusal;

/// The answers an import may fill, in the order of the form.
pub const IMPORT_FIELDS: [&str; 16] = [
    "subjects",
    "teachLanguages",
    "ageGroups",
    "experienceBand",
    "experience",
    "degreeLevel",
    "degreeMajor",
    "degreeInstitution",
    "degreeYear",
    "certificates",
    "fullName",
    "nationality",
    "englishLevel",
    "languages",
    "headline",
    "bio",
];

/// The lists the model is asked to answer in.
pub static IMPORT_SUBJECTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("subject"));
pub static IMPORT_CERT_TYPES: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("cert"));
pub const IMPORT_DEGREE_LEVELS: [&str; 4] = ["phd", "master", "bachelor", "associate"];
pub const IMPORT_AGE_GROUPS: [&str; 3] = FORM_AGE_GROUPS;

const OTHER_LANGUAGE: &str = "other-language";

fn values(key: &str) -> Vec<&'static str> {
    let options = teacher_options(key).into_iter();
    options.map(|o| o.value.as_str()).collect()
}

/// How a text is screened: a name for contact details only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    FullName,
    Text,
}

impl TextField {
    fn as_str(self) -> &'static str {
        match self {
            Self::FullName => "fullName",
            Self::Text => "text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportSource {
    Cv,
    LinkedinPdf,
}

/// Set together or not at all.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDegree {
    pub degree_level: String,
    pub degree_major: String,
    pub degree_institution: String,
    pub degree_year: Option<f64>,
}

/// Written in the order of [`IMPORT_FIELDS`]; an answer that is empty here has no key.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedAnswers {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subjects: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub teach_languages: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub age_groups: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experience_band: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub experience: Vec<ExperienceEntry>,
    #[serde(flatten)]
    pub degree: Option<ImportedDegree>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub certificates: Vec<CertificateEntry>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub full_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub nationality: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub english_level: Option<EnglishLevel>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<&'static str>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub headline: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bio: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherImport {
    pub source: ImportSource,
    pub fields: ImportedAnswers,
    /// Offered on the last step, never in the draft or the profile unasked.
    pub phone: Option<String>,
    /// Past teaching jobs the file gives no end for.
    pub skipped_jobs: u32,
}

struct Rules {
    two_letters: Regex,
    word_start: Regex,
    linkedin_at: Regex,
    level_words: Regex,
    not_letters: Regex,
    in_brackets: Regex,
    brackets: Regex,
    after_name: Regex,
    /// A certificate's printed name decides its type before the model's does. Read on the name in ASCII small letters: JavaScript's flag
    /// `i` without `u` folds no other letter into ASCII, and `regress` would.
    certificates: Vec<(Regex, &'static str)>,
    hours: Regex,
    phone: Regex,
}

/// `None` only if one does not compile, and a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    let certificates = [
        (r"\bdelta\b", "delta"),
        (r"\bcelta\b", "celta"),
        (r"\btkt\b|teaching knowledge test", "tkt"),
        (r"\bpgce\b|post-?graduate certificate in education", "pgce"),
        (r"\btesol\b|\bcert\s?tesol\b", "tesol"),
        (r"\btefl\b", "tefl"),
        (
            r"\bqts\b|qualified teacher status|teach(?:ing|er(?:'s)?) licen[cs]e|teacher certification|state (?:teaching )?certification",
            "teaching-license",
        ),
    ];
    Some(Rules {
        two_letters: re(r"\p{L}{2}", "u")?,
        word_start: re(r"(^|[\s'’-])(\p{L})", "u")?,
        linkedin_at: re(r"\s@\s?(?=\p{Lu})", "u")?,
        level_words: re(
            r"\b(native|bilingual|mother tongue|first language|fluent|fluency|proficient|proficiency|full|professional|working|limited|elementary|basic|beginner|intermediate|upper|advanced|conversational|business|level|[abc][12]|ielts|toeic|toefl|hsk|jlpt|topik|n[1-5])\b",
            "",
        )?,
        not_letters: re(r"[^\p{L}\s]", "u")?,
        in_brackets: re(r"\(([^)]*)\)", "")?,
        brackets: re(r"\(.*?\)", "")?,
        after_name: re(r"[:–—/|;]|\s-\s", "")?,
        certificates: certificates
            .into_iter()
            .map(|(source, kind)| Some((re(source, "")?, kind)))
            .collect::<Option<_>>()?,
        hours: re(r"(\d{2,4})\s*-?\s*(?:hours?|hrs?|h)\b", "")?,
        phone: re(r"(?:\+|\b00)?\d[\d\s().\-·]{6,}\d", "")?,
    })
});

/// Would Publish refuse this text?
#[must_use]
pub fn import_text_refused(text: &str, field: TextField) -> bool {
    teacher_text_refusal(field.as_str(), Some(text)).is_some()
}

// ── Reading the model's JSON ──

/// Every text decoded before any check, so that the screens see the real one ("&#48;&#57;…" is a phone number too). As in TypeScript, a
/// list or an object on the sixth level stays as it is; nothing that deep is read.
fn decoded(v: &Value, depth: u8) -> Value {
    match v {
        Value::String(text) => decode_entities(text).into(),
        Value::Array(items) if depth <= 4 => items.iter().map(|x| decoded(x, depth + 1)).collect(),
        Value::Object(map) if depth <= 4 => map
            .iter()
            .map(|(key, x)| (key.clone(), decoded(x, depth + 1)))
            .collect(),
        _ => v.clone(),
    }
}

fn list(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn is_true(v: Option<&Value>) -> bool {
    v == Some(&Value::Bool(true))
}

/// White space as single spaces, trimmed; anything but a text is "".
fn one_line(v: Option<&Value>) -> String {
    let text = v.and_then(Value::as_str).unwrap_or_default();
    let words: Vec<&str> = text.split(is_space).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

fn int(v: Option<&Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !trim(s).is_empty() => from_text(s),
        _ => return None,
    };
    n.is_finite().then(|| round(n))
}

/// `s.replace(/\s+\S*$/, '')`: without the last, perhaps cut, word.
fn without_last_word(s: &str) -> &str {
    s.rfind(is_space)
        .map_or(s, |at| s[..at].trim_end_matches(is_space))
}

fn pick_allowed(values: &[&str], allowed: &[&'static str]) -> Vec<&'static str> {
    let is_named = |a: &&&'static str| values.contains(*a);
    allowed.iter().filter(is_named).copied().collect()
}

/// The clock and the two functions of other units, handed in so that this file is tested without them.
struct Reader<'a> {
    rules: &'static Rules,
    year: i32,
    /// `YYYY-MM` in UTC.
    month: String,
    refused: &'a dyn Fn(&str, TextField) -> bool,
    phone_number: &'a dyn Fn(&str) -> Option<String>,
}

/// The model's JSON as the answers the form may take. `None` when the model says the file is not a CV or a profile.
///
/// ⛔ Call it in `spawn_blocking`: [`publishable_bio`] says why.
#[must_use]
pub fn map_teacher_import(raw: &Value, now: OffsetDateTime) -> Option<TeacherImport> {
    map_with(raw, now, &import_text_refused, &extract_phone_number)
}

fn map_with(
    raw: &Value,
    now: OffsetDateTime,
    refused: &dyn Fn(&str, TextField) -> bool,
    phone_number: &dyn Fn(&str) -> Option<String>,
) -> Option<TeacherImport> {
    let now = now.to_offset(UtcOffset::UTC);
    let reader = Reader {
        rules: RULES.as_ref()?,
        year: now.year(),
        month: format!("{:04}-{:02}", now.year(), u8::from(now.month())),
        refused,
        phone_number,
    };
    let r = decoded(raw, 0);
    is_true(r.get("isCv")).then(|| reader.import(&r))
}

impl Reader<'_> {
    fn import(&self, r: &Value) -> TeacherImport {
        let taught = languages_of(r.get("taughtLanguages"), &[], LIMITS.teach_languages);
        let spoken = languages_of(r.get("spokenLanguages"), &taught, LIMITS.languages);
        let names = |l: &[&'static LanguageEntry]| l.iter().map(|l| l.name).collect();
        let jobs = self.jobs(r.get("jobs"));

        let texts = |own: &str, of_jobs: &[&'static str], allowed: &[&'static str]| {
            let own = list(r.get(own)).iter().filter_map(Value::as_str);
            pick_allowed(
                &own.chain(of_jobs.iter().copied()).collect::<Vec<_>>(),
                allowed,
            )
        };
        let mut subjects = texts("subjects", &jobs.subjects, &IMPORT_SUBJECTS);
        // "Other language" stands only with the languages it names.
        subjects.retain(|s| *s != OTHER_LANGUAGE);
        if !taught.is_empty() {
            subjects.push(OTHER_LANGUAGE);
            subjects = pick_allowed(&subjects, &IMPORT_SUBJECTS);
        }

        let nationality = r.get("nationalityCode").map(country_code);
        TeacherImport {
            source: match r.get("documentKind").and_then(Value::as_str) {
                Some("linkedin-profile") => ImportSource::LinkedinPdf,
                _ => ImportSource::Cv,
            },
            fields: ImportedAnswers {
                subjects,
                teach_languages: names(&taught),
                age_groups: texts("ageGroups", &jobs.age_groups, &IMPORT_AGE_GROUPS),
                experience_band: self.teaching_band(&jobs.kept, r.get("statedTeachingYears")),
                experience: jobs.kept,
                degree: self.degree(r.get("education")),
                certificates: self.certificates(r.get("certificates")),
                full_name: self.full_name(r.get("fullName")),
                nationality: nationality.flatten().unwrap_or_default(),
                english_level: match r.get("englishLevel").and_then(Value::as_str) {
                    Some("native") => Some(EnglishLevel::Native),
                    Some("fluent") => Some(EnglishLevel::Fluent),
                    Some("working") => Some(EnglishLevel::Working),
                    _ => None,
                },
                languages: names(&spoken),
                headline: self.headline(r.get("headline")),
                bio: r
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(|v| publishable_bio(v, |text| (self.refused)(text, TextField::Text)))
                    .unwrap_or_default(),
            },
            phone: self.phone(r.get("phone"), r.get("phoneCountry")),
            skipped_jobs: jobs.skipped,
        }
    }

    // ── Texts ──

    /// A text the form can hold and Publish accepts, else "".
    fn short(&self, v: Option<&Value>, max: usize, field: TextField) -> String {
        let mut s = one_line(v);
        if utf16_len(&s) > max {
            s = without_last_word(&utf16_truncate(&s, max)).to_owned();
        }
        if s.is_empty() || (self.refused)(&s, field) {
            return String::new();
        }
        s
    }

    fn short_text(&self, v: Option<&Value>) -> String {
        self.short(v, LIMITS.short_text, TextField::Text)
    }

    fn full_name(&self, v: Option<&Value>) -> String {
        let s = self.short(v, LIMITS.name, TextField::FullName);
        let no_name = |c: char| c.is_ascii_digit() || c == '@';
        // Two letters in a row are two units at least, so the length needs no look of its own.
        if s.contains(no_name) || self.rules.two_letters.find(&s).is_none() {
            return String::new();
        }
        self.name_case(s)
    }

    /// "JOHN SMITH" as "John Smith"; anything else as written.
    fn name_case(&self, s: String) -> String {
        let small = to_lower_case(&s);
        if s != to_upper_case(&s) || s == small {
            return s;
        }
        let start = &self.rules.word_start;
        // The separator before the letter has no capital.
        start.replace_all_with(&small, |m| to_upper_case(m.as_str(&small)))
    }

    /// The file's own title line, 10 to 120 characters; a longer one is cut at its last separator.
    fn headline(&self, v: Option<&Value>) -> String {
        // "ESL Teacher @ILA" is LinkedIn's "at", no handle.
        let mut s = self.rules.linkedin_at.replace_all(&one_line(v), " at ");
        if utf16_len(&s) > LIMITS.headline {
            let head = utf16_truncate(&s, LIMITS.headline);
            let at = [" | ", " · ", " - ", ", "]
                .iter()
                .filter_map(|x| head.rfind(x));
            let cut = at.max().map(|at| &head[..at]);
            let cut = cut.filter(|cut| utf16_len(cut) >= 10);
            s = trim(cut.unwrap_or_else(|| without_last_word(&head))).to_owned();
        }
        if utf16_len(&s) < 10 || (self.refused)(&s, TextField::Text) {
            return String::new();
        }
        s
    }

    // ── Jobs ──

    fn is_year(&self, y: f64) -> bool {
        y >= f64::from(LIMITS.year_min) && y <= f64::from(self.year + 1)
    }

    fn year_of(&self, v: Option<&Value>) -> Option<f64> {
        int(v).filter(|y| self.is_year(*y))
    }

    /// A date of the file as the form's month: `YYYY-MM`, or a bare year with `month_of_year`; else "".
    fn month_of(&self, s: &str, month_of_year: &str) -> String {
        let mut parts = s.split('-');
        let year = parts.next().filter(|y| y.len() == 4 && is_digits(y));
        let Some(year) = year.filter(|y| self.is_year(from_text(y))) else {
            return String::new();
        };
        let one_or_two = |p: &str| matches!(p.len(), 1 | 2) && is_digits(p);
        match (parts.next(), parts.next(), parts.next()) {
            (None, ..) => format!("{year}-{month_of_year}"),
            (Some(month), day, None) if one_or_two(month) && day.is_none_or(one_or_two) => {
                if (1.0..=12.0).contains(&from_text(month)) {
                    format!("{year}-{month:0>2}")
                } else {
                    String::new()
                }
            }
            _ => String::new(),
        }
    }

    /// ⛔ `to` is "" (a job of today) only when the file says so or names an end still ahead. A past job without an end is counted as
    /// skipped, never published as current; one that has not begun is dropped.
    fn jobs(&self, v: Option<&Value>) -> Jobs {
        let mut jobs = Jobs::default();
        let mut seen = HashSet::new();
        for x in list(v).iter().filter(|x| is_true(x.get("teaching"))) {
            let role = self.short_text(x.get("role"));
            let employer = self.short_text(x.get("employer"));
            if role.is_empty() || employer.is_empty() {
                continue;
            }
            let mut from = self.month_of(&one_line(x.get("from")), "01");
            let end = one_line(x.get("to"));
            let mut to = self.month_of(&end, "12");
            // This year without a month ends this month, never in a December still ahead.
            if to > self.month && end == self.year.to_string() {
                to.clone_from(&self.month);
            }
            if from > self.month {
                continue;
            }
            // An end that has passed wins over the model's "current".
            if to > self.month {
                to.clear();
            } else if to.is_empty() && !is_true(x.get("current")) {
                jobs.skipped += 1;
                continue;
            }
            if !to.is_empty() && to < from {
                from.clear();
            }
            let city = self.short_text(x.get("city"));
            // A Word text box is written twice, and a model can repeat a row.
            if !seen.insert(to_lower_case(&[&*role, &*employer, &*from, &*to].join("|"))) {
                continue;
            }
            jobs.kept.push(ExperienceEntry {
                role,
                employer,
                city,
                from,
                to,
            });
            let texts = |key: &str| {
                list(x.get(key))
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
            };
            jobs.subjects
                .extend(pick_allowed(&texts("subjects"), &IMPORT_SUBJECTS));
            jobs.age_groups
                .extend(pick_allowed(&texts("ageGroups"), &IMPORT_AGE_GROUPS));
        }
        // The jobs of today, then by end, then by start.
        jobs.kept
            .sort_by_cached_key(|j| Reverse((j.to.is_empty(), j.to.clone(), j.from.clone())));
        jobs.kept.truncate(LIMITS.experience_entries);
        jobs
    }

    /// How long they have taught: overlapping jobs once, a job of today up to this month. A number the file states counts only when no
    /// job has a start.
    fn teaching_band(
        &self,
        jobs: &[ExperienceEntry],
        stated: Option<&Value>,
    ) -> Option<&'static str> {
        let mut spans: Vec<(i32, i32)> = jobs
            .iter()
            .filter_map(|j| {
                let to = if j.to.is_empty() { &self.month } else { &j.to };
                Some((month_index(&j.from)?, month_index(to)?))
            })
            .filter(|(from, to)| to >= from)
            .collect();
        spans.sort_by_key(|(from, _)| *from);
        let mut months = 0;
        let mut counted_to = i32::MIN;
        for (from, to) in spans {
            months += (to - from.max(counted_to.saturating_add(1)) + 1).max(0);
            counted_to = counted_to.max(to);
        }
        if months > 0 {
            return Some(experience_bucket(f64::from(months) / 12.0));
        }
        let years = int(stated).filter(|y| *y > 0.0 && *y <= 60.0);
        years.map(experience_bucket)
    }

    // ── Certificates and the degree ──

    fn certificates(&self, v: Option<&Value>) -> Vec<CertificateEntry> {
        let mut out: Vec<CertificateEntry> = Vec::new();
        for x in list(v) {
            let name = one_line(x.get("name")).to_ascii_lowercase();
            let mut rules = self.rules.certificates.iter();
            let by_name = rules
                .find(|(re, _)| re.find(&name).is_some())
                .map(|(_, kind)| *kind);
            let stated = x.get("type").and_then(Value::as_str);
            let mut kinds = [by_name, stated].into_iter().flatten();
            let Some(kind) = kinds.find(|kind| IMPORT_CERT_TYPES.contains(kind)) else {
                continue;
            };
            if out.iter().any(|c| c.r#type == kind) {
                continue;
            }
            // 0 is the model's "not stated"; then the hours printed in the name ("120-hour TEFL").
            let hours = int(x.get("hours")).filter(|h| *h > 0.0).or_else(|| {
                let printed = self.rules.hours.find(&name)?.group(1)?;
                Some(from_text(&name[printed]))
            });
            out.push(CertificateEntry {
                r#type: kind.to_owned(),
                hours: hours
                    .filter(|h| (LIMITS.cert_hours_min..=LIMITS.cert_hours_max).contains(h)),
                provider: self.short_text(x.get("provider")),
                year: self.year_of(x.get("year")),
            });
            if out.len() >= LIMITS.certificates {
                break;
            }
        }
        out
    }

    /// The highest degree, the first of equals.
    fn degree(&self, v: Option<&Value>) -> Option<ImportedDegree> {
        let mut best: Option<(&str, DegreeRank, &Value)> = None;
        for x in list(v) {
            let level = x.get("level").and_then(Value::as_str).unwrap_or_default();
            let Some(rank) = DegreeRank::of(level) else {
                continue;
            };
            if best.is_none_or(|(_, highest, _)| rank.is_above(highest)) {
                best = Some((level, rank, x));
            }
        }
        best.map(|(level, _, x)| ImportedDegree {
            degree_level: level.to_owned(),
            degree_major: self.short_text(x.get("field")),
            degree_institution: self.short_text(x.get("institution")),
            degree_year: self.year_of(x.get("year")),
        })
    }

    // ── The phone number ──

    /// Offered only when it can be dialled as written: with its country code, or a Vietnamese mobile that the file does not place in another
    /// country. ⛔ Never a local number from elsewhere turned Vietnamese.
    fn phone(&self, v: Option<&Value>, country: Option<&Value>) -> Option<String> {
        let line = one_line(v);
        let written = self.rules.phone.find(&line)?;
        let mut compact = written.as_str(&line).replace("(0)", "");
        compact.retain(|c| !is_space(c) && !"().-·".contains(c));

        let abroad = compact
            .strip_prefix('+')
            .or_else(|| compact.strip_prefix("00"));
        let international =
            abroad.filter(|n| (7..=15).contains(&n.len()) && is_digits(n) && !n.starts_with('0'));
        let dialled = if let Some(number) = international {
            format!("+{number}")
        } else {
            let mobile = compact.len() == 10
                && is_digits(&compact)
                && compact.starts_with(['0'])
                && compact[1..].starts_with(['3', '5', '7', '8', '9']);
            let elsewhere = country.and_then(country_code).is_some_and(|c| c != "VN");
            if !mobile || elsewhere {
                return None;
            }
            compact
        };
        let digits = (self.phone_number)(&dialled)?;
        (!digits.is_empty()).then(|| format!("+{digits}"))
    }
}

#[derive(Default)]
struct Jobs {
    kept: Vec<ExperienceEntry>,
    skipped: u32,
    /// Of every job kept, also of those past the limit.
    subjects: Vec<&'static str>,
    age_groups: Vec<&'static str>,
}

fn is_digits(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit())
}

/// A country code the form has; a word, "unknown" and anything else is none.
fn country_code(v: &Value) -> Option<String> {
    let code = to_upper_case(trim(v.as_str()?));
    ALL_COUNTRY_CODES.contains(&code.as_str()).then_some(code)
}

/// Months since the year 0, for a real `YYYY-MM` only.
fn month_index(ym: &str) -> Option<i32> {
    let (year, month) = ym.split_once('-')?;
    if year.len() != 4 || month.len() != 2 || !is_digits(year) || !is_digits(month) {
        return None;
    }
    let month: i32 = month.parse().ok()?;
    let year: i32 = year.parse().ok()?;
    (1..=12).contains(&month).then(|| year * 12 + month - 1)
}

/// TypeScript looks the level up in a plain object, so a name that every object answers to counts as well. Such a one is neither above nor
/// below a real degree, so the first of the two kinds stays; among themselves JavaScript compares the texts of the functions, which begin
/// with their names. Kept as it is.
#[derive(Clone, Copy)]
enum DegreeRank {
    Real(u8),
    OfEveryObject(&'static str),
}

impl DegreeRank {
    fn of(level: &str) -> Option<Self> {
        let name = match level {
            "associate" => return Some(Self::Real(1)),
            "bachelor" => return Some(Self::Real(2)),
            "master" => return Some(Self::Real(3)),
            "phd" => return Some(Self::Real(4)),
            // No function: its text comes before theirs.
            "__proto__" => "",
            "constructor" => "Object",
            _ => {
                const FUNCTIONS: [&str; 10] = [
                    "__defineGetter__",
                    "__defineSetter__",
                    "__lookupGetter__",
                    "__lookupSetter__",
                    "hasOwnProperty",
                    "isPrototypeOf",
                    "propertyIsEnumerable",
                    "toLocaleString",
                    "toString",
                    "valueOf",
                ];
                FUNCTIONS.into_iter().find(|name| *name == level)?
            }
        };
        Some(Self::OfEveryObject(name))
    }

    fn is_above(self, other: Self) -> bool {
        match (self, other) {
            (Self::Real(a), Self::Real(b)) => a > b,
            (Self::OfEveryObject(a), Self::OfEveryObject(b)) => a > b,
            _ => false,
        }
    }
}

// ── The bio ──

/// Paragraphs are separated by a blank line; a single break is a wrapped line and becomes a space, so that a phone number over two lines
/// is one text.
fn paragraphs(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut paragraph = String::new();
    let (mut space, mut breaks) = (false, 0);
    for c in v.replace("\r\n", "\n").replace('\r', "\n").chars() {
        if is_space(c) {
            space = true;
            breaks += u32::from(c == '\n');
            continue;
        }
        if space && !paragraph.is_empty() {
            if breaks > 1 {
                out.push(std::mem::take(&mut paragraph));
            } else {
                paragraph.push(' ');
            }
        }
        (space, breaks) = (false, 0);
        paragraph.push(c);
    }
    out.push(paragraph);
    out.retain(|p| !p.is_empty());
    out
}

/// `paragraph.split(/(?<=[.!?…])\s+/)`, in a paragraph with single spaces.
fn sentences(paragraph: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in paragraph.split(' ') {
        match out.last_mut() {
            Some(last) if !last.ends_with(['.', '!', '?', '…']) => {
                last.push(' ');
                last.push_str(word);
            }
            _ => out.push(word.to_owned()),
        }
    }
    out
}

/// A text as a bio that Publish accepts, in the writer's own words: a refused sentence is dropped, not the whole bio, and the end is cut
/// at a sentence within 2,000 characters.
///
/// ⛔ Call it in `spawn_blocking`: it asks about the whole text again for every sentence it drops from the end.
#[must_use]
pub fn publishable_bio(v: &str, refused: impl Fn(&str) -> bool) -> String {
    let mut kept: Vec<Vec<String>> = paragraphs(v)
        .iter()
        .map(|p| {
            let mut kept = sentences(p);
            kept.retain(|s| !refused(s));
            kept
        })
        .filter(|kept| !kept.is_empty())
        .collect();
    let join = |kept: &[Vec<String>]| {
        let paragraphs: Vec<String> = kept.iter().map(|p| p.join(" ")).collect();
        paragraphs.join("\n\n")
    };
    // ⛔ And the whole text, as Publish reads it: no single sentence shows a number spread over two.
    let mut out = join(&kept);
    while !out.is_empty() && refused(&out) {
        if let Some(last) = kept.last_mut() {
            last.pop();
        }
        kept.retain(|p| !p.is_empty());
        out = join(&kept);
    }
    if utf16_len(&out) <= LIMITS.bio {
        return out;
    }
    let head = utf16_truncate(&out, LIMITS.bio);
    let ends = [". ", "! ", "? ", ".\n"]
        .iter()
        .filter_map(|end| head.rfind(end));
    let whole = ends
        .max()
        .filter(|at| utf16_len(&head[..*at]) > LIMITS.bio / 2);
    let cut = whole.map_or_else(|| without_last_word(&head), |at| &head[..=at]);
    trim(cut).to_owned()
}

// ── Languages ──

/// By name and by other name, in small letters.
static BY_WORD: LazyLock<HashMap<String, &'static LanguageEntry>> = LazyLock::new(|| {
    let words = |l: &'static LanguageEntry| {
        let names = std::iter::once(&l.name).chain(&l.also);
        names.map(move |name| (to_lower_case(name), l))
    };
    LANGUAGES.iter().flat_map(words).collect()
});

/// Words that name a variety, never another language: "Brazilian Portuguese".
const LANGUAGE_QUALIFIERS: [&str; 25] = [
    "mandarin",
    "standard",
    "modern",
    "brazilian",
    "european",
    "latin",
    "american",
    "british",
    "australian",
    "canadian",
    "mexican",
    "castilian",
    "swiss",
    "austrian",
    "belgian",
    "egyptian",
    "levantine",
    "gulf",
    "moroccan",
    "classical",
    "simplified",
    "traditional",
    "continental",
    "québécois",
    "quebec",
];

/// "Spanish (B2)", "Mandarin Chinese – conversational", "French: fluent" as the entry of the list. A name of two languages, or one the list
/// does not hold, is not guessed: "Serbo-Croatian", "Scottish Gaelic".
#[must_use]
pub fn match_language(raw: &str) -> Option<&'static LanguageEntry> {
    let rules = RULES.as_ref()?;
    let clean = |x: &str| {
        let x = rules.level_words.replace_all(x, " ");
        let x = rules.not_letters.replace_all(&x, " ");
        let words: Vec<&str> = x.split(is_space).filter(|w| !w.is_empty()).collect();
        words.join(" ")
    };
    let find = |name: &str| BY_WORD.get(name).copied();
    let lower = to_lower_case(raw);
    // The brackets first: "Chinese (Cantonese)" is Cantonese.
    let mut brackets = rules
        .in_brackets
        .find_iter(&lower)
        .filter_map(|m| m.group(1));
    if let Some(language) = brackets.find_map(|inner| find(&clean(&lower[inner]))) {
        return Some(language);
    }
    let plain = rules.brackets.replace_all(&lower, " ");
    let end = rules
        .after_name
        .find(&plain)
        .map_or(plain.len(), |m| m.start());
    let name = clean(&plain[..end]);
    find(&name).or_else(|| {
        let (qualifier, language) = name.split_once(' ')?;
        // Two words in all: "modern bahasa indonesia" is no name.
        let known = LANGUAGE_QUALIFIERS.contains(&qualifier) && !language.contains(' ');
        known.then(|| find(language)).flatten()
    })
}

fn languages_of(
    v: Option<&Value>,
    exclude: &[&'static LanguageEntry],
    max: usize,
) -> Vec<&'static LanguageEntry> {
    let mut out: Vec<&'static LanguageEntry> = Vec::new();
    for language in list(v)
        .iter()
        .filter_map(Value::as_str)
        .filter_map(match_language)
    {
        if out.len() >= max {
            break;
        }
        if language.code != "en" && !exclude.contains(&language) && !out.contains(&language) {
            out.push(language);
        }
    }
    out
}

#[cfg(test)]
#[path = "import_map_tests.rs"]
mod tests;
