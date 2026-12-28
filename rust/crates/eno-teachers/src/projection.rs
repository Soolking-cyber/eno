//! `src/lib/teachers/projection.ts`; unit `shared:lib/teachers#8`, note `shared-lib_teachers-8.md`.
//!
//! The teacher Listing projection: what a save writes on the Listing and on the old TeacherProfile mirror columns. Pure.
//! The one-off backfill of the same file (`proposeBackfillDecision`, `planTeacherBackfill`, `stableStringify`) stays in
//! TypeScript with the script that calls it.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::facet_tokens::parse_facet_tokens;
use eno_base::fold::{build_search_text, fold};
use eno_base::taxonomy::CATEGORY_BY_SLUG;
use eno_base::teachers_countries::country_name;
use eno_base::teachers_cover::COVER_CONSENT_VERSION;
use eno_base::teachers_places::{
    HCMC, LivesIn, ONLINE, PlaceSituation, city_province, cover_reach_of, is_hub,
    is_pickable_province, mirror_cities, place_label, province_code_of_key, province_name,
};
use serde::Deserialize;
use serde_json::Value;

use crate::profile::{
    BAND_FLOOR, EnglishLevel, TeacherInput, cover_is_public, experience_bucket,
    normalize_teacher_input, teacher_facet_tokens, teacher_listing_description,
    teacher_subcategory,
};

/// The location a teacher abroad shows: never a relocation city, which would read as where they live.
pub const NOT_IN_VIETNAM: &str = "Not in Vietnam yet";

/// `TEACHERS_CATEGORY_SLUG`, whose facets hold `TEACHER_OPTIONS`.
const TEACHERS: &str = "teachers";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct District {
    slug: String,
    name: String,
    name_en: String,
}

/// `DISTRICTS` of the listings explorer; a test holds that the file reads.
static DISTRICTS: LazyLock<Vec<District>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/listings-districts.json"))
        .unwrap_or_default()
});

fn district_by_key(key: &str) -> Option<&'static District> {
    DISTRICTS.iter().find(|d| d.slug != "all" && d.slug == key)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeacherHome {
    pub city: String,
    pub district: Option<&'static str>,
    pub location: String,
}

#[derive(Clone, Debug)]
pub struct CategoryNames<'a> {
    pub name: &'a str,
    pub name_vi: Option<&'a str>,
}

/// Where the teacher lives, as the Listing stores it.
#[must_use]
pub fn teacher_home(t: &TeacherInput) -> TeacherHome {
    let home = |city: &str, district, location: String| TeacherHome {
        city: city.to_owned(),
        district,
        location,
    };
    match t.lives_in {
        Some(LivesIn::City) if is_hub(&t.current_city) => {
            let d = (t.current_city == HCMC)
                .then(|| district_by_key(&t.current_district_key))
                .flatten();
            let city_en = place_label(&t.current_city, "en");
            let location = match d {
                Some(d) => format!("{}, {city_en}", d.name_en),
                None => city_en.to_owned(),
            };
            home(
                // Every hub has a province.
                city_province(&t.current_city).unwrap_or_default(),
                d.map(|d| d.name.as_str()),
                location,
            )
        }
        Some(LivesIn::Elsewhere) if is_pickable_province(&t.current_province) => home(
            province_name(&t.current_province, "vi"),
            None,
            province_name(&t.current_province, "en").to_owned(),
        ),
        Some(LivesIn::Abroad) => {
            let online = t.teach_areas.iter().any(|a| a == ONLINE);
            let location = if online {
                format!("{NOT_IN_VIETNAM} · Online")
            } else {
                NOT_IN_VIETNAM.to_owned()
            };
            home("", None, location)
        }
        _ => home("", None, String::new()),
    }
}

/// The cover words go last in a teacher's search text, which lets [`without_cover_facets`] take exactly them off.
const COVER_WORDS: [&str; 5] = [
    "cover lessons",
    "cover teacher",
    "substitute teacher",
    "dạy thay",
    "giáo viên dạy thay",
];

const ONLINE_WORDS: [&str; 5] = [
    "online",
    "trực tuyến",
    "online teacher",
    "dạy online",
    "dạy trực tuyến",
];

/// Both labels of each value the teachers' facet knows; an unknown value gives nothing.
fn labels_of(facet: &str, values: &[String]) -> Vec<&'static str> {
    let options = CATEGORY_BY_SLUG
        .get(TEACHERS)
        .and_then(|c| c.facets.iter().find(|f| f.key == facet))
        .map(|f| f.options.as_slice())
        .unwrap_or_default();
    values
        .iter()
        .filter_map(|v| options.iter().find(|o| o.value == *v))
        .flat_map(|o| [o.label.as_str(), o.label_vi.as_str()])
        .collect()
}

/// `[...new Set(values)]`: the first occurrence wins.
fn unique<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// The listing's searchable text. Never a district name: a district pick gives its city only.
#[must_use]
pub fn teacher_search_text(t: &TeacherInput, c: CategoryNames<'_>) -> String {
    let mirrored = mirror_cities(&t.teach_areas);
    let lives_in_city = t.lives_in == Some(LivesIn::City) && is_hub(&t.current_city);
    let cities = unique(
        lives_in_city
            .then_some(t.current_city.as_str())
            .into_iter()
            .chain(mirrored.iter().map(String::as_str).filter(|k| is_hub(k))),
    );
    let lives_elsewhere =
        t.lives_in == Some(LivesIn::Elsewhere) && is_pickable_province(&t.current_province);
    let provinces = unique(
        lives_elsewhere
            .then_some(t.current_province.as_str())
            .into_iter()
            .chain(
                t.teach_areas
                    .iter()
                    .filter_map(|k| province_code_of_key(k))
                    .filter(|code| !code.is_empty()),
            ),
    );
    let country = (!t.nationality.is_empty()).then(|| {
        [
            country_name(&t.nationality, false),
            country_name(&t.nationality, true),
        ]
    });

    let mut parts: Vec<&str> = vec![
        &t.full_name,
        &t.headline,
        &t.bio,
        &t.degree_major,
        &t.degree_institution,
    ];
    parts.extend(
        t.languages
            .iter()
            .chain(&t.teach_languages)
            .map(String::as_str),
    );
    parts.extend(country.iter().flatten().map(|n| n.as_ref()));
    parts.extend(t.experience.iter().map(|x| x.employer.as_str()));
    parts.extend(t.subjects.iter().map(String::as_str));
    parts.extend(t.certificates.iter().map(|x| x.r#type.as_str()));
    parts.extend(labels_of("jobType", &t.job_types));
    parts.extend(labels_of("ageGroup", &t.age_groups));
    for k in &cities {
        parts.extend([place_label(k, "en"), place_label(k, "vi")]);
    }
    for code in &provinces {
        parts.extend([province_name(code, "en"), province_name(code, "vi")]);
    }
    if t.teach_areas.iter().any(|a| a == ONLINE) {
        parts.extend(ONLINE_WORDS);
    }
    parts.push(c.name);
    parts.extend(c.name_vi);
    if cover_is_public(t) {
        parts.extend(COVER_WORDS);
    }
    let parts: Vec<Option<&str>> = parts.into_iter().map(Some).collect();
    build_search_text(&parts)
}

/// The facets a cover save owns.
const COVER_FACET_KEYS: [&str; 3] = ["cover", "coverSlot", "coverArea"];

static COVER_SEARCH_TAIL: LazyLock<String> =
    LazyLock::new(|| format!(" {}", fold(&COVER_WORDS.join(" "))));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverStripped {
    pub facet_tokens: Option<String>,
    pub search_text: String,
}

/// A teacher listing's facet tokens and search text without their cover part; never a re-projection.
#[must_use]
pub fn without_cover_facets(
    facet_tokens: Option<&str>,
    search_text: Option<&str>,
) -> CoverStripped {
    let kept: Vec<String> = parse_facet_tokens(facet_tokens)
        .into_iter()
        .filter(|(key, _)| !COVER_FACET_KEYS.contains(key))
        .map(|(key, value)| format!("{key}:{value}"))
        .collect();
    let text = search_text.unwrap_or_default();
    CoverStripped {
        facet_tokens: (!kept.is_empty()).then(|| format!("|{}|", kept.join("|"))),
        search_text: text
            .strip_suffix(COVER_SEARCH_TAIL.as_str())
            .unwrap_or(text)
            .to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFacet {
    Native,
    NonNative,
}

/// The facet tokens with only the `native:` token set to `v`; `None` drops it. Every other segment stays byte for byte.
#[must_use]
pub fn with_native_facet(tokens: Option<&str>, v: Option<NativeFacet>) -> Option<String> {
    let mut all: Vec<&str> = tokens
        .unwrap_or_default()
        .split('|')
        .filter(|s| !s.is_empty() && !s.starts_with("native:"))
        .collect();
    all.extend(v.map(|v| match v {
        NativeFacet::Native => "native:native",
        NativeFacet::NonNative => "native:non-native",
    }));
    (!all.is_empty()).then(|| format!("|{}|", all.join("|")))
}

#[derive(Clone, Debug)]
pub struct TeacherListingProjection {
    pub home: TeacherHome,
    pub title: String,
    pub description: String,
    pub subcategory_slug: &'static str,
    pub facet_tokens: Option<String>,
    pub search_text: String,
    /// Passed through; `normalize_teacher_input` has rounded it to a whole number.
    pub salary_m: Option<f64>,
}

/// Everything a teacher's Listing row derives from the profile (status, verified and media are the caller's).
#[must_use]
pub fn teacher_listing_projection(
    t: &TeacherInput,
    c: CategoryNames<'_>,
) -> TeacherListingProjection {
    TeacherListingProjection {
        home: teacher_home(t),
        title: t.full_name.clone(),
        description: teacher_listing_description(&t.headline, &t.bio),
        subcategory_slug: teacher_subcategory(&t.subjects),
        facet_tokens: teacher_facet_tokens(t),
        search_text: teacher_search_text(t, c),
        salary_m: t.expected_salary_m,
    }
}

#[derive(Clone, Debug)]
pub struct TeacherMirrors {
    pub preferred_cities: Vec<String>,
    pub open_to_online: bool,
    pub cover_areas: Vec<String>,
    pub native_speaker: bool,
    pub years_experience: i32,
    pub current_district: Option<&'static str>,
}

/// The old columns, rewritten on every save from the new answers and never read back as answers.
#[must_use]
pub fn teacher_mirrors(t: &TeacherInput, stored_years: Option<i32>) -> TeacherMirrors {
    let years_experience = match t.experience_band.as_deref().filter(|b| !b.is_empty()) {
        Some(band) => stored_years
            .filter(|y| experience_bucket(f64::from(*y)) == band)
            .unwrap_or_else(|| {
                BAND_FLOOR
                    .iter()
                    .find(|(b, _)| *b == band)
                    .map_or(0, |(_, floor)| i32::from(*floor))
            }),
        None => stored_years.unwrap_or(0),
    };
    let situation = PlaceSituation {
        lives_in: t.lives_in,
        current_city: &t.current_city,
        current_province: &t.current_province,
        job_types: &t.job_types,
    };
    TeacherMirrors {
        preferred_cities: mirror_cities(&t.teach_areas),
        open_to_online: t.teach_areas.iter().any(|a| a == ONLINE),
        cover_areas: cover_reach_of(&situation, &t.teach_areas)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        native_speaker: t.english_level == Some(EnglishLevel::Native),
        years_experience,
        current_district: (t.lives_in == Some(LivesIn::City) && t.current_city == HCMC)
            .then(|| district_by_key(&t.current_district_key))
            .flatten()
            .map(|d| d.name.as_str()),
    }
}

/// A stored, migrated TeacherProfile row (columns by name) as a [`TeacherInput`].
///
/// A `Date` of TypeScript is a string here: the caller gives `availableFrom` as `YYYY-MM-DD` (the UTC day), since a
/// string is passed on whole and a full timestamp is then no month; `teachAreasConfirmedAt` may be any text.
#[must_use]
pub fn teacher_input_of_row(row: &Value) -> TeacherInput {
    let mut map = row.as_object().cloned().unwrap_or_default();
    if !map.get("teachAreas").is_some_and(Value::is_array) {
        map.insert("teachAreas".to_owned(), Value::Array(Vec::new()));
    }
    if !map.contains_key("availableFrom") {
        map.insert("availableFrom".to_owned(), Value::Null);
    }
    let consent = map.get("coverOpen") == Some(&Value::Bool(true))
        && map.get("coverConsentVersion").and_then(Value::as_str) == Some(COVER_CONSENT_VERSION);
    let confirmed = map.get("teachAreasConfirmedAt").is_some_and(truthy);
    map.insert("coverConsent".to_owned(), Value::Bool(consent));
    map.insert("teachAreasConfirmed".to_owned(), Value::Bool(confirmed));
    normalize_teacher_input(&Value::Object(map))
}

/// `!!value` for a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
#[path = "projection_tests.rs"]
mod tests;
