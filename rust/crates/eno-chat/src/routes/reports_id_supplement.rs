//! `src/app/api/reports/[id]/supplement/route.ts`; unit `area:reports#1`, note `area-reports-1.md`.
//!
//! The reporter adds words and pictures to an own report that is still open. They go behind `Report.detail` under a line with the time, for
//! the review team only: `eno_trust::dispute::detail_for_reported_side` cuts them off again for the other side.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::listing_image::is_listing_image_url;
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within};
use eno_session::admin::Caller;
use js_compat::{
    date::to_iso_string,
    text::{trim, utf16_len, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::report::{Door, Stop, answer, storable};

const PER_PERSON: Limit = Limit {
    bucket: "report-supplement",
    max: 10,
    window_sec: 3600,
    strict: false,
};
/// In UTF-16 units, as [`MIN_TEXT`] and [`DETAIL_CAP`].
const MAX_TEXT: usize = 2000;
const MIN_TEXT: usize = 3;
const MAX_IMAGES: usize = 6;
const DETAIL_CAP: usize = 6000;
/// Two sends at once: the later one reads again and appends after the earlier.
const ATTEMPTS: usize = 5;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let Some(caller) = door.caller(&cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        let path = request.uri().path().to_owned();
        let done = supplement(&cx, &caller, id, request).await;
        answer(done, &caller, &path)
    };
    let post = exports().post(post).done();
    Router::new().route("/api/reports/{id}/supplement", post)
}

async fn supplement(
    cx: &Cx,
    caller: &Caller,
    id: String,
    request: Request,
) -> Result<Response, Stop> {
    let me = caller.profile_id().await.filter(|me| !me.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    enforce(&cx.db, &PER_PERSON, me).await?;
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL");
    let more = Supplement::read(&body, host.unwrap_or_default())?;
    let more = more.addition(DbTime::now().millis())?;
    let (own, me) = (cx.clone(), me.to_owned());
    // To its end, also when the visitor leaves.
    cx.db
        .run_to_end(async move { append(&own, &id, &me, &more).await })
        .await
}

struct Supplement {
    text: String,
    /// Public addresses of pictures in our own storage.
    images: Vec<String>,
}

impl Supplement {
    /// `host`: the storage address of the settings.
    fn read(body: &Value, host: &str) -> Result<Self, ApiError> {
        let text = body.get("text").filter(|text| truthy(Some(text)));
        let text = text.map_or_else(String::new, |text| to_text(Some(text)));
        let text = utf16_truncate(trim(&text), MAX_TEXT);
        let images = body.get("images").and_then(Value::as_array);
        let images = images.into_iter().flatten();
        let images = images.filter(|url| is_listing_image_url(url, host));
        let images = images.filter_map(Value::as_str).map(str::to_owned);
        let images: Vec<String> = images.take(MAX_IMAGES).collect();
        if utf16_len(&text) < MIN_TEXT && images.is_empty() {
            return Err(ApiError::new(
                code!("missing_fields"),
                StatusCode::BAD_REQUEST,
            ));
        }
        // PostgreSQL does not store it.
        if text.contains('\0') {
            return Err(ApiError::bad_request());
        }
        Ok(Self { text, images })
    }

    /// `reportAddition` of `src/lib/report-detail.ts`.
    fn addition(&self, now: i64) -> Result<String, Error> {
        // Exact: a time that JavaScript has is far below 2^53.
        #[allow(clippy::cast_precision_loss)]
        let stamp = to_iso_string(now as f64);
        let stamp = stamp.ok_or_else(|| Error::Other("no such time".to_owned()))?;
        let stamp = utf16_truncate(&stamp, 16).replacen('T', " ", 1);
        let mut addition = format!("[Update {stamp}]");
        if !self.text.is_empty() {
            addition.push('\n');
            addition.push_str(&self.text);
        }
        for url in &self.images {
            addition.push_str("\n📷 ");
            addition.push_str(url);
        }
        Ok(addition)
    }
}

/// `None` when the report is full: refused whole, because a cut addition would look accepted.
fn joined(filed: Option<&str>, addition: &str) -> Option<String> {
    let detail = match filed.filter(|filed| !filed.is_empty()) {
        Some(filed) => format!("{filed}\n\n{addition}"),
        None => addition.to_owned(),
    };
    (utf16_len(&detail) <= DETAIL_CAP).then_some(detail)
}

async fn append(cx: &Cx, id: &str, me: &str, addition: &str) -> Result<Response, Stop> {
    for _ in 0..ATTEMPTS {
        let report = sqlx::query_as::<_, (Option<Uuid>, String, Option<String>)>(
            r#"SELECT "reporterProfileId", status, detail FROM "Report" WHERE id = $1"#,
        );
        let report = report.bind(storable(id)).fetch_optional(&cx.db).await?;
        let (reporter, status, filed) =
            report.ok_or(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))?;
        // As texts: a session may name something that is no account.
        if reporter.map(|reporter| reporter.to_string()).as_deref() != Some(me) {
            return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
        }
        if status != "open" {
            return Err(ApiError::new(code!("already_resolved"), StatusCode::CONFLICT).into());
        }
        let detail = joined(filed.as_deref(), addition).ok_or(ApiError::too_large())?;
        // ⛔ Only over the text just read, on a case still open: a send or a decision in between is never overwritten.
        let kept = sqlx::query(
            r#"UPDATE "Report" SET detail = $2 WHERE id = $1 AND status = 'open' AND detail IS NOT DISTINCT FROM $3"#,
        );
        let kept = kept.bind(id).bind(detail).bind(&filed);
        if kept.execute(cx.db.one_write()).await?.rows_affected() > 0 {
            return Ok(Json(json!({ "ok": true })).into_response());
        }
    }
    Err(Error::Other("report supplement: the report kept changing".to_owned()).into())
}

#[cfg(test)]
#[path = "reports_id_supplement_tests.rs"]
mod tests;
