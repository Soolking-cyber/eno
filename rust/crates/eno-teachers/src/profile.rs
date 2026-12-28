//! `src/lib/teachers/profile.ts`; unit `shared:lib/teachers#7`, note `shared-lib_teachers-7.md`.
//!
//! What a teacher may submit, and how a profile becomes its public listing. Pure: no database, no outside call, and the clock is
//! handed in (`validate_teacher_input`'s `now_year`).
//!
//! Numbers a teacher typed stay `f64` (never clamped, refused by validation). Write a `TeacherInput` with
//! `js_compat::json::stringify`, which writes 40 as `40` and keeps the key order of `normalizeTeacherInput`.
//!
//! Three functions of other units are reached through a private `_with` form, so that this file is tested without them:
//! `canonicalDistrictSlug` / `isCuratedDistrict`, `isMaskedName` and `buildFacetTokens`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::fmt;
use std::sync::LazyLock;

use eno_base::taxonomy::CATEGORY_BY_SLUG;
use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_base::teachers_cover::{COVER_LIMITS, COVER_SLOTS};
use eno_base::teachers_places::{
    ANYWHERE, HCMC, ONLINE, PlaceSituation, cover_reach_of, home_has_cover, is_hcmc_district,
    is_hub, is_pickable_province, normalize_teach_areas, other_city_keys, relocation_allowed,
};
use js_compat::number::{from_text, round};
use js_compat::text::{is_space, to_upper_case, trim, utf16_len, utf16_truncate};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use eno_base::taxonomy::FacetOption;
pub use eno_base::teachers_constants::IDENTITY_MARK_NOTICE_VERSION;
pub use eno_base::teachers_places::{CITY_PROVINCE, LivesIn};

pub const PUBLISH_NOTICE_VERSION: &str = "2026-10-16";

/// An opt-in counts for AI matching only under this version.
pub const AI_NOTICE_VERSION: &str = "2026-10-08";

/// `TeacherProfile.situationVersion`, written by every save.
pub const TEACHER_SITUATION_VERSION: i64 = 1;

pub struct Limits {
    pub name: usize,
    pub headline: usize,
    pub bio: usize,
    pub short_text: usize,
    pub experience_entries: usize,
    pub certificates: usize,
    pub languages: usize,
    /// The database CHECK `TeacherProfile_teach_bounds` holds the same number.
    pub teach_languages: usize,
    pub min_salary_m: f64,
    pub max_salary_m: f64,
    pub cert_hours_min: f64,
    pub cert_hours_max: f64,
    pub year_min: i32,
}

pub const LIMITS: Limits = Limits {
    name: 80,
    headline: 120,
    bio: 2000,
    short_text: 80,
    experience_entries: 10,
    certificates: 10,
    languages: 8,
    teach_languages: 8,
    min_salary_m: 1.0,
    max_salary_m: 150.0,
    cert_hours_min: 1.0,
    cert_hours_max: 2000.0,
    year_min: 1950,
};

pub const FORM_JOB_TYPES: [&str; 3] = ["fulltime", "parttime", "private"];

/// `business` is no longer asked: the Business English subject derives it.
pub const FORM_AGE_GROUPS: [&str; 3] = ["kids", "teens", "adults"];

pub const ENGLISH_LEVELS: [EnglishLevel; 3] = [
    EnglishLevel::Native,
    EnglishLevel::Fluent,
    EnglishLevel::Working,
];

/// Each experience band's lower bound, in years.
pub const BAND_FLOOR: [(&str, u8); 5] = [
    ("under-1-year", 0),
    ("1-3-years", 1),
    ("3-5-years", 3),
    ("5-10-years", 5),
    ("over-10-years", 10),
];

const NATIVE_ENGLISH_NATIONALITIES: [&str; 7] = ["US", "GB", "CA", "AU", "NZ", "IE", "ZA"];

/// A facet of the teachers category. A missing one is empty (TypeScript throws when it loads; the taxonomy has them all).
fn facet(key: &str) -> &'static [FacetOption] {
    CATEGORY_BY_SLUG
        .get(TEACHERS_CATEGORY_SLUG)
        .and_then(|c| c.facets.iter().find(|f| f.key == key))
        .map_or(&[], |f| f.options.as_slice())
}

fn values(key: &str) -> Vec<&'static str> {
    facet(key).iter().map(|o| o.value.as_str()).collect()
}

/// The five experience buckets.
pub static EXPERIENCE_BANDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("experience"));
static CERT_TYPES: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("cert"));
static DEGREES: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("degree"));
static SUBJECTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| values("subject"));

/// `TEACHER_OPTIONS[key]`: the options with their labels; empty for a key it does not have. `workIn` is the 14 old values only
/// (the hubs, `online`, `anywhere`), in the facet's order.
#[must_use]
pub fn teacher_options(key: &str) -> Vec<&'static FacetOption> {
    match key {
        "workIn" => facet(key)
            .iter()
            .filter(|o| is_hub(&o.value) || o.value == ANYWHERE || o.value == ONLINE)
            .collect(),
        "cert" | "degree" | "ageGroup" | "subject" | "jobType" | "experience" => {
            facet(key).iter().collect()
        }
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Relocate {
    #[default]
    #[serde(rename = "")]
    Unset,
    No,
    Some,
    Anywhere,
    OnlineOnly,
}

impl Relocate {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "" => Option::Some(Self::Unset),
            "no" => Option::Some(Self::No),
            "some" => Option::Some(Self::Some),
            "anywhere" => Option::Some(Self::Anywhere),
            "online-only" => Option::Some(Self::OnlineOnly),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnglishLevel {
    Native,
    Fluent,
    Working,
}

impl EnglishLevel {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "native" => Some(Self::Native),
            "fluent" => Some(Self::Fluent),
            "working" => Some(Self::Working),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperienceEntry {
    pub role: String,
    pub employer: String,
    pub city: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CertificateEntry {
    pub r#type: String,
    pub hours: Option<f64>,
    pub provider: String,
    pub year: Option<f64>,
}

/// Every answer of the form. The fields are in the key order `normalizeTeacherInput` returns.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherInput {
    pub lives_in: Option<LivesIn>,
    pub current_city: String,
    pub current_province: String,
    pub job_types: Vec<String>,
    pub current_district_key: String,
    pub relocate: Relocate,
    pub teach_areas: Vec<String>,
    pub teach_areas_confirmed: bool,
    pub available_from: Option<String>,
    pub expected_salary_m: Option<f64>,
    pub subjects: Vec<String>,
    pub teach_languages: Vec<String>,
    pub age_groups: Vec<String>,
    pub experience_band: Option<String>,
    pub experience: Vec<ExperienceEntry>,
    pub degree_level: Option<String>,
    pub degree_major: String,
    pub degree_institution: String,
    pub degree_year: Option<f64>,
    pub certificates: Vec<CertificateEntry>,
    pub full_name: String,
    pub nationality: String,
    pub english_level: Option<EnglishLevel>,
    pub languages: Vec<String>,
    pub headline: String,
    pub bio: String,
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    pub cover_rate_vnd: Option<f64>,
    pub cover_consent: bool,
    pub photo_url: Option<String>,
    pub video_url: Option<String>,
    pub video_on_request: bool,
    pub phone: String,
    pub match_email_opt_in: bool,
    pub staff_contact_opt_in: bool,
}

/// It names a person.
impl fmt::Debug for TeacherInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TeacherInput")
    }
}

impl TeacherInput {
    fn situation(&self) -> PlaceSituation<'_> {
        PlaceSituation {
            lives_in: self.lives_in,
            current_city: &self.current_city,
            current_province: &self.current_province,
            job_types: &self.job_types,
        }
    }
}

pub const EMPTY_TEACHER: TeacherInput = TeacherInput {
    lives_in: None,
    current_city: String::new(),
    current_province: String::new(),
    job_types: Vec::new(),
    current_district_key: String::new(),
    relocate: Relocate::Unset,
    teach_areas: Vec::new(),
    teach_areas_confirmed: false,
    available_from: None,
    expected_salary_m: None,
    subjects: Vec::new(),
    teach_languages: Vec::new(),
    age_groups: Vec::new(),
    experience_band: None,
    experience: Vec::new(),
    degree_level: None,
    degree_major: String::new(),
    degree_institution: String::new(),
    degree_year: None,
    certificates: Vec::new(),
    full_name: String::new(),
    nationality: String::new(),
    english_level: None,
    languages: Vec::new(),
    headline: String::new(),
    bio: String::new(),
    cover_open: false,
    cover_slots: Vec::new(),
    cover_rate_vnd: None,
    cover_consent: false,
    photo_url: None,
    video_url: None,
    video_on_request: false,
    phone: String::new(),
    match_email_opt_in: false,
    staff_contact_opt_in: false,
};

/// What a phone waiver reads of the saved profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneWaiverBase {
    pub phone: bool,
    pub match_email_opt_in: bool,
    pub staff_contact_opt_in: bool,
    pub cover_open: bool,
    pub public_video: bool,
}

/// The cover fields of a body, coerced.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverFields {
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    pub cover_rate_vnd: Option<f64>,
    pub cover_consent: bool,
}

/// A step of the form; `TeacherStep` in TypeScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Plans,
    Where,
    Teaching,
    About,
    Cover,
    Finish,
}

pub type TeacherStep = Step;

/// The fields the cover panel sends.
pub const COVER_FIELDS: [&str; 4] = ["coverOpen", "coverSlots", "coverRateVnd", "coverConsent"];

/// Which fields each step owns, in the order of the form.
pub const TEACHER_STEP_FIELDS: [(Step, &[&str]); 6] = [
    (
        Step::Plans,
        &[
            "livesIn",
            "currentCity",
            "currentDistrictKey",
            "currentProvince",
            "jobTypes",
            "relocate",
        ],
    ),
    (
        Step::Where,
        &[
            "teachAreas",
            "teachAreasConfirmed",
            "availableFrom",
            "expectedSalaryM",
        ],
    ),
    (
        Step::Teaching,
        &[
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
        ],
    ),
    (
        Step::About,
        &[
            "fullName",
            "nationality",
            "englishLevel",
            "languages",
            "headline",
            "bio",
        ],
    ),
    (Step::Cover, &COVER_FIELDS),
    (
        Step::Finish,
        &[
            "photoUrl",
            "videoUrl",
            "videoOnRequest",
            "phone",
            "matchEmailOptIn",
            "staffContactOptIn",
        ],
    ),
];

pub const TEACHER_STEPS: [Step; 6] = [
    Step::Plans,
    Step::Where,
    Step::Teaching,
    Step::About,
    Step::Cover,
    Step::Finish,
];

/// The steps a `#d=` hand-off may carry.
pub const DRAFT_STEPS: [Step; 4] = [Step::Plans, Step::Where, Step::Teaching, Step::About];

pub const PRE_SIGNIN_STEPS: [Step; 1] = [Step::Plans];

/// Field to error code, in the order the checks ran; written as an object. `TeacherErrors` in TypeScript.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Errors(pub Vec<(String, &'static str)>);

pub type TeacherErrors = Errors;

impl Errors {
    /// `e[key] = code`: a key keeps its first place.
    pub fn set(&mut self, key: impl Into<String>, code: &'static str) {
        let key = key.into();
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = code,
            None => self.0.push((key, code)),
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&'static str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Errors {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, code) in &self.0 {
            map.serialize_entry(key, code)?;
        }
        map.end()
    }
}

// ── Coercion ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

fn is_true(v: Option<&Value>) -> bool {
    v == Some(&Value::Bool(true))
}

fn items(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(v: Option<&Value>) -> Vec<&str> {
    items(v).iter().filter_map(Value::as_str).collect()
}

/// White space runs become one space, ends trimmed, then cut in UTF-16 units.
fn short(v: Option<&Value>, max: usize) -> String {
    let words: Vec<&str> = text(v)
        .unwrap_or_default()
        .split(is_space)
        .filter(|w| !w.is_empty())
        .collect();
    utf16_truncate(&words.join(" "), max)
}

fn long(v: Option<&Value>, max: usize) -> String {
    let s = text(v).unwrap_or_default().replace("\r\n", "\n");
    utf16_truncate(trim(&s), max)
}

/// A whole number as typed, never clamped; `None` for what is not a finite number.
fn whole(v: Option<&Value>) -> Option<f64> {
    let n = match v {
        Some(Value::Number(n)) => n.as_f64()?,
        Some(Value::String(s)) if !trim(s).is_empty() => from_text(s),
        _ => return None,
    };
    n.is_finite().then(|| round(n))
}

/// The allowed strings of a list, in the order of `allowed`. (`pick`'s cut at 20 or 21 never bites: no list here is longer.)
fn canonical<S: AsRef<str>>(allowed: &[S], v: &[&str]) -> Vec<String> {
    allowed
        .iter()
        .map(AsRef::as_ref)
        .filter(|a| v.contains(a))
        .map(str::to_owned)
        .collect()
}

fn names(v: Option<&Value>, max: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    items(v)
        .iter()
        .map(|l| short(Some(l), 30))
        .filter(|l| !l.is_empty() && seen.insert(l.clone()))
        .take(max)
        .collect()
}

/// `^\d{4}-(0[1-9]|1[0-2])$`
fn is_year_month(s: &str) -> bool {
    match s.as_bytes() {
        [a, b, c, d, b'-', m, n] => {
            [a, b, c, d].iter().all(|x| x.is_ascii_digit())
                && matches!((m, n), (b'0', b'1'..=b'9') | (b'1', b'0'..=b'2'))
        }
        _ => false,
    }
}

fn leading_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// A job's month as typed ("9/2022", "2022.09"), read as `YYYY-MM`; anything else comes back untouched.
#[must_use]
pub fn typed_month(value: &str) -> String {
    read_month(value).unwrap_or_else(|| value.to_owned())
}

fn read_month(value: &str) -> Option<String> {
    let (first, rest) = leading_digits(trim(value));
    let rest = rest.trim_start_matches(is_space);
    let rest = rest.strip_prefix(['/', '.', '-'])?;
    let (second, rest) = leading_digits(rest.trim_start_matches(is_space));
    if !rest.is_empty() {
        return None;
    }
    let (year, month) = match (first.len(), second.len()) {
        (1 | 2, 4) => (second, first),
        (4, 1 | 2) => (first, second),
        _ => return None,
    };
    let number: u8 = month.parse().ok()?;
    (1..=12)
        .contains(&number)
        .then(|| format!("{year}-{number:02}"))
}

fn stored_month(v: Option<&Value>) -> String {
    let m = typed_month(text(v).unwrap_or_default());
    if is_year_month(&m) { m } else { String::new() }
}

/// `YYYY-MM` or `YYYY-MM-DD`, stored as the month's first day.
fn start_month(v: Option<&Value>) -> Option<String> {
    let s = text(v)?;
    let head = s.get(..7).filter(|h| is_year_month(h))?;
    match s.as_bytes().get(7..) {
        Some([] | [b'-', b'0'..=b'9', b'0'..=b'9']) => Some(format!("{head}-01")),
        _ => None,
    }
}

/// A phone number the form accepts: the shape, and at least 8 digits.
#[must_use]
pub fn is_teacher_phone(value: &str) -> bool {
    let t = trim(value);
    let t = t.strip_prefix('+').unwrap_or(t);
    (8..=20).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_digit() || b" ().-".contains(&b))
        && value.bytes().filter(u8::is_ascii_digit).count() >= 8
}

/// A withdrawal is never refused for the phone: may this save of a saved profile without one go through?
#[must_use]
pub fn phone_waived(stored: Option<&PhoneWaiverBase>, next: &TeacherInput, hides: bool) -> bool {
    let Some(stored) = stored else { return false };
    if stored.phone || !trim(&next.phone).is_empty() || next.staff_contact_opt_in {
        return false;
    }
    if (!stored.match_email_opt_in && next.match_email_opt_in)
        || (!stored.cover_open && next.cover_open)
    {
        return false;
    }
    hides
        || (stored.match_email_opt_in && !next.match_email_opt_in)
        || (stored.staff_contact_opt_in && !next.staff_contact_opt_in)
        || (stored.cover_open && !next.cover_open)
        || (stored.public_video && next.video_url.as_deref().is_none_or(str::is_empty))
}

/// The cover fields of a body, coerced. The rate is cut only where it is a nonsense magnitude.
#[must_use]
pub fn normalize_cover_fields(value: &Value) -> CoverFields {
    CoverFields {
        cover_open: is_true(value.get("coverOpen")),
        cover_slots: canonical(&COVER_SLOTS, &strings(value.get("coverSlots"))),
        cover_rate_vnd: whole(value.get("coverRateVnd")).map(|n| n.clamp(0.0, 100_000_000.0)),
        cover_consent: is_true(value.get("coverConsent")),
    }
}

/// Is this body the old shape (an object or a list without a `teachAreas` list)?
#[must_use]
pub fn is_legacy_teacher_body(value: &Value) -> bool {
    match value {
        Value::Array(_) => true,
        Value::Object(o) => !o.get("teachAreas").is_some_and(Value::is_array),
        _ => false,
    }
}

/// An old free-text district as its curated key, else empty.
#[must_use]
pub fn legacy_district_key(value: &Value) -> String {
    legacy_district_key_with(
        value,
        eno_base::district_canonical::canonical_district_slug,
        eno_base::district_canonical::is_curated,
    )
}

fn legacy_district_key_with(
    value: &Value,
    canonical_slug: impl Fn(&str) -> String,
    is_curated: impl Fn(&str) -> bool,
) -> String {
    match value.as_str().map(trim) {
        Some(s) if !s.is_empty() => {
            let slug = canonical_slug(s);
            if is_curated(&slug) {
                slug
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

/// The previous form's shape mapped to today's body.
#[must_use]
pub fn from_legacy_teacher(map: &Map<String, Value>) -> Map<String, Value> {
    from_legacy_with(map, legacy_district_key)
}

fn from_legacy_with(
    raw: &Map<String, Value>,
    district_key: impl Fn(&Value) -> String,
) -> Map<String, Value> {
    let preferred = strings(raw.get("preferredCities"));
    let old_jobs = strings(raw.get("jobTypes"));
    let city = text(raw.get("currentCity"))
        .filter(|c| is_hub(c))
        .unwrap_or_default();
    let online = preferred.contains(&ONLINE)
        || is_true(raw.get("openToOnline"))
        || old_jobs.contains(&ONLINE);
    let years = whole(raw.get("yearsExperience"));
    let history = !items(raw.get("experience")).is_empty();

    let district = match raw.get("currentDistrict") {
        Some(d) if city == HCMC => district_key(d),
        _ => String::new(),
    };
    let mut areas: Vec<&str> = Vec::new();
    if online {
        areas.push(ONLINE);
    }
    areas.extend(preferred.iter().filter(|c| is_hub(c)));
    if is_true(raw.get("coverOpen")) {
        areas.extend(strings(raw.get("coverAreas")));
    }
    if preferred.contains(&ANYWHERE) {
        areas.push(ANYWHERE);
    }
    let jobs: Vec<&str> = old_jobs.into_iter().filter(|j| *j != ONLINE).collect();
    let mut seen = HashSet::new();
    let ages: Vec<&str> = strings(raw.get("ageGroups"))
        .into_iter()
        .map(|a| if a == "business" { "adults" } else { a })
        .filter(|a| seen.insert(*a))
        .collect();
    let level = is_true(raw.get("nativeSpeaker")).then_some("native");
    let band = years
        .filter(|y| *y > 0.0 || history)
        .map(|y| experience_bucket(y.max(0.0)));

    let overrides = [
        ("livesIn", Value::Null),
        ("currentCity", Value::from(city)),
        ("currentDistrictKey", Value::from(district)),
        ("currentProvince", Value::from("")),
        ("teachAreas", Value::from(areas)),
        ("jobTypes", Value::from(jobs)),
        ("ageGroups", Value::from(ages)),
        ("englishLevel", Value::from(level)),
        ("experienceBand", Value::from(band)),
    ];
    let mut out = raw.clone();
    for (key, value) in overrides {
        out.insert(key.to_owned(), value);
    }
    out
}

/// Any JSON coerced into a `TeacherInput`: unknown keys and wrong types are dropped, numbers never clamped.
#[must_use]
pub fn normalize_teacher_input(value: &Value) -> TeacherInput {
    normalize_with(value, legacy_district_key)
}

fn normalize_with(input: &Value, district_key: impl Fn(&Value) -> String) -> TeacherInput {
    let empty = Map::new();
    let obj = input.as_object().unwrap_or(&empty);
    let mapped;
    let r = if obj.get("teachAreas").is_some_and(Value::is_array) {
        obj
    } else {
        mapped = from_legacy_with(obj, district_key);
        &mapped
    };
    let mut t = TeacherInput {
        lives_in: text(r.get("livesIn")).and_then(LivesIn::parse),
        current_city: text(r.get("currentCity"))
            .filter(|c| is_hub(c))
            .unwrap_or_default()
            .to_owned(),
        current_province: text(r.get("currentProvince"))
            .filter(|p| is_pickable_province(p))
            .unwrap_or_default()
            .to_owned(),
        job_types: canonical(&FORM_JOB_TYPES, &strings(r.get("jobTypes"))),
        ..TeacherInput::default()
    };
    t.teach_areas =
        normalize_teach_areas(r.get("teachAreas").unwrap_or(&Value::Null), &t.situation());
    t.current_district_key = text(r.get("currentDistrictKey"))
        .filter(|k| is_hcmc_district(k))
        .unwrap_or_default()
        .to_owned();
    t.teach_areas_confirmed = is_true(r.get("teachAreasConfirmed"));
    t.available_from = start_month(r.get("availableFrom"));
    t.expected_salary_m = whole(r.get("expectedSalaryM"));
    t.subjects = canonical(&SUBJECTS, &strings(r.get("subjects")));
    t.teach_languages = names(r.get("teachLanguages"), LIMITS.teach_languages);
    let ages: Vec<&str> = strings(r.get("ageGroups"))
        .into_iter()
        .map(|a| if a == "business" { "adults" } else { a })
        .collect();
    t.age_groups = canonical(&FORM_AGE_GROUPS, &ages);
    t.experience_band = text(r.get("experienceBand"))
        .filter(|b| EXPERIENCE_BANDS.contains(b))
        .map(str::to_owned);
    t.experience = items(r.get("experience"))
        .iter()
        .take(LIMITS.experience_entries)
        .map(|x| ExperienceEntry {
            role: short(x.get("role"), LIMITS.short_text),
            employer: short(x.get("employer"), LIMITS.short_text),
            city: short(x.get("city"), LIMITS.short_text),
            from: stored_month(x.get("from")),
            to: stored_month(x.get("to")),
        })
        .collect();
    t.degree_level = text(r.get("degreeLevel"))
        .filter(|d| DEGREES.contains(d))
        .map(str::to_owned);
    t.degree_major = short(r.get("degreeMajor"), LIMITS.short_text);
    t.degree_institution = short(r.get("degreeInstitution"), LIMITS.short_text);
    t.degree_year = whole(r.get("degreeYear"));
    t.certificates = items(r.get("certificates"))
        .iter()
        .take(LIMITS.certificates)
        .map(|x| CertificateEntry {
            r#type: text(x.get("type"))
                .filter(|c| CERT_TYPES.contains(c))
                .unwrap_or_default()
                .to_owned(),
            hours: whole(x.get("hours")),
            provider: short(x.get("provider"), LIMITS.short_text),
            year: whole(x.get("year")),
        })
        .collect();
    t.full_name = short(r.get("fullName"), LIMITS.name);
    t.nationality = text(r.get("nationality"))
        .filter(|n| is_country_code(n))
        .unwrap_or_default()
        .to_owned();
    t.english_level = text(r.get("englishLevel")).and_then(EnglishLevel::parse);
    t.languages = names(r.get("languages"), LIMITS.languages);
    t.headline = short(r.get("headline"), LIMITS.headline);
    t.bio = long(r.get("bio"), LIMITS.bio);
    t.cover_open = is_true(r.get("coverOpen"));
    t.cover_slots = canonical(&COVER_SLOTS, &strings(r.get("coverSlots")));
    t.cover_rate_vnd = whole(r.get("coverRateVnd")).map(|n| n.clamp(0.0, 100_000_000.0));
    t.cover_consent = is_true(r.get("coverConsent"));
    let url = |key: &str| {
        text(r.get(key))
            .filter(|u| !u.is_empty())
            .map(|u| utf16_truncate(u, 500))
    };
    t.photo_url = url("photoUrl");
    t.video_url = url("videoUrl");
    t.video_on_request = is_true(r.get("videoOnRequest"));
    t.phone = short(r.get("phone"), 20);
    t.match_email_opt_in = is_true(r.get("matchEmailOptIn"));
    t.staff_contact_opt_in = is_true(r.get("staffContactOptIn"));
    // Derived only when the body does not say: a form that sends '' has not answered.
    t.relocate = match r.get("relocate") {
        Some(said) => said
            .as_str()
            .and_then(Relocate::parse)
            .filter(|a| relocate_answers(&t).contains(a))
            .unwrap_or_default(),
        None => derive_relocate(&t),
    };
    t
}

/// `^[A-Z]{2}$`
fn is_country_code(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
}

fn wants_job(t: &TeacherInput) -> bool {
    t.job_types
        .iter()
        .any(|j| j == "fulltime" || j == "parttime")
}

fn relocate_answers(t: &TeacherInput) -> &'static [Relocate] {
    if !relocation_allowed(&t.situation()) {
        &[]
    } else if t.lives_in == Some(LivesIn::Abroad) {
        &[Relocate::Anywhere, Relocate::Some, Relocate::OnlineOnly]
    } else {
        &[Relocate::No, Relocate::Some, Relocate::Anywhere]
    }
}

fn has(list: &[String], value: &str) -> bool {
    list.iter().any(|x| x == value)
}

fn derive_relocate(t: &TeacherInput) -> Relocate {
    if !relocation_allowed(&t.situation()) {
        return Relocate::Unset;
    }
    if has(&t.teach_areas, ANYWHERE) {
        return Relocate::Anywhere;
    }
    let others = other_city_keys(&t.situation());
    if t.teach_areas.iter().any(|k| others.contains(&k.as_str())) {
        return Relocate::Some;
    }
    if t.lives_in == Some(LivesIn::Abroad) {
        return if has(&t.teach_areas, ONLINE) {
            Relocate::OnlineOnly
        } else {
            Relocate::Unset
        };
    }
    Relocate::No
}

/// Is any subject taught in English (all but "Other language")?
#[must_use]
pub fn english_medium(value: &[String]) -> bool {
    value.iter().any(|s| s != "other-language")
}

/// The `native:` facet value, by nationality.
fn native_facet(t: &TeacherInput) -> Option<&'static str> {
    let n = to_upper_case(trim(&t.nationality));
    if !english_medium(&t.subjects) || !is_country_code(&n) {
        return None;
    }
    let n = if n == "UK" { "GB" } else { n.as_str() };
    Some(if NATIVE_ENGLISH_NATIONALITIES.contains(&n) {
        "native"
    } else {
        "non-native"
    })
}

/// "Online only" from abroad with no job goal: the Where step is skipped.
#[must_use]
pub fn where_skipped(teacher_input: &TeacherInput) -> bool {
    teacher_input.lives_in == Some(LivesIn::Abroad)
        && teacher_input.relocate == Relocate::OnlineOnly
        && !wants_job(teacher_input)
}

/// The questions this teacher is asked.
#[must_use]
pub fn visible_fields(teacher_input: &TeacherInput) -> HashSet<&'static str> {
    let t = teacher_input;
    let mut v: HashSet<&'static str> = HashSet::from([
        "livesIn",
        "jobTypes",
        "subjects",
        "ageGroups",
        "experienceBand",
        "experience",
        "degreeLevel",
        "certificates",
        "fullName",
        "nationality",
        "languages",
        "headline",
        "bio",
        "photoUrl",
        "videoUrl",
        "videoOnRequest",
        "phone",
    ]);
    if t.lives_in == Some(LivesIn::City) {
        v.insert("currentCity");
        if t.current_city == HCMC {
            v.insert("currentDistrictKey");
        }
    }
    if t.lives_in == Some(LivesIn::Elsewhere) {
        v.insert("currentProvince");
    }
    if relocation_allowed(&t.situation()) {
        v.insert("relocate");
    }
    if !where_skipped(t) {
        v.extend(["teachAreas", "teachAreasConfirmed"]);
    }
    if wants_job(t) {
        v.insert("availableFrom");
    }
    if has(&t.job_types, "fulltime") {
        v.insert("expectedSalaryM");
    }
    if has(&t.subjects, "other-language") {
        v.insert("teachLanguages");
    }
    if english_medium(&t.subjects) {
        v.insert("englishLevel");
    }
    if t.degree_level
        .as_deref()
        .is_some_and(|d| !d.is_empty() && d != "no-degree")
    {
        v.extend(["degreeMajor", "degreeInstitution", "degreeYear"]);
    }
    if home_has_cover(&t.situation()) {
        v.extend(COVER_FIELDS);
    }
    if !t.job_types.is_empty() {
        v.extend(["matchEmailOptIn", "staffContactOptIn"]);
    }
    v
}

/// The steps this teacher sees, in order.
#[must_use]
pub fn teacher_steps(teacher_input: &TeacherInput, draft_host: bool) -> Vec<Step> {
    if draft_host {
        return PRE_SIGNIN_STEPS.to_vec();
    }
    let mut steps = vec![Step::Plans];
    if !where_skipped(teacher_input) {
        steps.push(Step::Where);
    }
    steps.extend([Step::Teaching, Step::About]);
    if home_has_cover(&teacher_input.situation()) {
        steps.push(Step::Cover);
    }
    steps.push(Step::Finish);
    steps
}

/// What a save keeps: answers to hidden questions are dropped, and the teach areas are held to the relocation answer.
#[must_use]
pub fn normalize_for_save(teacher_input: &TeacherInput) -> TeacherInput {
    let v = visible_fields(teacher_input);
    let mut t = teacher_input.clone();
    if !v.contains("currentCity") {
        t.current_city.clear();
    }
    if !v.contains("currentDistrictKey") {
        t.current_district_key.clear();
    }
    if !v.contains("currentProvince") {
        t.current_province.clear();
    }
    if !v.contains("relocate") {
        t.relocate = Relocate::Unset;
    }
    let mut areas = normalize_teach_areas(&Value::from(t.teach_areas.clone()), &t.situation());
    let others = other_city_keys(&t.situation());
    match t.relocate {
        Relocate::No => areas.retain(|k| k != ANYWHERE && !others.contains(&k.as_str())),
        Relocate::Some => areas.retain(|k| k != ANYWHERE),
        Relocate::Anywhere => {
            areas.push(ANYWHERE.to_owned());
            areas = normalize_teach_areas(&Value::from(areas), &t.situation());
        }
        Relocate::OnlineOnly => areas = vec![ONLINE.to_owned()],
        Relocate::Unset => {}
    }
    t.teach_areas = areas;
    if !v.contains("availableFrom") {
        t.available_from = None;
    }
    if !v.contains("expectedSalaryM") {
        t.expected_salary_m = None;
    }
    if !v.contains("teachLanguages") {
        t.teach_languages.clear();
    }
    if !v.contains("englishLevel") {
        t.english_level = None;
    }
    if !v.contains("degreeMajor") {
        t.degree_major.clear();
        t.degree_institution.clear();
        t.degree_year = None;
    }
    if !v.contains("matchEmailOptIn") {
        t.match_email_opt_in = false;
        t.staff_contact_opt_in = false;
    }
    if !v.contains("coverOpen") {
        t.cover_open = false;
        t.cover_consent = false;
    }
    for x in &mut t.experience {
        x.from = typed_month(&x.from);
        x.to = typed_month(&x.to);
    }
    t
}

/// A job goal or public cover: something to be found for.
#[must_use]
pub fn has_teaching_goal(teacher_input: &TeacherInput) -> bool {
    !teacher_input.job_types.is_empty() || cover_is_public(teacher_input)
}

/// The goal rule's errors apart from the rest: `(goal, other)`.
#[must_use]
pub fn split_goal_errors(errors: Errors) -> (Errors, Errors) {
    let (goal, other) = errors.0.into_iter().partition(|(k, v)| {
        (k == "jobTypes" && *v == "required") || (k == "coverOpen" && *v == "goal_required")
    });
    (Errors(goal), Errors(other))
}

/// The errors of the given steps' fields; empty is valid. `now_year` is the current year in UTC.
#[must_use]
pub fn validate_teacher_input(
    teacher_input: &TeacherInput,
    steps: &[Step],
    now_year: i32,
) -> Errors {
    validate_with(teacher_input, steps, now_year, |name| {
        eno_listings::teachers_search_floor::is_masked_name(Some(name))
    })
}

fn validate_with(
    t: &TeacherInput,
    steps: &[Step],
    now_year: i32,
    is_masked_name: impl Fn(&str) -> bool,
) -> Errors {
    let mut e = Errors::default();
    let v = visible_fields(t);
    let next_year = f64::from(now_year.saturating_add(1));
    let year_ok = |y: f64| y >= f64::from(LIMITS.year_min) && y <= next_year;
    if steps.contains(&Step::Plans) {
        match t.lives_in {
            None => e.set("livesIn", "required"),
            Some(LivesIn::City) if !is_hub(&t.current_city) => e.set("currentCity", "required"),
            Some(LivesIn::Elsewhere) if !is_pickable_province(&t.current_province) => {
                e.set("currentProvince", "required");
            }
            Some(_) => {}
        }
        if t.lives_in.is_some() && t.job_types.is_empty() && !home_has_cover(&t.situation()) {
            e.set("jobTypes", "required");
        }
        if v.contains("relocate") && t.relocate == Relocate::Unset {
            e.set("relocate", "required");
        }
    }
    if steps.contains(&Step::Where) && v.contains("teachAreas") {
        let others = other_city_keys(&t.situation());
        if t.teach_areas.is_empty() {
            e.set("teachAreas", "required");
        } else if t.relocate == Relocate::Some
            && !t.teach_areas.iter().any(|k| others.contains(&k.as_str()))
        {
            e.set("teachAreas", "other_city_required");
        } else if !t.teach_areas_confirmed {
            e.set("teachAreas", "confirm");
        }
        if v.contains("expectedSalaryM")
            && t.expected_salary_m
                .is_some_and(|s| s < LIMITS.min_salary_m || s > LIMITS.max_salary_m)
        {
            e.set("expectedSalaryM", "salary_range");
        }
    }
    if steps.contains(&Step::Teaching) {
        if t.subjects.is_empty() {
            e.set("subjects", "required");
        }
        if v.contains("teachLanguages") && t.teach_languages.is_empty() {
            e.set("teachLanguages", "required");
        }
        if t.age_groups.is_empty() {
            e.set("ageGroups", "required");
        }
        if t.experience_band.as_deref().is_none_or(str::is_empty) {
            e.set("experienceBand", "required");
        }
        for (i, x) in t.experience.iter().enumerate() {
            let unread = |m: &str| !m.is_empty() && !is_year_month(m);
            let code = if x.role.is_empty() || x.employer.is_empty() {
                "incomplete"
            } else if unread(&x.from) || unread(&x.to) {
                "month_format"
            } else if !x.from.is_empty() && !x.to.is_empty() && x.to < x.from {
                "dates"
            } else {
                continue;
            };
            e.set(format!("experience.{i}"), code);
        }
        if v.contains("degreeYear") && t.degree_year.is_some_and(|y| !year_ok(y)) {
            e.set("degreeYear", "year_range");
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for (i, c) in t.certificates.iter().enumerate() {
            let code = if c.r#type.is_empty() {
                Some("incomplete")
            } else if !seen.insert(c.r#type.as_str()) {
                Some("duplicate")
            } else if c
                .hours
                .is_some_and(|h| h < LIMITS.cert_hours_min || h > LIMITS.cert_hours_max)
            {
                Some("hours_range")
            } else if c.year.is_some_and(|y| !year_ok(y)) {
                Some("year_range")
            } else {
                None
            };
            if let Some(code) = code {
                e.set(format!("certificates.{i}"), code);
            }
        }
    }
    if steps.contains(&Step::About) {
        if utf16_len(&t.full_name) < 2 {
            e.set("fullName", "required");
        } else if is_masked_name(&t.full_name) {
            e.set("fullName", "real_name");
        }
        if utf16_len(&t.headline) < 10 {
            e.set("headline", "too_short");
        }
        if t.nationality.is_empty() {
            e.set("nationality", "required");
        }
        if v.contains("englishLevel") && t.english_level.is_none() {
            e.set("englishLevel", "required");
        }
    }
    // Switched on, cover is checked even where its step is not shown: the quick panel saves without normalize_for_save.
    if steps.contains(&Step::Cover) {
        if v.contains("coverOpen") && t.job_types.is_empty() && !t.cover_open {
            e.set("coverOpen", "goal_required");
        }
        if t.cover_open {
            if t.cover_slots.is_empty() {
                e.set("coverSlots", "required");
            }
            match t.cover_rate_vnd {
                None => e.set("coverRateVnd", "required"),
                Some(rate)
                    if rate < f64::from(COVER_LIMITS.rate_min)
                        || rate > f64::from(COVER_LIMITS.rate_max) =>
                {
                    e.set("coverRateVnd", "rate_range");
                }
                Some(_) => {}
            }
            if cover_reach_of(&t.situation(), &t.teach_areas).is_empty() {
                e.set("coverOpen", "reach_required");
            }
            if !t.cover_consent {
                e.set("coverConsent", "required");
            }
        }
    }
    if steps.contains(&Step::Finish) {
        if t.photo_url.as_deref().is_none_or(str::is_empty) {
            e.set("photoUrl", "required");
        }
        if t.phone.is_empty() {
            e.set("phone", "required");
        } else if !is_teacher_phone(&t.phone) {
            e.set("phone", "invalid");
        }
    }
    e
}

/// Every free text a teacher typed, as `(field, text)`, empty ones left out.
#[must_use]
pub fn teacher_free_text_fields(teacher_input: &TeacherInput) -> Vec<(String, String)> {
    let t = teacher_input;
    let mut out: Vec<(String, &str)> = vec![
        ("fullName".into(), &t.full_name),
        ("headline".into(), &t.headline),
        ("bio".into(), &t.bio),
        ("degreeMajor".into(), &t.degree_major),
        ("degreeInstitution".into(), &t.degree_institution),
    ];
    out.extend(t.languages.iter().map(|l| ("languages".into(), l.as_str())));
    out.extend(
        t.teach_languages
            .iter()
            .map(|l| ("teachLanguages".into(), l.as_str())),
    );
    for (i, x) in t.experience.iter().enumerate() {
        for text in [&x.role, &x.employer, &x.city] {
            out.push((format!("experience.{i}"), text));
        }
    }
    for (i, c) in t.certificates.iter().enumerate() {
        out.push((format!("certificates.{i}"), &c.provider));
    }
    out.into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(field, text)| (field, text.to_owned()))
        .collect()
}

#[must_use]
pub fn experience_bucket(value: f64) -> &'static str {
    if value < 1.0 {
        "under-1-year"
    } else if value < 3.0 {
        "1-3-years"
    } else if value < 5.0 {
        "3-5-years"
    } else if value < 10.0 {
        "5-10-years"
    } else {
        "over-10-years"
    }
}

/// The listing's one subcategory, from the subjects.
#[must_use]
pub fn teacher_subcategory(value: &[String]) -> &'static str {
    if ["ielts", "toefl-toeic", "cambridge"]
        .iter()
        .any(|s| has(value, s))
    {
        "exam-prep"
    } else if has(value, "stem") {
        "subjects"
    } else if !value.is_empty() && value.iter().all(|s| s == "other-language") {
        "other-languages"
    } else {
        "english"
    }
}

/// `Listing.facetTokens` of a profile. Cover tokens only while cover is public.
#[must_use]
pub fn teacher_facet_tokens(teacher_input: &TeacherInput) -> Option<String> {
    facet_tokens_with(teacher_input, eno_base::facet_tokens::build_facet_tokens)
}

fn facet_tokens_with(
    t: &TeacherInput,
    build: impl FnOnce(&[(&str, &[&str])]) -> Option<String>,
) -> Option<String> {
    fn list(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let cover = cover_is_public(t);
    let open: &[&str] = if cover { &["open"] } else { &[] };
    let slots = if cover {
        list(&t.cover_slots)
    } else {
        Vec::new()
    };
    let reach = if cover {
        cover_reach_of(&t.situation(), &t.teach_areas)
    } else {
        Vec::new()
    };
    let work_in = list(&t.teach_areas);
    let in_vietnam: &[&str] = if matches!(t.lives_in, Some(LivesIn::City | LivesIn::Elsewhere)) {
        &["yes"]
    } else {
        &[]
    };
    let native: Vec<&str> = native_facet(t).into_iter().collect();
    let experience: Vec<&str> = t.experience_band.as_deref().into_iter().collect();
    let certs: Vec<&str> = t.certificates.iter().map(|c| c.r#type.as_str()).collect();
    let degree: Vec<&str> = t.degree_level.as_deref().into_iter().collect();
    let mut ages = list(&t.age_groups);
    if has(&t.subjects, "business-english") {
        ages.push("business");
    }
    let subjects = list(&t.subjects);
    let mut jobs = list(&t.job_types);
    if has(&t.teach_areas, ONLINE) {
        jobs.push(ONLINE);
    }
    let video: &[&str] = if t.video_url.as_deref().is_some_and(|u| !u.is_empty()) {
        &["has-video"]
    } else {
        &[]
    };
    build(&[
        ("cover", open),
        ("coverSlot", &slots),
        ("coverArea", &reach),
        ("workIn", &work_in),
        ("inVietnam", in_vietnam),
        ("native", &native),
        ("experience", &experience),
        ("cert", &certs),
        ("degree", &degree),
        ("ageGroup", &ages),
        ("subject", &subjects),
        ("jobType", &jobs),
        ("video", video),
    ])
}

/// Cover is shown when switched on, consented and complete, with somewhere to cover.
#[must_use]
pub fn cover_is_public(teacher_input: &TeacherInput) -> bool {
    let t = teacher_input;
    t.cover_open
        && t.cover_consent
        && !t.cover_slots.is_empty()
        && t.cover_rate_vnd.is_some()
        && !cover_reach_of(&t.situation(), &t.teach_areas).is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPrice {
    pub price: i64,
    pub price_unit: &'static str,
}

/// The price a teacher's card states: the salary for a job seeker, else the cover rate, else 0.
#[must_use]
pub fn teacher_card_price_from_saved(
    job_types: &[String],
    salary_m: Option<f64>,
    cover_open: bool,
    rate: Option<f64>,
) -> CardPrice {
    let seeks = has(job_types, "fulltime") || has(job_types, "parttime");
    let (price, price_unit) = match (salary_m, rate) {
        (Some(s), _) if seeks && s > 0.0 && s <= 1000.0 => {
            (round(s * 1_000_000.0) as i64, "VND/month")
        }
        // The price column is an integer, and so is every rate that reaches here.
        (_, Some(r)) if cover_open && r > 0.0 => (r as i64, "VND/hour"),
        _ => (0, "VND/month"),
    };
    CardPrice { price, price_unit }
}

#[must_use]
pub fn teacher_card_price(teacher_input: &TeacherInput) -> CardPrice {
    teacher_card_price_from_saved(
        &teacher_input.job_types,
        teacher_input.expected_salary_m,
        cover_is_public(teacher_input),
        teacher_input.cover_rate_vnd,
    )
}

/// The searchable prose of the public listing.
#[must_use]
pub fn teacher_listing_description(headline: &str, bio: &str) -> String {
    let parts: Vec<&str> = [headline, bio]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    utf16_truncate(&parts.join("\n\n"), 5000)
}

/// May this teacher be sent to the AI matcher: an opt-in given under the current AI notice.
#[must_use]
pub fn ai_match_consented(
    match_on: bool,
    match_ver: Option<&str>,
    staff_on: bool,
    staff_ver: Option<&str>,
) -> bool {
    (match_on && match_ver == Some(AI_NOTICE_VERSION))
        || (staff_on && staff_ver == Some(AI_NOTICE_VERSION))
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
