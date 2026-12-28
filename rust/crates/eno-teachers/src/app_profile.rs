//! `src/lib/teachers/app-profile.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! A teacher's public profile for the native app: what the profile page prints, as data, and nothing else. Write it with
//! `js_compat::json::stringify`.

#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use eno_base::taxonomy::FacetOption;
use eno_base::teachers_countries::country_name;
use eno_base::teachers_cover::{COVER_CONSENT_VERSION, cover_area_label};
use eno_base::teachers_places::{PlaceSituation, cover_reach_of, place_label};
use eno_base::types::{ListingCategory, SerializedListing};
use eno_db::float15;
use eno_listings::teachers_search_floor::teacher_public_video;
use js_compat::text::trim;
use serde::Serialize;
use serde_json::Value;

use crate::language_list::stored_language_label;
use crate::page_row::TeacherPageRow;
use crate::profile::teacher_options;
use crate::profile_view::{
    LivesInLine, available_start, lives_in_line, public_situation, teach_area_rows,
};

/// A name in both languages: the app picks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppWords {
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AppLivesIn {
    Place { place: AppWords },
    Abroad { online: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCover {
    pub slots: Vec<String>,
    pub areas: Vec<AppWords>,
    pub rate_vnd: i32,
    pub confirmed_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppExperience {
    pub role: String,
    pub employer: String,
    pub city: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppDegree {
    pub level: AppWords,
    pub major: Option<String>,
    pub institution: Option<String>,
    pub year: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppCertificate {
    pub r#type: AppWords,
    pub hours: Option<f64>,
    pub provider: Option<String>,
    pub year: Option<f64>,
}

/// The fields in the order of the TypeScript's object; all are always there.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppTeacherProfile {
    pub full_name: String,
    pub photo_url: Option<String>,
    pub headline: String,
    pub bio: Option<String>,
    pub nationality: Option<AppWords>,
    pub english_level: Option<String>,
    pub experience_band: Option<String>,
    pub lives_in: Option<AppLivesIn>,
    pub identity_verified: bool,
    pub video_url: Option<String>,
    pub video_on_request: bool,
    pub subjects: Vec<AppWords>,
    pub age_groups: Vec<AppWords>,
    pub job_types: Vec<AppWords>,
    pub can_teach_in: Vec<AppWords>,
    pub would_move_to: Vec<AppWords>,
    pub available_from: Option<String>,
    pub expected_salary_m: Option<f64>,
    pub languages: Vec<AppWords>,
    pub cover: Option<AppCover>,
    pub experience: Vec<AppExperience>,
    pub degree: Option<AppDegree>,
    pub certificates: Vec<AppCertificate>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSeller {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub trust_score: i32,
    pub is_business: bool,
    pub unrated: bool,
    /// Always null.
    pub response_time: (),
}

/// The listing around the profile, key by key. The `()` fields are always null: the row holds what the page leaves out.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppTeacherListing {
    pub id: String,
    pub listing_type: String,
    pub status: String,
    pub title: String,
    pub title_vi: (),
    pub description: &'static str,
    pub description_vi: (),
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub negotiable: bool,
    pub prev_price: (),
    pub location: (),
    pub city: (),
    pub condition: (),
    pub year: (),
    pub mileage_km: (),
    pub posted_at: String,
    pub images: Vec<String>,
    pub video: (),
    pub attributes: (),
    pub category: ListingCategory,
    pub seller_id: String,
    pub seller: AppSeller,
    pub teacher: AppTeacherProfile,
}

fn both(label: impl Fn(&str) -> String) -> AppWords {
    AppWords {
        en: label("en"),
        vi: label("vi"),
    }
}

/// A value of a facet with its labels; an unknown one as it is.
fn option(options: &[&FacetOption], value: &str) -> AppWords {
    let found = options.iter().find(|o| o.value == value);
    AppWords {
        en: found.map_or(value, |o| &o.label).to_owned(),
        vi: found.map_or(value, |o| &o.label_vi).to_owned(),
    }
}

/// Text that says something, untrimmed.
fn said(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .filter(|s| !trim(s).is_empty())
        .map(str::to_owned)
}

fn figure(v: Option<f64>) -> Option<f64> {
    v.filter(|n| *n > 0.0)
}

/// The elements of a stored array that JavaScript calls objects: objects and arrays. A broken element is no row.
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|x| x.is_object() || x.is_array())
}

fn list(v: &Option<Vec<String>>) -> &[String] {
    v.as_deref().unwrap_or_default()
}

/// `images` and `video` are the listing's. `identity_mark` is `identityMarkShownOnCard` of the row (`profile_id`, `full_name`,
/// `identity_mark_on`, `identity_mark_withdrawn_at`, with `identity_mark_notice` as the card) for the time now; an error shows no
/// mark, as on the page.
pub async fn app_teacher_profile<E>(
    row: &TeacherPageRow,
    images: &[String],
    video: Option<&str>,
    identity_mark: impl Future<Output = Result<bool, E>>,
) -> AppTeacherProfile {
    let identity_verified = identity_mark.await.unwrap_or(false);
    let video_url =
        teacher_public_video(Some(row.video_on_request), row.video_url.as_deref(), video)
            .map(str::to_owned);
    profile_of(row, images, video_url, identity_verified)
}

fn profile_of(
    row: &TeacherPageRow,
    images: &[String],
    video_url: Option<String>,
    identity_verified: bool,
) -> AppTeacherProfile {
    let situation = public_situation(
        row.lives_in.as_deref(),
        Some(&row.current_city),
        row.current_district_key.as_deref(),
        row.current_province.as_deref(),
        row.teach_areas.as_deref(),
    );
    let lives_in = match (
        lives_in_line(&situation, "en"),
        lives_in_line(&situation, "vi"),
    ) {
        (Some(LivesInLine::Place { place: en }), Some(LivesInLine::Place { place: vi })) => {
            Some(AppLivesIn::Place {
                place: AppWords { en, vi },
            })
        }
        (Some(LivesInLine::Abroad { online }), _) => Some(AppLivesIn::Abroad { online }),
        _ => None,
    };
    let (can_teach_in, would_move_to) = teach_area_rows(&situation);
    let place = |key: &String| both(|lang| place_label(key, lang).to_owned());
    let language =
        |stored: &String| both(|lang| stored_language_label(stored, lang == "vi").into_owned());
    let taught = list(&row.teach_languages);
    let cover_areas = cover_reach_of(
        &PlaceSituation {
            lives_in: situation.lives_in,
            current_city: &situation.current_city,
            current_province: &situation.current_province,
            job_types: &[],
        },
        &situation.teach_areas,
    );
    let slots = list(&row.cover_slots);
    // Only while switched on, complete, and consented to under today's notice.
    let cover = row
        .cover_rate_vnd
        .filter(|_| {
            row.cover_open
                && row.cover_consent_version.as_deref() == Some(COVER_CONSENT_VERSION)
                && !slots.is_empty()
                && !cover_areas.is_empty()
        })
        .map(|rate_vnd| AppCover {
            slots: slots.to_vec(),
            areas: cover_areas
                .iter()
                .map(|a| both(|lang| cover_area_label(a, lang).to_owned()))
                .collect(),
            rate_vnd,
            confirmed_at: row.cover_confirmed_at.map(|t| t.to_string()),
        });
    let subjects = teacher_options("subject");
    let age_groups = teacher_options("ageGroup");
    let job_types = teacher_options("jobType");
    let degrees = teacher_options("degree");
    let certs = teacher_options("cert");
    AppTeacherProfile {
        full_name: row.full_name.clone(),
        photo_url: row.photo_url.clone().or_else(|| images.first().cloned()),
        headline: row.headline.clone(),
        bio: Some(row.bio.clone()).filter(|b| !b.is_empty()),
        nationality: Some(row.nationality.as_str())
            .filter(|n| !n.is_empty())
            .map(|code| both(|lang| country_name(code, lang == "vi").into_owned())),
        english_level: row.english_level.clone(),
        experience_band: row.experience_band.clone(),
        lives_in,
        identity_verified,
        video_url,
        video_on_request: row.video_on_request
            && row
                .private_video_path
                .as_deref()
                .is_some_and(|p| !p.is_empty()),
        subjects: list(&row.subjects)
            .iter()
            .flat_map(|s| {
                if s == "other-language" && !taught.is_empty() {
                    taught.iter().map(language).collect()
                } else {
                    vec![option(&subjects, s)]
                }
            })
            .collect(),
        age_groups: list(&row.age_groups)
            .iter()
            .map(|s| option(&age_groups, s))
            .collect(),
        // Online is a place, not a job: an old row's `online` job type is not printed.
        job_types: list(&row.job_types)
            .iter()
            .filter(|j| job_types.iter().any(|o| o.value == **j))
            .map(|j| option(&job_types, j))
            .collect(),
        can_teach_in: can_teach_in.iter().map(place).collect(),
        would_move_to: would_move_to.iter().map(place).collect(),
        available_from: row
            .available_from
            .and_then(|t| available_start(&t.to_string())),
        expected_salary_m: figure(row.expected_salary_m.map(float15)),
        languages: list(&row.languages).iter().map(language).collect(),
        cover,
        experience: rows(&row.experience.0)
            .map(|x| AppExperience {
                role: said(x.get("role")).unwrap_or_default(),
                employer: said(x.get("employer")).unwrap_or_default(),
                city: said(x.get("city")),
                from: said(x.get("from")),
                to: said(x.get("to")),
            })
            .collect(),
        degree: row
            .degree_level
            .as_deref()
            .filter(|level| !level.is_empty())
            .map(|level| AppDegree {
                level: option(&degrees, level),
                major: said(row.degree_major.clone().map(Value::String).as_ref()),
                institution: said(row.degree_institution.clone().map(Value::String).as_ref()),
                year: figure(row.degree_year.map(f64::from)),
            }),
        certificates: rows(&row.certificates.0)
            .filter_map(|c| {
                let kind = said(c.get("type"))?;
                Some(AppCertificate {
                    r#type: option(&certs, &kind),
                    hours: figure(c.get("hours").and_then(Value::as_f64)),
                    provider: said(c.get("provider")),
                    year: figure(c.get("year").and_then(Value::as_f64)),
                })
            })
            .collect(),
    }
}

/// Never the whole serialized row: it holds a video the teacher may since keep private, the place as stored with its map point and
/// the stored tokens.
#[must_use]
pub fn app_teacher_listing(l: &SerializedListing, t: AppTeacherProfile) -> AppTeacherListing {
    AppTeacherListing {
        id: l.id.clone(),
        listing_type: l.listing_type.clone(),
        status: l.status.clone(),
        title: l.title.clone(),
        title_vi: (),
        description: "",
        description_vi: (),
        price: l.price,
        price_unit: l.price_unit.clone(),
        currency: l.currency.clone(),
        negotiable: false,
        prev_price: (),
        location: (),
        city: (),
        condition: (),
        year: (),
        mileage_km: (),
        posted_at: l.posted_at.clone(),
        images: t
            .photo_url
            .iter()
            .filter(|p| !p.is_empty())
            .cloned()
            .collect(),
        video: (),
        attributes: (),
        category: l.category.clone(),
        seller_id: l.seller_id.clone(),
        seller: AppSeller {
            id: l.seller.id.clone(),
            name: l.seller.name.clone(),
            avatar_url: l.seller.avatar_url.clone(),
            avatar_color: l.seller.avatar_color.clone(),
            trust_score: l.seller.trust_score,
            is_business: l.seller.is_business,
            unrated: l.seller.unrated,
            response_time: (),
        },
        teacher: t,
    }
}

#[cfg(test)]
#[path = "app_profile_tests.rs"]
mod tests;
