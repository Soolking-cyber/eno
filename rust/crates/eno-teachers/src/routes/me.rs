//! `src/app/api/teachers/me/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! The teacher's own profile. `GET`: the row as it is stored, or what a new form may start from. `PUT`: the save, whole. `DELETE`: gone. What
//! the other routes of the unit share stands here too.

#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt::Display, sync::Arc, time::Duration};

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_ai::gemini::GeminiClients;
use eno_base::{
    auth_policy::{OnboardingState, pending_onboarding_step},
    listing_image::is_listing_image_url,
    log::{ErrorInfo, log_error},
    publish_guard::PublishBlocked,
    teachers_constants::TEACHERS_CATEGORY_NAME,
};
use eno_core::{
    cx::{Cx, Error},
    meta_capi::{MetaIdentifiers, meta_capi_configured, meta_user_data_from_headers},
    tiktok_consent_record::consent_record_names_tiktok,
    tiktok_events::{
        TikTokEvent, TikTokIds, tiktok_consent, tiktok_events_configured, tiktok_user,
    },
};
use eno_db::{Db, DbError, DbTime, float15, sqlx};
use eno_guard::{ApiError, ClientIp, Json, Limit, RateLimiter, code, exports, read_json_within};
use eno_session::admin::{Caller, Profile};
use eno_trust::{
    compliance_publish_block_response::IdentityCode,
    compliance_seller_publish_gate::{Decision, seller_publish_decision},
    first_onboarding::{
        OnboardingProfile, Visitor, after_individual_onboarding, individual_onboarding_write,
    },
    teachers_identity_mark::{MarkInput, MarkState, mark_hidden, mark_state},
};
use js_compat::text::trim;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::video::{Door, Refusal};
use crate::{
    host::apex_origin,
    page_row::StoredJson,
    photo_check::Pixels,
    photo_verdict::{photo_overridden, teacher_photo_key},
    profile::{is_legacy_teacher_body, normalize_teacher_input},
    publish::{
        Account, AfterSave, Expect, Notice, Onboard, SaveError, Saved, delete_teacher_profile,
    },
};

/// The tests put a recorder in the place of the two senders, and let a body name the way its save ends.
mod deps {
    #[cfg(not(test))]
    pub(super) use crate::publish::save_teacher_profile;
    #[cfg(not(test))]
    pub(super) use eno_core::{meta_capi::send_meta_capi_event, tiktok_events::send_tiktok_event};

    #[cfg(test)]
    pub(super) use super::tests::neighbours::*;
}

const SAVE: Limit = Limit {
    bucket: "teacher-profile",
    max: 30,
    window_sec: 3600,
    strict: true,
};
const DELETE: Limit = Limit {
    bucket: "teacher-profile-delete",
    max: 10,
    window_sec: 3600,
    strict: true,
};
/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
const AFTER_ANSWER: Duration = Duration::from_secs(15);

/// What a save needs beside [`Cx`].
struct Desk<P> {
    pixels: P,
    clients: Arc<GeminiClients>,
    after: AfterSave,
}

/// `pixels`: the photo process (package P1). ⚠️ Nothing in the workspace implements it yet, so the server hands it in. `clients` are the
/// process's.
pub fn routes(
    pixels: impl Pixels + Send + 'static,
    clients: Arc<GeminiClients>,
    after: AfterSave,
) -> Router<Cx> {
    let door = Door::new("/api/teachers/me");
    let desk = Arc::new(Desk {
        pixels,
        clients: Arc::clone(&clients),
        after,
    });
    let get = door.profile(None, move |cx, me, _| {
        read(cx, me, clients.get_gemini_vertex().is_some())
    });
    let put = door.profile(&SAVE, move |cx, me, request| {
        put(cx, me, request, Arc::clone(&desk))
    });
    let delete = door.profile(&DELETE, delete);
    Router::new().route(door.path, exports().get(get).put(put).delete(delete).done())
}

// ── Shared by the routes of the unit ─────────────────────────────────────────────────────────────────────────────

pub(super) fn no_profile() -> ApiError {
    ApiError::new(code!("teacher_profile_missing"), StatusCode::NOT_FOUND)
}

/// A limit asked inside a handler. ⚠️ Unlike the one of `route()` it does not say when to come back, and holds in development too.
pub(super) async fn spend(cx: &Cx, limit: &Limit, key: &str) -> Result<(), ApiError> {
    if cx.db.check(limit, key).await.allowed {
        return Ok(());
    }
    let code = code!("rate_limited");
    Err(ApiError::new(code, StatusCode::TOO_MANY_REQUESTS))
}

/// `NextResponse.json(body, { status })`
pub(super) fn refused(status: StatusCode, body: &Value) -> Response {
    (status, Json(body)).into_response()
}

fn conflict(code: &str) -> Response {
    refused(StatusCode::CONFLICT, &json!({ "error": code }))
}

/// What a route did not foresee: logged, and the visitor reads `internal_error`.
pub(super) fn unexpected(error: SaveError) -> Refusal {
    match error {
        SaveError::Db(error) => error.into(),
        SaveError::Other(why) => Error::Other(why).into(),
        // Only the name of it: a refused field may hold what a person wrote.
        SaveError::Validation(_) => Error::Other("invalid_teacher_profile".to_owned()).into(),
        other => Error::Other(format!("{other:?}")).into(),
    }
}

/// `logError(error, { op })`
pub(super) fn report(error: &impl Display, op: &str) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

/// `clientIp(req)`
pub(super) fn visitor(request: &Request) -> ClientIp {
    let ip = request.extensions().get::<ClientIp>().cloned();
    ip.unwrap_or_else(|| ClientIp("anon".into()))
}

/// The id of this account's teacher profile.
pub(super) async fn teacher_profile_id(db: &Db, profile: Uuid) -> Result<Option<String>, DbError> {
    Ok(
        sqlx::query_scalar(r#"SELECT id FROM "TeacherProfile" WHERE "profileId" = $1"#)
            .bind(profile)
            .fetch_optional(db)
            .await?,
    )
}

// ── GET ──────────────────────────────────────────────────────────────────────────────────────────────────────────

fn stored<S: Serializer>(value: &StoredJson, serializer: S) -> Result<S::Ok, S::Error> {
    value.0.serialize(serializer)
}

/// Every column of `TeacherProfile`, in the order of `schema.prisma`.
#[derive(sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
struct TeacherRow {
    id: String,
    profile_id: Uuid,
    listing_id: Option<String>,
    status: String,
    full_name: String,
    headline: String,
    bio: String,
    photo_url: Option<String>,
    video_url: Option<String>,
    video_on_request: bool,
    video_version: i32,
    nationality: String,
    native_speaker: bool,
    languages: Vec<String>,
    current_city: String,
    current_district: Option<String>,
    preferred_cities: Vec<String>,
    open_to_online: bool,
    available_from: Option<DbTime>,
    job_types: Vec<String>,
    age_groups: Vec<String>,
    subjects: Vec<String>,
    years_experience: i32,
    lives_in: Option<String>,
    current_province: Option<String>,
    current_district_key: Option<String>,
    teach_areas: Vec<String>,
    teach_areas_confirmed_at: Option<DbTime>,
    teach_languages: Vec<String>,
    english_level: Option<String>,
    experience_band: Option<String>,
    situation_version: Option<i32>,
    #[sqlx(try_from = "String")]
    #[serde(serialize_with = "stored")]
    experience: StoredJson,
    degree_level: Option<String>,
    degree_major: Option<String>,
    degree_institution: Option<String>,
    degree_year: Option<i32>,
    #[sqlx(try_from = "String")]
    #[serde(serialize_with = "stored")]
    certificates: StoredJson,
    #[sqlx(rename = "expectedSalaryM")]
    #[serde(rename = "expectedSalaryM")]
    expected_salary_m: Option<f64>,
    consent_public_at: DbTime,
    staff_contact_opt_in: bool,
    match_email_opt_in: bool,
    consent_at: DbTime,
    last_matched_at: Option<DbTime>,
    consent_public_version: Option<String>,
    match_email_opt_in_at: Option<DbTime>,
    match_email_notice_version: Option<String>,
    match_email_withdrawn_at: Option<DbTime>,
    staff_contact_opt_in_at: Option<DbTime>,
    staff_contact_notice_version: Option<String>,
    staff_contact_withdrawn_at: Option<DbTime>,
    cover_open: bool,
    cover_slots: Vec<String>,
    cover_areas: Vec<String>,
    cover_rate_vnd: Option<i32>,
    cover_confirmed_at: Option<DbTime>,
    cover_consent_at: Option<DbTime>,
    cover_consent_version: Option<String>,
    cover_withdrawn_at: Option<DbTime>,
    identity_mark_on: bool,
    identity_mark_at: Option<DbTime>,
    identity_mark_notice_version: Option<String>,
    identity_mark_withdrawn_at: Option<DbTime>,
    hide_from_search: bool,
    created_at: DbTime,
    updated_at: DbTime,
}

/// ⛔ The path of the CV or of the private video is not here: only whether there is one.
#[derive(sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
struct Teacher {
    #[sqlx(flatten)]
    #[serde(flatten)]
    row: TeacherRow,
    /// What the schools see: a listing taken down stays down whatever `status` says.
    listing_live: bool,
    phone: String,
    cv_file_name: Option<String>,
    has_private_video: bool,
}

impl Teacher {
    async fn of(db: &Db, profile: Uuid) -> Result<Option<Self>, DbError> {
        // An empty list for a list that is NULL, as Prisma answers.
        let found: Option<Self> = sqlx::query_as(
            r#"SELECT t.id, t."profileId", t."listingId", t.status, t."fullName", t.headline, t.bio, t."photoUrl", t."videoUrl",
                 t."videoOnRequest", t."videoVersion", t.nationality, t."nativeSpeaker", coalesce(t.languages, '{}') AS languages,
                 t."currentCity", t."currentDistrict", coalesce(t."preferredCities", '{}') AS "preferredCities", t."openToOnline",
                 t."availableFrom", coalesce(t."jobTypes", '{}') AS "jobTypes", coalesce(t."ageGroups", '{}') AS "ageGroups",
                 coalesce(t.subjects, '{}') AS subjects, t."yearsExperience", t."livesIn", t."currentProvince", t."currentDistrictKey",
                 coalesce(t."teachAreas", '{}') AS "teachAreas", t."teachAreasConfirmedAt",
                 coalesce(t."teachLanguages", '{}') AS "teachLanguages", t."englishLevel", t."experienceBand", t."situationVersion",
                 t.experience::text AS experience, t."degreeLevel", t."degreeMajor", t."degreeInstitution", t."degreeYear",
                 t.certificates::text AS certificates, t."expectedSalaryM", t."consentPublicAt", t."staffContactOptIn", t."matchEmailOptIn",
                 t."consentAt", t."lastMatchedAt", t."consentPublicVersion", t."matchEmailOptInAt", t."matchEmailNoticeVersion",
                 t."matchEmailWithdrawnAt", t."staffContactOptInAt", t."staffContactNoticeVersion", t."staffContactWithdrawnAt",
                 t."coverOpen", coalesce(t."coverSlots", '{}') AS "coverSlots", coalesce(t."coverAreas", '{}') AS "coverAreas",
                 t."coverRateVnd", t."coverConfirmedAt", t."coverConsentAt", t."coverConsentVersion", t."coverWithdrawnAt",
                 t."identityMarkOn", t."identityMarkAt", t."identityMarkNoticeVersion", t."identityMarkWithdrawnAt", t."hideFromSearch",
                 t."createdAt", t."updatedAt",
                 coalesce(l.status = 'active' AND l.verified, false) AS "listingLive",
                 coalesce(p.phone, '') AS phone, p."cvFileName", coalesce(p."videoPath", '') <> '' AS "hasPrivateVideo"
               FROM "TeacherProfile" t
               LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id
               LEFT JOIN "Listing" l ON l.id = t."listingId"
               WHERE t."profileId" = $1"#,
        )
        .bind(profile)
        .fetch_optional(db)
        .await?;
        Ok(found.map(|mut teacher| {
            let salary = &mut teacher.row.expected_salary_m;
            *salary = salary.map(float15);
            teacher
        }))
    }
}

#[derive(Serialize)]
struct PublishGate {
    ok: bool,
    code: Option<&'static str>,
}

impl From<Decision> for PublishGate {
    fn from(decision: Decision) -> Self {
        let code = match decision {
            Decision::Allowed => None,
            Decision::Refused(code) => Some(IdentityCode::as_str(code)),
        };
        Self {
            ok: code.is_none(),
            code,
        }
    }
}

/// The switch's last "show" and last "hide". The form sends them back when it shows the mark again.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct MarkStamps {
    at: Option<DbTime>,
    withdrawn_at: Option<DbTime>,
}

#[derive(Serialize)]
struct PhotoAsk {
    reason: String,
}

/// What an account without a profile may start from. The form offers it and never saves it unasked.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Prefill {
    display_name: Option<String>,
    avatar_url: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Own {
    teacher: Option<Teacher>,
    /// `None`, as every advice here: nobody could tell. It never keeps the page away, and nothing is done on the strength of it.
    publish_gate: Option<PublishGate>,
    identity_mark: Option<MarkState>,
    identity_mark_hidden: bool,
    identity_mark_stamps: MarkStamps,
    /// Left out without a profile.
    #[serde(skip_serializing_if = "Option::is_none")]
    photo_ask: Option<Option<PhotoAsk>>,
    bio_ai: bool,
    /// Left out with a profile.
    #[serde(skip_serializing_if = "Option::is_none")]
    prefill: Option<Prefill>,
}

fn advice<T, E: Display>(asked: Result<T, E>, op: &str) -> Option<T> {
    asked.map_err(|error| report(&error, op)).ok()
}

async fn read(cx: Cx, me: Profile, bio_ai: bool) -> Result<Response, Refusal> {
    let (teacher, gate) = tokio::join!(
        Teacher::of(&cx.db, me.id),
        seller_publish_decision(&cx, Some(me.id), false, None),
    );
    let teacher = teacher?;
    let row = teacher.as_ref().map(|teacher| &teacher.row);
    let mark = MarkInput {
        profile_id: me.id,
        full_name: row.map(|row| row.full_name.clone()),
        identity_mark_on: row.is_some_and(|row| row.identity_mark_on),
        identity_mark_withdrawn_at: row.and_then(|row| row.identity_mark_withdrawn_at),
    };
    let state = mark_state(&cx.db, &mark, DbTime::now()).await;
    let photo_ask = match row {
        None => None,
        Some(row) => {
            let ask = photo_ask(&cx, me.id, row.photo_url.as_deref()).await;
            Some(advice(ask, "teachers.me.photoAsk").flatten())
        }
    };
    let own = Own {
        publish_gate: advice(gate, "teachers.me.publishGate").map(PublishGate::from),
        identity_mark: advice(state, "teachers.me.identityMark"),
        identity_mark_hidden: mark_hidden(&mark),
        identity_mark_stamps: row.map_or_else(MarkStamps::default, |row| MarkStamps {
            at: row.identity_mark_at,
            withdrawn_at: row.identity_mark_withdrawn_at,
        }),
        photo_ask,
        bio_ai,
        prefill: teacher.is_none().then(|| prefill(&cx, me)),
        teacher,
    };
    Ok(Json(own).into_response())
}

fn prefill(cx: &Cx, me: Profile) -> Prefill {
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    // A listing takes only a photo stored here.
    let ours = |url: &String| is_listing_image_url(&url.as_str().into(), host);
    Prefill {
        display_name: me.display_name,
        avatar_url: me.avatar_url.filter(ours),
        phone: me.phone,
    }
}

/// Why the admins asked for another photo. `None` once one of them said it is fine, and for a photo changed since.
async fn photo_ask(cx: &Cx, person: Uuid, url: Option<&str>) -> Result<Option<PhotoAsk>, DbError> {
    let Some(key) = url.and_then(|url| teacher_photo_key(cx, url)) else {
        return Ok(None);
    };
    // The reason alone, and only a text: a detail that is no object has none.
    let reason: Option<Option<String>> = sqlx::query_scalar(
        r#"SELECT CASE jsonb_typeof(detail->'reason') WHEN 'string' THEN detail->>'reason' END FROM public.compliance_audit
            WHERE action = 'teacher.photo.ask' AND "subjectType" = 'profile' AND "subjectId" = $1 AND detail->'key' = to_jsonb($2::text)
            ORDER BY "occurredAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(person.to_string())
    .bind(&key)
    .fetch_optional(&cx.db)
    .await?;
    let Some(reason) = reason else {
        return Ok(None);
    };
    if photo_overridden(&cx.db, person, &key).await? {
        return Ok(None);
    }
    Ok(reason.map(|reason| PhotoAsk { reason }))
}

// ── PUT ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The request behind a save, for what is told of it afterwards.
struct Asker {
    headers: HeaderMap,
    ip: ClientIp,
    /// Always there: [`Door::profile`] puts it in.
    caller: Option<Arc<Caller>>,
}

impl Asker {
    fn of(request: &Request) -> Self {
        Self {
            headers: request.headers().clone(),
            ip: visitor(request),
            caller: request.extensions().get::<Arc<Caller>>().cloned(),
        }
    }

    /// `true` where nobody can say: the address then stays here.
    async fn apple_linked(&self) -> bool {
        match &self.caller {
            Some(caller) => caller.apple_linked().await,
            None => true,
        }
    }

    async fn facebook_linked(&self) -> bool {
        match &self.caller {
            Some(caller) => caller.facebook_linked().await,
            None => true,
        }
    }
}

async fn put<P: Pixels + Send + 'static>(
    cx: Cx,
    me: Profile,
    request: Request,
    desk: Arc<Desk<P>>,
) -> Result<Response, Refusal> {
    let asker = Asker::of(&request);
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    // ⛔ One shape: a body without a list of teach areas comes from a page of before the redesign, and nobody guesses what it meant.
    if is_legacy_teacher_body(&body) {
        return Ok(conflict("profile_changed"));
    }
    let own = cx.clone();
    // The copies, the pages and what is told of a new profile come after the commit, also when the visitor has left.
    cx.db
        .run_to_end(async move { save(own, me, body, asker, &desk).await })
        .await
}

async fn save<P: Pixels + Send + 'static>(
    cx: Cx,
    me: Profile,
    body: Value,
    asker: Asker,
    desk: &Desk<P>,
) -> Result<Response, Refusal> {
    // ⛔ A save names the profile it edits, or says there is none and may only create. This only answers sooner: the save looks again under
    // its lock.
    let expected = body.get("teacherProfileId").and_then(Value::as_str);
    let mine = teacher_profile_id(&cx.db, me.id).await?;
    if mine.as_deref() != expected {
        return Ok(conflict("profile_changed"));
    }
    let creates = expected.is_none();
    let expect = expected.map_or(Expect::CreateOnly, |id| Expect::Profile(id.to_owned()));
    let individual = OnboardingState {
        account_type: Some("individual".to_owned()),
        phone: me.phone.clone(),
    };
    if creates && pending_onboarding_step(Some(&individual)).is_some() {
        return Ok(conflict("onboarding_required"));
    }
    // ⛔ The first profile of a new account records what /onboard records, and only when the page showed the line about the Terms.
    let first = creates && me.account_type.as_deref().unwrap_or_default().is_empty();
    if first && body.get("acceptTerms") != Some(&Value::Bool(true)) {
        return Ok(conflict("terms_required"));
    }
    let onboard = first.then(|| {
        let name = me.display_name.as_deref();
        let write = individual_onboarding_write(name, me.tos_version.as_deref(), DbTime::now());
        Onboard {
            tos_accepted_at: write.tos.map(|(at, _)| at),
            tos_version: write.tos.map(|(_, version)| version.to_owned()),
            name_if_none: write.name_if_none,
        }
    });
    // ⛔ Before the save: nothing that can fail stands between a commit and its answer.
    let conversion = if creates {
        Conversion::of(&cx, &asker).await
    } else {
        None
    };
    let account = Account {
        id: me.id,
        email: me.email.clone(),
    };
    let ai = desk.clients.get_gemini_vertex();
    let saved = deps::save_teacher_profile(
        &cx,
        ai,
        &desk.pixels,
        &desk.after,
        &account,
        &body,
        expect,
        onboard,
    );
    let saved = match saved.await {
        Ok(saved) => saved,
        Err(error) => return refusal(error),
    };
    if first && saved.onboarded {
        onboarded(&cx, &asker, &me, &body).await;
    }
    if let Some(conversion) = conversion.filter(|_| saved.created && saved.live) {
        conversion.tell(&cx, asker, me, &saved);
    }
    Ok(Json(saved).into_response())
}

/// The handle, and what else a first onboarding sets off.
async fn onboarded(cx: &Cx, asker: &Asker, me: &Profile, body: &Value) {
    // The account's own name, else the one just published.
    let name = match me.display_name.as_deref() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => trim(&normalize_teacher_input(body).full_name).to_owned(),
    };
    let visitor = Visitor {
        headers: &asker.headers,
        client_ip: &asker.ip.0,
        apple_linked: Box::pin(asker.apple_linked()),
    };
    let profile = OnboardingProfile {
        id: me.id,
        email: me.email.clone(),
        phone: me.phone.clone(),
        display_name: me.display_name.clone(),
        tos_version: me.tos_version.clone(),
    };
    let name = Some(name.as_str()).filter(|name| !name.is_empty());
    after_individual_onboarding(cx, visitor, &profile, name).await;
}

/// Whether, and to whom, a new teacher profile is told as a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Conversion {
    apple_linked: bool,
    facebook_linked: bool,
    meta: bool,
    tiktok: bool,
}

impl Conversion {
    /// Each platform on its own: a failure over one costs neither the other nor the save. ⛔ TikTok only with a record that the visitor
    /// agreed to a card that named it.
    async fn of(cx: &Cx, asker: &Asker) -> Option<Self> {
        let headers = &asker.headers;
        let meta = meta_capi_configured(&cx.config) && {
            let user =
                meta_user_data_from_headers(headers, &asker.ip.0, MetaIdentifiers::default());
            let user = user.map_err(|_| "URI malformed");
            advice(user, "teachers.me.conversion.ask.meta")
                .is_some_and(|user| user.ad_consent == Some(true))
        };
        let tiktok = tiktok_events_configured(&cx.config)
            && tiktok_consent(headers, DbTime::now().millis())
            && {
                let named = consent_record_names_tiktok(&cx.db, headers).await;
                advice(named, "teachers.me.conversion.ask.tiktok").unwrap_or(false)
            };
        if !meta && !tiktok {
            return None;
        }
        Some(Self {
            apple_linked: asker.apple_linked().await,
            // ⛔ Facebook's terms: an email it gave us goes to no other ad network. Meta's own event keeps it.
            facebook_linked: !tiktok || asker.facebook_linked().await,
            meta,
            tiktok,
        })
    }

    /// After the answer, both side by side. ⛔ The page is named here and not read from the request: its address can carry the campaign,
    /// which goes to Meta only with consent to analytics.
    fn tell(self, cx: &Cx, asker: Asker, me: Profile, saved: &Saved) {
        let own = cx.clone();
        let listing = saved.listing_id.clone();
        let work = async move {
            let origin = apex_origin(own.config.get("NEXT_PUBLIC_APP_URL"));
            let page = (!origin.is_empty()).then(|| format!("{origin}/teachers/join"));
            tokio::join!(
                self.to_meta(&own, &asker, &me, page.clone(), &listing),
                self.to_tiktok(&own, &asker, &me, page, &listing),
            );
        };
        cx.db
            .spawn_tracked("teachers.me.conversion", AFTER_ANSWER, work);
    }

    async fn to_meta(
        self,
        cx: &Cx,
        asker: &Asker,
        me: &Profile,
        page: Option<String>,
        listing: &str,
    ) {
        if !self.meta {
            return;
        }
        let person = MetaIdentifiers {
            email: me.email.clone(),
            phone: me.phone.clone(),
            external_id: Some(me.id.to_string()),
            apple_linked: Some(self.apple_linked),
        };
        let user = meta_user_data_from_headers(&asker.headers, &asker.ip.0, person);
        let user = user.map_err(|_| "URI malformed");
        let Some(user) = advice(user, "teachers.me.metaLead.send") else {
            return;
        };
        // An hourly rate is not what a lead is worth: 0.
        let custom = json!({
            "content_ids": [listing],
            "content_type": "product",
            "content_category": TEACHERS_CATEGORY_NAME,
            "value": 0,
            "currency": "VND",
        });
        let custom = custom.as_object().cloned();
        deps::send_meta_capi_event(cx, "Lead", None, page.as_deref(), Some(&user), custom).await;
    }

    async fn to_tiktok(
        self,
        cx: &Cx,
        asker: &Asker,
        me: &Profile,
        page_url: Option<String>,
        listing: &str,
    ) {
        if !self.tiktok {
            return;
        }
        let person = TikTokIds {
            email: me.email.clone(),
            apple_linked: Some(self.apple_linked || self.facebook_linked),
            phone: me.phone.clone(),
            external_id: Some(me.id.to_string()),
        };
        let now = DbTime::now().millis();
        let properties = json!({
            "content_type": "product",
            "contents": [{ "content_id": listing, "content_category": TEACHERS_CATEGORY_NAME }],
        });
        let event = TikTokEvent {
            record_names_tiktok: true,
            event_id: None,
            page_url,
            user: Some(tiktok_user(&asker.headers, &asker.ip.0, person, now)),
            properties: properties.as_object().cloned(),
        };
        deps::send_tiktok_event(cx, "CompleteRegistration", event).await;
    }
}

/// What the form reads when a save is refused.
fn refusal(error: SaveError) -> Result<Response, Refusal> {
    let (status, body) = match error {
        SaveError::ReviewSeat => (StatusCode::FORBIDDEN, json!({ "error": "forbidden" })),
        SaveError::Validation(fields) => {
            let body = json!({ "error": "invalid_teacher_profile", "fields": fields });
            (StatusCode::BAD_REQUEST, body)
        }
        SaveError::ProfileChanged => return Ok(conflict("profile_changed")),
        SaveError::NoticeChanged(notice) => {
            let notice = match notice {
                Notice::Publish => "publish",
                Notice::Cover => "cover",
                Notice::Ai => "ai",
            };
            let body = json!({ "error": "notice_changed", "notice": notice });
            (StatusCode::CONFLICT, body)
        }
        SaveError::CoverConflict => return Ok(conflict("cover_changed")),
        SaveError::VideoConflict => return Ok(conflict("video_changed")),
        SaveError::VideoStore => {
            let body = json!({ "error": "video_store_failed" });
            (StatusCode::BAD_GATEWAY, body)
        }
        SaveError::PhotoCheckUnavailable(_) => {
            let body = json!({ "error": "photo_check_unavailable" });
            (StatusCode::SERVICE_UNAVAILABLE, body)
        }
        // `detail` names the field, never the word.
        SaveError::Blocked(PublishBlocked { code, detail }) => {
            let code = code.as_str();
            let status = if code.starts_with("identity_") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            (status, json!({ "error": code, "detail": detail }))
        }
        other => return Err(unexpected(other)),
    };
    Ok(refused(status, &body))
}

// ── DELETE ───────────────────────────────────────────────────────────────────────────────────────────────────────

async fn delete(cx: Cx, me: Profile, _: Request) -> Result<Response, Refusal> {
    let own = cx.clone();
    cx.db
        .run_to_end(async move {
            let gone = delete_teacher_profile(&own, me.id)
                .await
                .map_err(unexpected)?;
            if !gone {
                return Err(no_profile().into());
            }
            Ok(Json(json!({ "ok": true })).into_response())
        })
        .await
}

#[cfg(test)]
#[path = "me_tests.rs"]
mod tests;
