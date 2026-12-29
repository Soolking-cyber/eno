//! `src/app/api/cron/haga-sync/route.ts`; unit `area:cron-haga-sync#1`, note `area-cron-haga-sync-1.md`.
//!
//! Nightly: HAGA SMARTECH's catalogue onto `/hagasmartech`. What the night does is [`run_haga_sync`]; here is who may start
//! it and what it is given: HAGA's site, the key-value store, the identity gate, the photo host and the page refresh.
//!
//! The photos need the photo process, `eno_photos::Photos` with `for_timers`, so that a night keeps nobody waiting; [`routes`] asks for it.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4), and the pages are refreshed once,
//! after the run, through `/api/internal/purge` (decision 10).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_ai::import_photo_check::{
    HOST_EDGE, ImageSizeFloor, ImageVerdict, image_verdict, measure_image,
};
use eno_base::edition::EditionConfig;
use eno_base::log::{ErrorInfo, log_error};
use eno_bridge::{Pattern, Purge};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbError};
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use eno_trust::compliance_publish_block_response::IdentityCode;
use eno_trust::compliance_seller_publish_gate::{Decision, seller_publish_decision};
use eno_trust::listing_photo_queue::enqueue_photo_checks;
use js_compat::text;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::haga_read::{HAGA_UA, HagaFetch, HagaResponse};
use crate::haga_sync::{
    HAGA_PHOTO_FLOOR, HagaEffects, HagaSyncResult, Live, PgHagaDb, run_haga_sync,
};
use crate::host_product_image::ImageHost;

const PATH: &str = "/api/cron/haga-sync";
/// A page is about 180 KB, a photo under 2 MB: a bigger answer is refused, never kept whole.
const PAGE_MAX: usize = 4 * 1024 * 1024;
const PHOTO_MAX: usize = 20 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);
const LISTINGS_BUCKET: &str = "listings";
const NO_STORAGE: &str =
    "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY";

/// The photo process, as both halves of the night ask it: measuring and hosting.
pub trait PhotoProcess:
    eno_ai::import_photo_check::Pixels
    + crate::host_product_image::Pixels
    + Clone
    + Send
    + Sync
    + 'static
{
}

impl<P> PhotoProcess for P where
    P: eno_ai::import_photo_check::Pixels
        + crate::host_product_image::Pixels
        + Clone
        + Send
        + Sync
        + 'static
{
}

/// `readDryRun(url, true)` of `route()`. Whoever types something with "dry" in it that is not understood gets a 400, never a
/// real run.
fn read_dry_run(query: &str) -> Result<bool, ApiError> {
    let mut dry = false;
    // `parse_query` takes one `?` off the front; a second one belongs to the first name, as in `new URL(url).searchParams`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        match text::trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return Err(ApiError::bad_request()),
        }
    }
    Ok(dry)
}

fn failure(error: Failure, max: usize) -> String {
    match error {
        Failure::TooLarge => format!("response over {max} bytes"),
        other => other.to_string(),
    }
}

/// One question to HAGA. No redirect is followed: a 3xx answers as itself, so a request never leaves HAGA's site. The body of
/// anything but a 200 is not read.
async fn page(fetch: &Fetch, url: &str, post_body: Option<String>) -> Result<HagaResponse, String> {
    let call = match post_body {
        None => Call::get(url),
        Some(body) if body.is_empty() => Call::post(url),
        Some(body) => Call::post(url).body("application/x-www-form-urlencoded", body),
    };
    let call = call.agent(HAGA_UA).redirects(Redirects::HandBack);
    let reply = fetch
        .send(call, Bounds::new(TIME_LIMIT, PAGE_MAX))
        .await
        .map_err(|e| failure(e, PAGE_MAX))?;
    let (status, url) = (reply.status(), reply.url().to_owned());
    let text = if status == 200 {
        let body = reply.bytes().await.map_err(|e| failure(e, PAGE_MAX))?;
        String::from_utf8_lossy(&body).into_owned()
    } else {
        String::new()
    };
    Ok(HagaResponse { status, text, url })
}

/// A photo at `encodeURI(url)`; `None` for anything but a 2xx.
async fn photo(fetch: &Fetch, url: &str) -> Result<Option<Vec<u8>>, String> {
    let call = Call::get(js_compat::url::encode_uri(url))
        .agent(HAGA_UA)
        .redirects(Redirects::HandBack);
    let reply = fetch
        .send(call, Bounds::new(TIME_LIMIT, PHOTO_MAX))
        .await
        .map_err(|e| failure(e, PHOTO_MAX))?;
    if !reply.ok() {
        return Ok(None);
    }
    let body = reply.bytes().await.map_err(|e| failure(e, PHOTO_MAX))?;
    Ok(Some(body))
}

/// The pages of the listings that changed, and home and search.
fn add_pages(pages: &mut Purge, ids: &[String]) {
    for id in ids {
        pages.listing(id);
    }
    pages.path("/");
    pages.path("/search");
}

/// The code of a refusal of the identity gate.
fn refusal_code(code: IdentityCode) -> &'static str {
    use eno_base::publish_guard::PublishBlockCode as Code;
    match code {
        IdentityCode::Unverified => Code::IdentityUnverified,
        IdentityCode::Pending => Code::IdentityPending,
        IdentityCode::Expired => Code::IdentityExpired,
        IdentityCode::Suspended => Code::IdentitySuspended,
        IdentityCode::SignInRequired => Code::IdentitySignInRequired,
    }
    .as_str()
}

/// What the route keeps for the life of the process.
struct Desk<P> {
    pixels: P,
    /// The one [`EditionScope`] of the route, made in the first run: [`Cx`] has no place for it.
    scope: OnceLock<EditionScope>,
}

/// What one night is given (`deps` of the TypeScript).
struct Night<P> {
    cx: Cx,
    desk: Arc<Desk<P>>,
    /// `None` in a dry run: nothing is uploaded and no storage login is needed.
    host: Option<ImageHost<P>>,
    /// What changed, sent when the run ends, also by an error.
    changed: Mutex<Option<Purge>>,
}

impl<P: PhotoProcess> Night<P> {
    fn new(cx: Cx, desk: Arc<Desk<P>>, dry_run: bool) -> Result<Self, Error> {
        let host = if dry_run {
            None
        } else {
            let url = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
            let storage = cx.storage.clone().filter(|_| !url.is_empty());
            let Some(storage) = storage else {
                return Err(Error::Other(NO_STORAGE.to_owned()));
            };
            Some(ImageHost {
                pixels: desk.pixels.clone(),
                storage,
                storage_url: url.to_owned(),
                bucket: LISTINGS_BUCKET.to_owned(),
                edge: HOST_EDGE,
                quality: 82,
            })
        };
        Ok(Self {
            cx,
            desk,
            host,
            changed: Mutex::default(),
        })
    }

    fn scope(&self) -> Result<&EditionScope, String> {
        if let Some(scope) = self.desk.scope.get() {
            return Ok(scope);
        }
        let config = &self.cx.config;
        let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned))
            .map_err(|e| e.to_string())?;
        Ok(self
            .desk
            .scope
            .get_or_init(|| EditionScope::new(self.cx.db.clone(), &edition)))
    }

    /// The write is not the ship: a listing page is kept for thirty days.
    async fn refresh(&self) {
        let changed = self
            .changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut pages) = changed {
            // Once: the pattern covers every category page.
            pages.pattern(Pattern::Categories);
            self.cx.bridge.refresh(&self.cx.db, pages).await;
        }
    }
}

impl<P: PhotoProcess> HagaFetch for Night<P> {
    async fn fetch(&self, url: &str, post_body: Option<String>) -> Result<HagaResponse, String> {
        page(&self.cx.fetch, url, post_body).await
    }
}

fn db_text(error: DbError) -> String {
    error.to_string()
}

impl<P: PhotoProcess> HagaEffects for Night<P> {
    async fn get_bytes(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        photo(&self.cx.fetch, url).await
    }

    async fn sleep(&self, ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    fn now(&self) -> f64 {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        (since.as_secs_f64() * 1000.0).floor()
    }

    async fn kv_get(&self, key: &str) -> Result<Option<Value>, String> {
        self.cx.db.kv().get(key).await.map_err(db_text)
    }

    async fn kv_set(&self, key: &str, value: &Value) -> Result<(), String> {
        self.cx.db.kv().set(key, value, None).await.map_err(db_text)
    }

    async fn kv_lock(&self, key: &str, value: &str, ttl_s: u64) -> Result<bool, String> {
        self.cx
            .db
            .kv()
            .set_if_absent(key, &value, Some(Duration::from_secs(ttl_s)))
            .await
            .map_err(db_text)
    }

    async fn kv_del(&self, key: &str) -> Result<(), String> {
        self.cx.db.kv().delete(key).await.map_err(db_text)
    }

    async fn publish_decision(&self, owner_id: &str) -> Result<Option<String>, String> {
        let owner = Uuid::parse_str(owner_id).map_err(|e| e.to_string())?;
        let decision = seller_publish_decision(&self.cx, Some(owner), false, None)
            .await
            .map_err(db_text)?;
        Ok(match decision {
            Decision::Allowed => None,
            Decision::Refused(code) => Some(refusal_code(code).to_owned()),
        })
    }

    async fn desk(&self) -> Result<Vec<String>, String> {
        let ids = self.scope()?.desk_seller_ids().await;
        ids.map(|ids| ids.to_vec()).map_err(|e| e.to_string())
    }

    async fn photo_verdict(&self, body: &[u8]) -> Result<String, String> {
        // As a photo that did not come: the next night asks again.
        let Ok(measure) = measure_image(&self.desk.pixels, body, HOST_EDGE).await else {
            return Ok("fetchFailed".to_owned());
        };
        let floor = ImageSizeFloor {
            min_short_edge: HAGA_PHOTO_FLOOR.min_short_edge,
            ..ImageSizeFloor::default()
        };
        let verdict = match image_verdict(measure.as_ref(), floor) {
            ImageVerdict::Ok => "ok",
            ImageVerdict::Placeholder => "placeholder",
            ImageVerdict::TooSmall => "tooSmall",
            ImageVerdict::Undecodable => "undecodable",
        };
        Ok(verdict.to_owned())
    }

    async fn upload(&self, body: &[u8], slug: &str) -> Result<Option<String>, String> {
        match &self.host {
            Some(host) => Ok(host.from_buffer(body, slug).await),
            None => Ok(None),
        }
    }

    async fn queue_photos(&self, ids: &[String]) -> Result<(), String> {
        enqueue_photo_checks(&self.cx.db, ids).await;
        Ok(())
    }

    fn revalidate(&self, ids: &[String]) {
        let mut changed = self.changed.lock().unwrap_or_else(PoisonError::into_inner);
        add_pages(changed.get_or_insert_default(), ids);
    }

    fn log(&self, line: &str) {
        tracing::info!("[haga-sync] {line}");
    }
}

/// The night, and then the refresh of what it changed.
async fn night<P: PhotoProcess>(
    cx: Cx,
    desk: Arc<Desk<P>>,
    dry_run: bool,
) -> Result<HagaSyncResult, Error> {
    let db: Db = cx.db.clone();
    let effects = Night::new(cx, desk, dry_run)?;
    let rows = PgHagaDb {
        db,
        rules: Arc::new(Live),
    };
    let result = run_haga_sync(&Live, &rows, &effects, !dry_run).await;
    effects.refresh().await;
    result.map_err(Error::Other)
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &Error) -> Response {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal().into_response()
}

/// The status and the body the run built (200, 500 or 502).
fn answer(result: HagaSyncResult) -> Response {
    let status = StatusCode::from_u16(result.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(result.body)).into_response()
}

/// Who may start a run, and which kind: the secret first, then the question about a dry run.
fn gate(cx: &Cx, query: Option<&str>, headers: &HeaderMap) -> Result<bool, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), headers) {
        return Err(ApiError::not_cron());
    }
    read_dry_run(query.unwrap_or_default())
}

async fn haga_sync<P: PhotoProcess>(
    cx: Cx,
    desk: Arc<Desk<P>>,
    query: Option<String>,
    headers: HeaderMap,
) -> Response {
    let dry_run = match gate(&cx, query.as_deref(), &headers) {
        Ok(dry_run) => dry_run,
        Err(refused) => return refused.into_response(),
    };
    let db = cx.db.clone();
    // A caller that hangs up must not cut a write short or leave the lock.
    let run = db.run_to_end(night(cx, desk, dry_run));
    match run.await {
        Ok(result) => answer(result),
        Err(error) => unhandled(&error),
    }
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes<P: PhotoProcess>(pixels: P) -> Router<Cx> {
    let desk = Arc::new(Desk {
        pixels,
        scope: OnceLock::new(),
    });
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        haga_sync(cx, desk, query, headers).await
    };
    as_next_sends(without_head(Router::new().route(PATH, only_get(get))))
}

#[cfg(test)]
#[path = "cron_haga_sync_tests.rs"]
mod tests;
