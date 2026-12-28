//! `src/app/api/report/appeal/route.ts`; unit `area:report#1`, note `area-report-1.md`.
//!
//! The reported side asks for a decided case to be looked at again, with its words and pictures. The same case opens again, with a new window
//! for the evidence of both sides.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::listing_image::listing_object_key;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbErrorKind, DbTime};
use eno_guard::{ApiError, Json, Limit, code, enforce, exports, read_json_within};
use eno_session::admin::Caller;
use eno_trust::dispute::{Notice, WINDOW_MS, notify};
use js_compat::{
    json::stringify,
    text::{trim, utf16_len, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::report::{Door, MAX_BODY, Stop, answer, storable};

pub(super) const PER_PERSON: Limit = Limit {
    bucket: "appeal",
    max: 10,
    window_sec: 3600,
    // ⛔ Not strict: this is how the reported side is heard.
    strict: false,
};
/// In UTF-16 units, as [`MIN_NOTE`].
const MAX_NOTE: usize = 2000;
const MIN_NOTE: usize = 5;
const MAX_IMAGES: usize = 6;

/// Another case of the same reporter about the same thing is open; one person has one open case for each thing.
const NEWER_REPORT_OPEN: Stop = Stop::Text(StatusCode::CONFLICT, "newer_report_open");

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let Some(caller) = door.caller(&cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        let path = request.uri().path().to_owned();
        let done = appeal(&cx, &caller, request).await;
        answer(done, &caller, &path)
    };
    Router::new().route("/api/report/appeal", exports().post(post).done())
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Decided {
    target_profile_id: Option<Uuid>,
    reporter_profile_id: Option<Uuid>,
    status: String,
    appealed_at: Option<DbTime>,
}

async fn appeal(cx: &Cx, caller: &Caller, request: Request) -> Result<Response, Stop> {
    let me = caller.profile_id().await.filter(|me| !me.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    enforce(&cx.db, &PER_PERSON, me).await?;
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL");
    let appeal = Appeal::read(&body, host.unwrap_or_default())?;

    let case = sqlx::query_as::<_, Decided>(
        r#"SELECT "targetProfileId", "reporterProfileId", status, "appealedAt" FROM "Report" WHERE id = $1"#,
    );
    let case = case.bind(storable(&appeal.report));
    let case = case.fetch_optional(&cx.db).await?;
    let case = case.ok_or(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))?;
    // As texts: a session may name something that is no account.
    if case
        .target_profile_id
        .map(|target| target.to_string())
        .as_deref()
        != Some(me)
    {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    if case.status == "open" {
        // Sent before, and nobody has looked at it yet.
        if case.appealed_at.is_some() {
            return Ok(Json(json!({ "ok": true, "already": true })).into_response());
        }
        // The dispute room is the place to answer an open case. An appeal would start its window again.
        return Err(ApiError::new(code!("not_decided"), StatusCode::CONFLICT).into());
    }
    // To its end, also when the visitor leaves: the reporter must hear that the case is open again.
    let own = cx.clone();
    let work = async move { reopen(&own, &appeal, case.reporter_profile_id).await };
    cx.db.run_to_end(work).await
}

pub(super) struct Appeal {
    report: String,
    note: String,
    /// The column: a JSON list of public addresses in our own storage, or NULL.
    images: Option<String>,
}

impl Appeal {
    /// `host`: the storage address of the settings.
    pub(super) fn read(body: &Value, host: &str) -> Result<Self, Stop> {
        let text = |name: &str| {
            let value = body.get(name).filter(|value| truthy(Some(value)));
            value.map_or_else(String::new, |value| trim(&to_text(Some(value))).to_owned())
        };
        let (report, note) = (text("reportId"), utf16_truncate(&text("note"), MAX_NOTE));
        if report.is_empty() || utf16_len(&note) < MIN_NOTE {
            return Err(ApiError::new(code!("missing_fields"), StatusCode::BAD_REQUEST).into());
        }
        // PostgreSQL does not store it.
        if note.contains('\0') {
            return Err(ApiError::bad_request().into());
        }
        let ours = |url: &&str| {
            listing_object_key(url, host).is_some_and(|object| object.bucket == "listings")
        };
        let images = body.get("images").and_then(Value::as_array);
        let images = images.into_iter().flatten().filter_map(Value::as_str);
        let images: Vec<&str> = images.filter(ours).take(MAX_IMAGES).collect();
        let images = (!images.is_empty()).then(|| stringify(&images));
        Ok(Self {
            report,
            note,
            images: images.transpose().map_err(Error::from)?,
        })
    }
}

async fn reopen(cx: &Cx, appeal: &Appeal, reporter: Option<Uuid>) -> Result<Response, Stop> {
    let now = DbTime::now();
    let opened = sqlx::query(
        r#"UPDATE "Report" SET status = 'open', "appealNote" = $2, "appealImages" = $3, "appealedAt" = $4, "resolvedBy" = NULL,
             "resolvedAt" = NULL, "decisionNote" = NULL, "evidenceUntil" = $5, "lastMessageAt" = $4 WHERE id = $1"#,
    )
    .bind(&appeal.report)
    .bind(&appeal.note)
    .bind(&appeal.images)
    .bind(now)
    .bind(DbTime::from_millis(now.millis() + WINDOW_MS))
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from);
    match opened {
        Ok(done) if done.rows_affected() > 0 => {}
        Ok(_) => return Err(Error::Other("the case has gone".to_owned()).into()),
        // Nothing is written and nothing lapses: an appeal has no last day.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            return Err(NEWER_REPORT_OPEN);
        }
        Err(error) => return Err(error.into()),
    }
    if let Some(reporter) = reporter {
        notify(cx, reporter, &appeal.report, Notice::NewMessage).await;
    }
    Ok(Json(json!({ "ok": true })).into_response())
}
