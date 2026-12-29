//! `src/app/api/fb-import/worker/report/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! What the worker read. ⛔ Fenced by the lease: 409 tells a worker that slept through its lease to drop the job.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::Cx,
    fb_import_jobs::{JobEnd, add_reported_items, end_import_job},
    fb_import_shared::{FB_IMPORT_MAX_ITEMS, ReportedItem, WorkerReport, parse_worker_report},
};
use eno_db::{DbError, DbTime};
use eno_guard::{ApiError, code, exports, read_json_within};
use eno_send::mail::{MailMessage, send_mail};
use eno_trust::ai_moderation::Pixels;
use serde_json::json;

use super::fb_import::{MOST_READ, invalid_body, log_failed, unhandled, unkept};
use crate::{fb_import_sort::sort_pending_items, fb_import_worker_auth::worker_authorized};

const PATH: &str = "/api/fb-import/worker/report";
/// A hundred listings, four at a time, with several questions to a model each. What it leaves, the hourly job sorts.
const SORT: Duration = Duration::from_secs(900);
const MAIL: Duration = Duration::from_secs(60);
const ALERT: &str = "Facebook showed the import worker a login or checkpoint page, or a page that looks blocked, so that seller could not be read. Three in a row, or any login or checkpoint page, stops it: then nobody can import until a person logs in again (infra/vn-node/apply-fb-import.sh --login). Facebook has to be answered by a person. Nothing here tries.";

/// What goes on after the answer. A test notes it instead.
pub(super) trait Later: Send + Sync + 'static {
    fn sort(&self, cx: &Cx);
    fn mail(&self, cx: &Cx, message: MailMessage);
}

struct Live<P>(Arc<P>);

impl<P: Pixels + Send + 'static> Later for Live<P> {
    fn sort(&self, cx: &Cx) {
        let (own, pixels) = (cx.clone(), self.0.clone());
        cx.db.spawn_tracked("fb-import.sort", SORT, async move {
            let most = u32::try_from(FB_IMPORT_MAX_ITEMS).unwrap_or(u32::MAX);
            if let Err(error) = sort_pending_items(&own, &*pixels, most).await {
                log_failed(&error, "fb-import.sort.after");
            }
        });
    }

    fn mail(&self, cx: &Cx, message: MailMessage) {
        let own = cx.clone();
        cx.db.spawn_tracked("fb-import.alert", MAIL, async move {
            // It says in the log itself why nothing went out.
            send_mail(&own, &message).await;
        });
    }
}

/// `pixels`: the photo process (package P1), which the server hands in.
pub fn routes(pixels: impl Pixels + Send + 'static) -> Router<Cx> {
    routes_with(Arc::new(Live(Arc::new(pixels))))
}

pub(super) fn routes_with(later: Arc<dyn Later>) -> Router<Cx> {
    let post = async move |State(cx): State<Cx>, request: Request| report(cx, later, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

/// Postgres keeps no NUL: TypeScript answers 500 to one (decision 27).
fn storable(report: &WorkerReport) -> bool {
    let item = |i: &ReportedItem| {
        let texts = [
            &i.description,
            &i.price_amount,
            &i.currency,
            &i.location,
            &i.condition,
        ];
        let texts = texts.into_iter().flatten().chain([&i.title]);
        !texts.chain(&i.photos).any(|text| text.contains('\0'))
    };
    let (WorkerReport::Items {
        job_id, lease_id, ..
    }
    | WorkerReport::Finished { job_id, lease_id }
    | WorkerReport::NotFound { job_id, lease_id }
    | WorkerReport::Unavailable { job_id, lease_id }
    | WorkerReport::Error { job_id, lease_id }) = report;
    let items = match report {
        WorkerReport::Items { items, .. } => items.as_slice(),
        _ => &[],
    };
    !job_id.contains('\0') && !lease_id.contains('\0') && items.iter().all(item)
}

fn alert() -> MailMessage {
    MailMessage {
        to: "support@eno.vn".to_owned(),
        subject: "Import from Facebook: the reading account may need attention".to_owned(),
        html: format!("<p>{ALERT}</p>"),
        text: Some(ALERT.to_owned()),
        ..MailMessage::default()
    }
}

async fn report(cx: Cx, later: Arc<dyn Later>, request: Request) -> Response {
    if !worker_authorized(&cx.config, request.headers()) {
        return ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response();
    }
    let body = read_json_within(request, MOST_READ).await.ok();
    let report = body.as_ref().and_then(parse_worker_report);
    let Some(report) = report.filter(storable) else {
        return invalid_body().into_response();
    };
    let db = cx.db.clone();
    let done = db.run_to_end(async move {
        let held = keep(&cx, &later, report).await?;
        Ok::<_, DbError>(if held {
            unkept(StatusCode::OK, json!({ "ok": true }))
        } else {
            ApiError::new(code!("lease_lost"), StatusCode::CONFLICT).into_response()
        })
    });
    done.await
        .unwrap_or_else(|error| unhandled(&error, PATH, &Method::POST))
}

/// False: the worker no longer holds the job.
async fn keep(cx: &Cx, later: &Arc<dyn Later>, report: WorkerReport) -> Result<bool, DbError> {
    let now = DbTime::now();
    let (job_id, lease_id, end) = match report {
        WorkerReport::Items {
            job_id,
            lease_id,
            items,
        } => return add_reported_items(&cx.db, &job_id, &lease_id, &items, now).await,
        WorkerReport::Finished { job_id, lease_id } => (job_id, lease_id, JobEnd::Finished),
        WorkerReport::NotFound { job_id, lease_id } => (job_id, lease_id, JobEnd::NotFound),
        WorkerReport::Unavailable { job_id, lease_id } => (job_id, lease_id, JobEnd::Unavailable),
        WorkerReport::Error { job_id, lease_id } => (job_id, lease_id, JobEnd::Error),
    };
    if !end_import_job(&cx.db, &job_id, &lease_id, end, now).await? {
        return Ok(false);
    }
    if end != JobEnd::NotFound {
        later.sort(cx);
    }
    if end == JobEnd::Unavailable {
        later.mail(cx, alert());
    }
    Ok(true)
}
