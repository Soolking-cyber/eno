//! `src/app/api/cron/saved-search-alerts/route.ts`; unit `area:cron-saved-search-alerts#1`, note `area-cron-saved-search-alerts-1.md`.
//!
//! Every saved search with alerts on: how many listings are new since its last alert; if any, one row for the bell, the search's cursor
//! moved to the run's start, and a push.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4); at most four searches at once, not ten (decision 5);
//! searches with the same cursor are read in the order of their ids; a stored value of the wrong type skips its search
//! ([`refused_types`]).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::{Arc, OnceLock};

use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Router};
use eno_base::admin_macros::{Locale2, pick_locale};
use eno_base::edition::EditionConfig;
use eno_base::lang_pinned::{VI_PILOT, localized_href};
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::sqlx;
use eno_db::{Db, DbError, DbTime, cuid};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_trust::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use futures_util::{StreamExt, stream};
use js_compat::{json, text};
use serde::Serialize;
use serde_json::Map;
use uuid::Uuid;

use crate::saved_search::{SavedSearchParams, to_url_params};
use crate::saved_search_where::{
    Reads, WhereError, build_listing_where, count, refused_types, scoped,
};

const PATH: &str = "/api/cron/saved-search-alerts";
/// Safety cap per run.
const MAX_SEARCHES: i64 = 5000;
const AT_ONCE: usize = 4;

/// The edition's scope and the district names, made on the first run: [`Cx`] has no place for them.
type Kept = Arc<OnceLock<(EditionScope, DistrictDirectory)>>;

pub fn routes() -> Router<Cx> {
    let router = Router::new()
        .route(PATH, only_get(get))
        .layer(Extension(Kept::default()));
    without_head(router)
}

/// `sendPushToProfile`; the tests stand in for it.
trait Push: Clone + Send + Sync + 'static {
    fn send(
        &self,
        profile: Uuid,
        input: PushInput,
    ) -> impl Future<Output = Result<u32, DbError>> + Send;
}

#[derive(Clone)]
struct Devices(Cx);

impl Push for Devices {
    async fn send(&self, profile: Uuid, input: PushInput) -> Result<u32, DbError> {
        send_push_to_profile(&self.0, profile, input, &PushDelivery::default()).await
    }
}

#[derive(Debug, PartialEq, Serialize)]
struct Done {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    searches: Option<usize>,
    notified: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pushed: Option<u32>,
}

#[derive(sqlx::FromRow)]
struct Search {
    id: String,
    #[sqlx(rename = "profileId")]
    profile_id: Uuid,
    label: String,
    params: String,
    #[sqlx(rename = "lastNotifiedAt")]
    last_notified_at: DbTime,
    locale: Option<String>,
}

#[derive(Debug)]
enum Failed {
    Where(WhereError),
    Db(DbError),
    Other(String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Where(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
            Self::Other(words) => f.write_str(words),
        }
    }
}

impl From<WhereError> for Failed {
    fn from(error: WhereError) -> Self {
        Self::Where(error)
    }
}

impl From<DbError> for Failed {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

struct Run<P> {
    cx: Cx,
    kept: Kept,
    push: P,
    start: DbTime,
    memo: RequestMemo,
}

impl<P: Push> Run<P> {
    /// The reads of the run; an error where the edition is not set up, which in TypeScript fails each search.
    fn reads(&self) -> Result<Reads<'_>, Failed> {
        let (edition, districts) = match self.kept.get() {
            Some(kept) => kept,
            None => {
                let config =
                    EditionConfig::from_env(|name| self.cx.config.get(name).map(str::to_owned))
                        .map_err(|error| Failed::Other(error.to_string()))?;
                self.kept.get_or_init(|| {
                    let edition = EditionScope::new(self.cx.db.clone(), &config);
                    let districts = DistrictDirectory::new(self.cx.db.clone(), edition.clone());
                    (edition, districts)
                })
            }
        };
        Ok(Reads {
            db: &self.cx.db,
            edition,
            districts,
            memo: &self.memo,
        })
    }

    /// How many listings are new for this search. `None`: its text is no JSON, which is passed over without a word.
    async fn matches(&self, search: &Search) -> Result<Option<(SavedSearchParams, i64)>, Failed> {
        let Ok(stored) = json::parse(&search.params) else {
            return Ok(None);
        };
        if let Some(field) = refused_types(&stored) {
            return Err(WhereError::Refused(field).into());
        }
        let params = match SavedSearchParams::from_stored(&search.params) {
            Ok(Some(params)) => params,
            Ok(None) => return Err(Failed::Other("the stored search is null".to_owned())),
            Err(_) => return Ok(None),
        };
        let reads = self.reads()?;
        let filter = build_listing_where(reads, &params, true).await?;
        let since = Scalar::Time(search.last_notified_at);
        let new = ListingWhere::And(vec![
            filter,
            ListingWhere::Is(Column::CreatedAt, Test::Above(since)),
        ]);
        let new = scoped(reads, new).await.map_err(WhereError::from)?;
        let n = count(reads.db, &new).await?;
        Ok(Some((params, n)))
    }

    /// The bell's row and the cursor, both or neither.
    async fn record(
        &self,
        search: &Search,
        title: String,
        body: String,
        url: String,
    ) -> Result<(), Failed> {
        let (id, profile, start) = (search.id.clone(), search.profile_id, self.start);
        let db: &Db = &self.cx.db;
        db.transaction(move |tx| {
            Box::pin(async move {
                sqlx::query(
                    r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, url, read, "createdAt")
                       VALUES ($1, $2, 'saved_search', $3, $4, $5, false, $6)"#,
                )
                .bind(cuid())
                .bind(profile)
                .bind(title)
                .bind(body)
                .bind(url)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                let moved =
                    sqlx::query(r#"UPDATE "SavedSearch" SET "lastNotifiedAt" = $1 WHERE id = $2"#)
                        .bind(start)
                        .bind(id)
                        .execute(&mut **tx)
                        .await
                        .map_err(DbError::from)?;
                // Deleted while the run was on it: Prisma's update throws, and the row for the bell goes with it.
                if moved.rows_affected() != 1 {
                    return Err(Failed::Other("the saved search is gone".to_owned()));
                }
                Ok(())
            })
        })
        .await
    }

    /// `(notified, pushed)` of one search.
    async fn alert(&self, search: &Search) -> Result<(u32, u32), Failed> {
        let Some((params, n)) = self.matches(search).await? else {
            return Ok((0, 0));
        };
        if n == 0 {
            return Ok((0, 0));
        }
        let label = &search.label;
        let title = if n == 1 {
            "🔔 New match for your saved search".to_owned()
        } else {
            format!("🔔 {n} new matches for your saved search")
        };
        let body = format!("{label} — tap to view.");
        let locale = search.locale.as_deref();
        let variant = if locale == Some("vi") { "vi" } else { "en" };
        let link = format!("/?{}", to_url_params(&params));
        let url = localized_href(&link, variant, &VI_PILOT);
        self.record(search, title.clone(), body.clone(), url.clone())
            .await?;
        // The bell row stays English; the push is read on a lock screen, as it is.
        let (title, body) = match pick_locale(locale) {
            Locale2::Vi if n == 1 => (
                "🔔 Có tin mới khớp với tìm kiếm đã lưu".to_owned(),
                format!("{label} — chạm để xem."),
            ),
            Locale2::Vi => (
                format!("🔔 {n} tin mới khớp với tìm kiếm đã lưu"),
                format!("{label} — chạm để xem."),
            ),
            _ => (title, body),
        };
        let input = PushInput {
            title: PushText::Plain(title),
            body: Some(PushText::Plain(body)),
            url: Some(url),
            tag: Some(format!("eno-saved-{}", search.id)),
            badge: None,
            silent: None,
            ring: None,
        };
        // A push that fails must not alert again.
        let sent = self.push.send(search.profile_id, input).await;
        let sent = sent.unwrap_or_else(|error| {
            let id = &search.id;
            tracing::error!("[cron] saved-search push failed for {id} {error}");
            0
        });
        Ok((1, sent))
    }

    async fn all(self) -> Result<Done, Error> {
        let searches: Vec<Search> = sqlx::query_as(
            r#"SELECT s.id, s."profileId", s.label, s.params, s."lastNotifiedAt", p.locale
               FROM "SavedSearch" s LEFT JOIN "Profile" p ON p.id = s."profileId"
               WHERE s.notify = true ORDER BY s."lastNotifiedAt" ASC, s.id ASC LIMIT $1"#,
        )
        .bind(MAX_SEARCHES)
        .fetch_all(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        if searches.is_empty() {
            return Ok(Done {
                ok: true,
                searches: None,
                notified: 0,
                pushed: None,
            });
        }
        let found = searches.len();
        // Each search's work owns what it reads, so that the whole run can move into a task of its own.
        let run = Arc::new(self);
        let each = searches.into_iter().map(move |search| {
            let run = Arc::clone(&run);
            async move {
                run.alert(&search).await.unwrap_or_else(|error| {
                    let id = &search.id;
                    tracing::error!("[cron] saved-search alert failed for {id} {error}");
                    (0, 0)
                })
            }
        });
        let ends: Vec<(u32, u32)> = stream::iter(each).buffered(AT_ONCE).collect().await;
        let (notified, pushed) = ends.iter().fold((0, 0), |(n, p): (u32, u32), (a, b)| {
            (n.saturating_add(*a), p.saturating_add(*b))
        });
        Ok(Done {
            ok: true,
            searches: Some(found),
            notified,
            pushed: Some(pushed),
        })
    }
}

/// The whole run, in a task of its own: a caller that hangs up does not stop it half way.
async fn run<P: Push>(cx: Cx, kept: Kept, push: P) -> Result<Done, Error> {
    let start = DbTime::now();
    let db = cx.db.clone();
    let memo = RequestMemo::new();
    db.run_to_end(
        Run {
            cx,
            kept,
            push,
            start,
            memo,
        }
        .all(),
    )
    .await
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs. A second `?` belongs
/// to the first name, and `parse_query` takes one away.
fn asks_for_dry_run(query: Option<&str>) -> bool {
    let query = js_compat::url::parse_query(&format!("?{}", query.unwrap_or_default()));
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let value = text::trim(value).to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

async fn serve<P: Push>(
    cx: Cx,
    kept: Kept,
    push: P,
    query: Option<&str>,
    headers: &HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), headers) {
        return ApiError::not_cron().into_response();
    }
    if asks_for_dry_run(query) {
        return ApiError::bad_request().into_response();
    }
    match run(cx, kept, push).await {
        Ok(done) => Json(done).into_response(),
        Err(error) => {
            let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
            let context = context.map(|(name, value)| (name.to_owned(), value.into()));
            let error = ErrorInfo {
                name: Some("Error".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, Map::from_iter(context));
            ApiError::internal().into_response()
        }
    }
}

async fn get(
    State(cx): State<Cx>,
    Extension(kept): Extension<Kept>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let push = Devices(cx.clone());
    serve(cx, kept, push, query.as_deref(), &headers).await
}

#[cfg(test)]
#[path = "cron_saved_search_alerts_tests.rs"]
mod tests;
