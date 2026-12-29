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
use eno_db::{Db, DbError, DbErrorKind, DbTime};
use eno_guard::{ApiError, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within};
use eno_session::admin::Caller;
use eno_trust::dispute::{Notice, notify};
use js_compat::{
    json::stringify,
    text::{trim, utf16_len, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::report::{Door, Stop, answer, storable};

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
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL");
    let appeal = Appeal::read(&body, host.unwrap_or_default())?;

    let case = Decided::read(&cx.db, &appeal.report).await?;
    // As texts: a session may name something that is no account.
    let me = case.target_profile_id.filter(|own| own.to_string() == me);
    let me = me.ok_or(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN))?;
    if case.status == "open" {
        return case.already_open();
    }
    // To its end, also when the visitor leaves: the reporter must hear that the case is open again.
    let own = cx.clone();
    let work = async move { reopen(&own, &appeal, me, case.reporter_profile_id).await };
    cx.db.run_to_end(work).await
}

impl Decided {
    async fn read(db: &Db, report: &str) -> Result<Self, Stop> {
        let case = sqlx::query_as::<_, Self>(
            r#"SELECT "targetProfileId", "reporterProfileId", status, "appealedAt" FROM public.report_to_appeal($1)"#,
        );
        let case = case.bind(storable(report)).fetch_optional(db).await?;
        Ok(case.ok_or(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))?)
    }

    fn already_open(&self) -> Result<Response, Stop> {
        // Sent before, and nobody has looked at it yet.
        if self.appealed_at.is_some() {
            return Ok(Json(json!({ "ok": true, "already": true })).into_response());
        }
        // The dispute room is the place to answer an open case. An appeal would start its window again.
        Err(ApiError::new(code!("not_decided"), StatusCode::CONFLICT).into())
    }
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

async fn reopen(
    cx: &Cx,
    appeal: &Appeal,
    me: Uuid,
    reporter: Option<Uuid>,
) -> Result<Response, Stop> {
    let opened = sqlx::query_scalar::<_, bool>("SELECT public.appeal_report($1, $2, $3, $4)")
        .bind(&appeal.report)
        .bind(me)
        .bind(&appeal.note)
        .bind(&appeal.images)
        .fetch_one(cx.db.one_write())
        .await
        .map_err(DbError::from);
    match opened {
        Ok(true) => {}
        // Opened since it was read, as a rule by the same appeal sent twice.
        Ok(false) => {
            let case = Decided::read(&cx.db, &appeal.report).await?;
            return if case.status == "open" {
                case.already_open()
            } else {
                Err(Error::Other("the case kept changing".to_owned()).into())
            };
        }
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
