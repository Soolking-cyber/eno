//! `src/app/api/dashboard/route.ts`; unit `area:dashboard#1`, note `area-dashboard-1.md`.
//!
//! The owner's own account: the rail of every page reads `?view=summary`, the pages of the listings the whole answer. ⛔ A 401 means "no
//! session" and nothing else, because the page answers it with a sign-out; a sign-in server that could not be asked is a 503.
//!
//! `/api/dashboard/analytics` stays in TypeScript: nobody is known to call it (decision 59).
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use eno_base::enforcement_machine::{EnforcementState, FLAG_REASONS};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::RequestMemo,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use eno_guard::{ClientIp, Json, bare_500, only_get};
use eno_metrics::dashboard::{DashFull, DashSummary, dashboard_stats_core, dashboard_summary_core};
use eno_session::admin::{Caller, MissingProfile, PhoneCredit, Profile, put_set_cookies};
use eno_teachers::draft::{Progress, teacher_draft_progress};
use eno_trust::{
    dispute::detail_for_reported_side,
    enforcement::get_enforcement,
    trust::{TrustInputs, compute_trust_v2, record_phone_verified},
};
use js_compat::{json, text::utf16_slice, url::Query};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

const PATH: &str = "/api/dashboard";

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

#[derive(Serialize)]
struct Answer<T> {
    dashboard: Option<T>,
}

fn reply(status: StatusCode, dashboard: Option<impl Serialize>) -> Response {
    let kept_by_nobody = [(CACHE_CONTROL, "private, no-store")];
    (status, kept_by_nobody, Json(Answer { dashboard })).into_response()
}

#[derive(Serialize)]
struct Summary {
    #[serde(flatten)]
    summary: DashSummary,
    #[serde(flatten)]
    flags: Flags,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Full {
    #[serde(flatten)]
    dashboard: DashFull,
    #[serde(flatten)]
    flags: Flags,
    enforcement: Enforcement,
    /// None where it could not be worked out.
    trust_progress: Option<TrustProgress>,
}

/// Which rows the rail shows. In both views, from one place.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Flags {
    /// Opens nothing: every admin page asks again.
    is_admin: bool,
    has_visa: bool,
    has_teacher: bool,
    /// ⛔ How far, never an answer: the browser keeps this.
    teacher_draft: Option<Progress>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Enforcement {
    state: EnforcementState,
    until: Option<DbTime>,
    action: Option<Action>,
    open_reports: Vec<OpenReport>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct Action {
    id: String,
    state: String,
    reason: String,
    notice: Option<String>,
    created_at: DbTime,
    expires_at: Option<DbTime>,
    appealed_at: Option<DbTime>,
    appeal_outcome: Option<String>,
}

/// ⛔ Never who reported.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenReport {
    id: String,
    reason: String,
    detail: Option<String>,
    created_at: DbTime,
    evidence_until: Option<DbTime>,
    listing: Option<Reported>,
}

#[derive(Serialize)]
struct Reported {
    id: String,
    title: String,
    /// The first of the stored pictures, whatever stands there.
    image: Value,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReportRow {
    id: String,
    reason: String,
    detail: Option<String>,
    created_at: DbTime,
    evidence_until: Option<DbTime>,
    listing_id: Option<String>,
    title: Option<String>,
    images: Option<String>,
}

/// What the next step of trust asks for, which the page cannot work out itself.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrustProgress {
    transactions365: u32,
    distinct_buyer_reviews: u32,
    response_wilson: f64,
    account_age_days: f64,
    phone_verified: bool,
    has_recent_confirmed_report: bool,
    has_scam_hold: bool,
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get =
        async move |State(cx): State<Cx>, request: Request| dashboard(&cx, &auth, request).await;
    Router::new().route(PATH, only_get(get))
}

/// `GET /api/dashboard`
async fn dashboard(cx: &Cx, auth: &Auth, request: Request) -> Response {
    let http = match auth.get_or_init(|| SupabaseHttp::new(&cx.config)) {
        Ok(Some(http)) => http,
        // `createSupabaseServer()` throws, and nothing here catches it.
        _ => {
            tracing::error!(path = PATH, "no sign-in with these settings");
            return bare_500();
        }
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let credit = Arc::new(Credit(cx.db.clone()));
    let caller = Caller::new(cx, http, request.headers(), visitor).with_credit(credit);
    let query = Query::parse(request.uri().query().unwrap_or_default());
    let only_summary = query.get("view") == Some("summary");
    let mut answer = answer(cx, &caller, only_summary)
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, path = PATH, "a request failed");
            bare_500()
        });
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn answer(cx: &Cx, caller: &Caller, only_summary: bool) -> Result<Response, Error> {
    let Some(profile) = caller.profile().await? else {
        let status = match caller.missing_profile_reason().await {
            MissingProfile::None => StatusCode::UNAUTHORIZED,
            MissingProfile::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        return Ok(reply(status, None::<Summary>));
    };
    let by_claims = caller.admin_by_claims().await;
    if only_summary {
        let (summary, flags) = tokio::try_join!(
            async { Ok(dashboard_summary_core(&cx.db, &profile).await?) },
            flags(cx, caller, profile.id, by_claims),
        )?;
        let dashboard = Some(Summary { summary, flags });
        return Ok(reply(StatusCode::OK, dashboard));
    }
    let dashboard = Some(full(cx, caller, &profile, by_claims).await?);
    Ok(reply(StatusCode::OK, dashboard))
}

async fn full(cx: &Cx, caller: &Caller, profile: &Profile, by_claims: bool) -> Result<Full, Error> {
    let memo = RequestMemo::default();
    let trust = async {
        let trust = compute_trust_v2(&cx.db, profile.id).await;
        Ok(trust.unwrap_or_else(|error| {
            tracing::warn!(%error, path = PATH, "no trust progress");
            None
        }))
    };
    let (dashboard, trust) = tokio::try_join!(
        dashboard_stats_core(cx, Some(&memo), profile, by_claims),
        trust
    )?;
    let seller = dashboard.summary.seller.as_ref();
    let seller = seller.map(|seller| seller.id.as_str());
    let (enforcement, flags) = tokio::try_join!(
        async { Ok(enforcement(&cx.db, profile.id, seller).await?) },
        flags(cx, caller, profile.id, by_claims),
    )?;
    Ok(Full {
        dashboard,
        flags,
        enforcement,
        trust_progress: trust.map(|trust| progress(&trust.inputs)),
    })
}

fn progress(i: &TrustInputs) -> TrustProgress {
    TrustProgress {
        transactions365: i.tier.transactions365,
        distinct_buyer_reviews: i.tier.distinct_buyer_reviews,
        response_wilson: i.tier.response_wilson,
        account_age_days: i.tier.account_age_days.floor(),
        phone_verified: i.phone_verified,
        has_recent_confirmed_report: i.tier.reports90.count > 0 || i.tier.reports180.count > 0,
        has_scam_hold: i.tier.has_scam_hold,
    }
}

/// `by_claims`: what the token says. The sign-in server is asked only about somebody it calls an admin.
async fn flags(cx: &Cx, caller: &Caller, profile: Uuid, by_claims: bool) -> Result<Flags, Error> {
    let teacher = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(&cx.db);
    let (teacher, draft) = tokio::join!(teacher, teacher_draft_progress(&cx.db, profile));
    let has_teacher = teacher.map_err(DbError::from)?.is_some();
    Ok(Flags {
        is_admin: by_claims && caller.admin().await.is_some(),
        has_visa: has_visa_application(&cx.db, profile).await,
        has_teacher,
        teacher_draft: draft.filter(|_| !has_teacher),
    })
}

/// `userHasVisaApplication` of `src/lib/visa/records.ts`, a file without a unit (decision 60). Without an answer no: the row would lead to
/// a page that fails as well.
async fn has_visa_application(db: &Db, profile: Uuid) -> bool {
    let found: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM visa_applications WHERE user_id = $1)")
            .bind(profile)
            .fetch_one(db)
            .await;
    found.unwrap_or_else(|error| {
        let error = DbError::from(error);
        tracing::error!(%error, "[visa] hasApplication check failed");
        false
    })
}

/// What the account may not do, why, and the reports that wait for the seller's word.
async fn enforcement(db: &Db, profile: Uuid, seller: Option<&str>) -> Result<Enforcement, DbError> {
    let (state, until) = get_enforcement(db, profile).await?;
    let action = if state == EnforcementState::GoodStanding {
        None
    } else {
        // ⛔ The silent notes for the review team stay out: the seller must never read one.
        sqlx::query_as(
            r#"SELECT id, state, reason, "adminNote" AS notice, "createdAt", "expiresAt", "appealedAt", "appealOutcome"
               FROM "EnforcementAction" WHERE "profileId" = $1 AND status = 'active' AND reason <> ALL($2)
               ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
        )
        .bind(profile)
        .bind(FLAG_REASONS)
        .fetch_optional(db)
        .await?
    };
    // Without a shop `$2` is NULL and equals nothing.
    let reports: Vec<ReportRow> = sqlx::query_as(
        r#"SELECT r.id, r.reason, r.detail, r."createdAt", r."evidenceUntil", l.id AS "listingId", l.title, l.images
           FROM "Report" r LEFT JOIN "Listing" l ON l.id = r."listingId"
           WHERE r.status = 'open' AND r."sellerRespondedAt" IS NULL AND (r."targetProfileId" = $1 OR r."targetSellerId" = $2)
           ORDER BY r."createdAt", r.id LIMIT 5"#,
    )
    .bind(profile)
    .bind(seller.filter(|id| !id.is_empty()))
    .fetch_all(db)
    .await?;
    Ok(Enforcement {
        state,
        until,
        action,
        open_reports: reports.into_iter().map(open_report).collect(),
    })
}

fn open_report(r: ReportRow) -> OpenReport {
    let detail = r.detail.as_deref().and_then(detail_for_reported_side);
    let image = first_image(r.images.as_deref());
    let listing = r.listing_id.zip(r.title);
    OpenReport {
        id: r.id,
        reason: r.reason,
        detail: detail.map(str::to_owned),
        created_at: r.created_at,
        evidence_until: r.evidence_until,
        listing: listing.map(|(id, title)| Reported { id, title, image }),
    }
}

/// `JSON.parse(images || '[]')[0] ?? null`, and null where that throws.
fn first_image(images: Option<&str>) -> Value {
    let images = images.filter(|images| !images.is_empty());
    let first = match images.map(json::parse) {
        Some(Ok(Value::Array(images))) => images.into_iter().next(),
        Some(Ok(Value::Object(mut images))) => images.remove("0"),
        Some(Ok(Value::String(text))) if !text.is_empty() => {
            Some(utf16_slice(&text, 0, Some(1)).into())
        }
        _ => None,
    };
    first.unwrap_or_default()
}

#[cfg(test)]
#[path = "dashboard_tests.rs"]
mod tests;
