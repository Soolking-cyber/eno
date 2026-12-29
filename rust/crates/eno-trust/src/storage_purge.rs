//! `src/lib/core/storage-purge.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! Deletes the public files of rows that are gone. ⛔ Names in the two buckets are flat and a listing may name any file, so a file goes only
//! when no row that is left names it, and only by its plain address: another spelling of it is never deleted, and is reported as a failure.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eno_base::listing_image::{is_first_party_storage_url, listing_object_key, storage_host};
use eno_core::cx::{Cx, Error};
use eno_db::sqlx;
use eno_db::{DbError, DbTime};
use eno_fetch::storage::{Storage, StorageError};
use eno_fetch::{Bounds, Call};
use js_compat::text::utf16_truncate;
use serde::Serialize;
use serde_json::Value;
use tokio::time::{Instant, timeout};

use crate::storage_tombstones::TombstoneRef;

const WORKERS: usize = 2;
/// No new file is begun after this. A visitor who deletes the account waits for it.
const BUDGET: Duration = Duration::from_secs(12);
/// The answer comes at the latest this much after [`BUDGET`]; a deletion that runs then still ends.
const SPARE: Duration = Duration::from_secs(1);
const REF_CHECK_LIMIT: Duration = Duration::from_secs(3);
const DELETE_LIMIT: Duration = Duration::from_secs(6);
/// The most that is read of the answer about a file that is not there: a few words.
const ANSWER: usize = 64 * 1024;
const RESIDUE_MAX: usize = 50;
/// UTF-16 units.
const TAIL_LENGTH: usize = 120;

/// `/\/listings\/+(ads\/[^?#]+)/`, group 1: the key of a picture that belongs to an advertisement.
fn ad_key(url: &str) -> Option<&str> {
    let folders = url
        .match_indices("/listings")
        .filter_map(|(at, _)| url.get(at + "/listings".len()..)?.strip_prefix('/'));
    folders
        .map(|rest| rest.trim_start_matches('/'))
        .filter(|rest| rest.starts_with("ads/"))
        .map(|rest| rest.split(['?', '#']).next().unwrap_or_default())
        .find(|key| key.len() > "ads/".len())
}

/// Does any row still name this file? In any spelling that contains the address. An advertisement that is not removed holds its picture.
/// `%`, `_` and `\` keep their meaning in LIKE, as Prisma leaves them: a false match only ever keeps a file.
///
/// # Errors
/// The database's, or a login under row security asks for the picture of an advertisement. ⛔ That is "unknown", never "nobody".
pub async fn is_still_referenced(cx: &Cx, url: &str) -> Result<bool, Error> {
    if let Some(key) = ad_key(url) {
        let (held, partly): (bool, bool) = sqlx::query_as(
            r#"SELECT EXISTS (SELECT 1 FROM "AdCreative" WHERE "imageUrl" LIKE '%/listings/' || $1 || '%' AND "status" <> 'removed'),
                      row_security_active('"AdCreative"')"#,
        )
        .bind(key)
        .fetch_one(&cx.db)
        .await
        .map_err(DbError::from)?;
        if held {
            return Ok(true);
        }
        if partly {
            return Err(Error::Other(
                "this login does not see every advertisement, so it cannot tell whether a picture is in use".to_owned(),
            ));
        }
    }
    let held = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE "images" LIKE '%' || $1 || '%')
               OR EXISTS (SELECT 1 FROM "Listing" WHERE "video" LIKE '%' || $1 || '%')
               OR EXISTS (SELECT 1 FROM "Seller" WHERE "avatarUrl" LIKE '%' || $1 || '%' OR "bannerUrl" LIKE '%' || $1 || '%'
                                                    OR "bannerMobileUrl" LIKE '%' || $1 || '%')
               OR EXISTS (SELECT 1 FROM "Profile" WHERE "avatarUrl" LIKE '%' || $1 || '%')"#,
    )
    .bind(url)
    .fetch_one(&cx.db)
    .await
    .map_err(DbError::from)?;
    Ok(held)
}

/// Why a file is not known to be gone. ⛔ Only `delete-failed` passed the check for rows that name it: whoever finishes one of the others by
/// hand asks that first, or takes somebody else's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    DeleteFailed,
    RefUnknown,
    Unreached,
    Unparsed,
}

impl Why {
    const fn as_str(self) -> &'static str {
        match self {
            Self::DeleteFailed => "delete-failed",
            Self::RefUnknown => "ref-unknown",
            Self::Unreached => "unreached",
            Self::Unparsed => "unparsed",
        }
    }
}

#[derive(Clone, Debug)]
enum Outcome {
    Deleted(TombstoneRef),
    /// Ours, but a row that is left names it.
    Kept(TombstoneRef),
    /// Not our storage.
    Foreign,
    Failed(Option<String>, Why),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct PurgeResult {
    deleted: usize,
    kept: usize,
    foreign: usize,
    failed: usize,
    /// `<why>:<bucket>/<key>`: never an address, and nothing of another service.
    residue: Vec<String>,
    /// The files whose tombstone can go. All others are left to the sweep.
    settled: Vec<TombstoneRef>,
}

impl PurgeResult {
    fn count(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Deleted(file) => {
                self.deleted += 1;
                self.settled.push(file);
            }
            Outcome::Kept(file) => {
                self.kept += 1;
                self.settled.push(file);
            }
            Outcome::Foreign => self.foreign += 1,
            Outcome::Failed(name, why) => {
                self.failed += 1;
                if let Some(name) = name
                    && self.residue.len() < RESIDUE_MAX
                {
                    self.residue.push(format!("{}:{name}", why.as_str()));
                }
            }
        }
    }
}

/// `storageRefOf`: `<bucket>/<key>`, or the end of an address of ours in another spelling. None: not ours, so nothing for a log.
fn name_of(url: &str, host: &str) -> Option<String> {
    if let Some(file) = listing_object_key(url, host) {
        return Some(format!("{}/{}", file.bucket, file.key));
    }
    if !is_first_party_storage_url(&Value::from(url), host) {
        return None;
    }
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let (_, tail) = path.split_once("/storage/v1/")?;
    let tail = tail.strip_prefix("object/public/").unwrap_or(tail);
    Some(utf16_truncate(tail, TAIL_LENGTH)).filter(|tail| !tail.is_empty())
}

struct Purge {
    cx: Cx,
    storage: Storage,
    host: String,
    urls: Vec<String>,
    /// One place for each address. An empty one at the end is a failure: nothing is lost between two counters.
    outcomes: Mutex<Vec<Option<Outcome>>>,
    next: AtomicUsize,
    deadline: Instant,
}

impl Purge {
    async fn work(&self) {
        while let Some((at, url)) = {
            let at = self.next.fetch_add(1, Ordering::Relaxed);
            self.urls.get(at).map(|url| (at, url))
        } {
            if Instant::now() >= self.deadline {
                return;
            }
            let outcome = self.settle(url).await;
            let mut outcomes = self.outcomes.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(place) = outcomes.get_mut(at) {
                *place = Some(outcome);
            }
        }
    }

    async fn settle(&self, url: &str) -> Outcome {
        let Some(file) = listing_object_key(url, &self.host) else {
            return if is_first_party_storage_url(&Value::from(url), &self.host) {
                Outcome::Failed(name_of(url, &self.host), Why::Unparsed)
            } else {
                Outcome::Foreign
            };
        };
        let name = Some(format!("{}/{}", file.bucket, file.key));
        let object = TombstoneRef {
            bucket: file.bucket.to_owned(),
            path: file.key,
        };
        match timeout(REF_CHECK_LIMIT, is_still_referenced(&self.cx, &file.url)).await {
            Ok(Ok(true)) => return Outcome::Kept(object),
            Ok(Ok(false)) => {}
            Ok(Err(_)) | Err(_) => return Outcome::Failed(name, Why::RefUnknown),
        }
        let gone = self.delete(&object, &file.url).await
            || (Instant::now() < self.deadline && self.delete(&object, &file.url).await);
        if gone {
            Outcome::Deleted(object)
        } else {
            Outcome::Failed(name, Why::DeleteFailed)
        }
    }

    /// Whether the file is not there any more; one that was never there counts.
    async fn delete(&self, file: &TombstoneRef, url: &str) -> bool {
        let bucket = self.storage.bucket(&file.bucket);
        let gone = async {
            let mut done = Vec::new();
            match bucket.remove(&[&file.path], &mut done).await {
                Ok(()) if !done.is_empty() => Ok(true),
                Ok(()) => nobody_can_see(&self.cx, url).await,
                Err(error) if says_missing(&error) => nobody_can_see(&self.cx, url).await,
                Err(error) => Err(error),
            }
        };
        let gone: Result<Result<bool, StorageError>, _> = timeout(DELETE_LIMIT, gone).await;
        matches!(gone, Ok(Ok(true)))
    }
}

/// Asks for the file as any visitor does, without a login, past what a cache has kept. ⛔ Never ask with our own login: it may be one
/// that neither deletes nor sees the file, and to such a login the server says "nothing deleted" and "not found" of a file that is
/// still public. Only the storage server's own word for a missing file counts, not a 404 of something in between.
///
/// # Errors
/// Nobody could say.
pub async fn nobody_can_see(cx: &Cx, url: &str) -> Result<bool, StorageError> {
    let call = Call::get(format!("{url}?gone={}", DbTime::now().millis()));
    let bounds = Bounds::new(DELETE_LIMIT, ANSWER);
    let reply = cx.fetch.send(call, bounds).await?;
    if reply.ok() {
        return Ok(false);
    }
    let status = reply.status();
    let said = reply.json().await?;
    let word = |name: &str| said.get(name).and_then(Value::as_str);
    Ok(StorageError::Answered {
        status,
        code: word("code")
            .or(word("statusCode"))
            .unwrap_or_default()
            .to_owned(),
        message: word("message").unwrap_or_default().to_owned(),
    }
    .is_missing())
}

fn says_missing(error: &StorageError) -> bool {
    matches!(
        error,
        StorageError::Answered {
            status: 404 | 410,
            ..
        }
    ) || error.is_missing()
}

/// Deletes the files at these addresses: `{ deleted, kept, foreign, failed, residue, settled: [{ bucket, path }] }`. It takes 13 seconds at
/// most and never fails; what it did not finish is in `failed`. ⛔ Await it, or run it in a tracked task: nothing but the tombstones knows
/// these files once the rows are gone.
pub async fn purge_storage_objects(cx: &Cx, urls: &[String]) -> Result<Value, Error> {
    let mut seen = HashSet::new();
    let urls = urls.iter().filter(|url| seen.insert(url.as_str()));
    let urls: Vec<String> = urls.cloned().collect();
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL");
    let host = host.and_then(storage_host).unwrap_or_default().to_owned();
    let mut result = PurgeResult::default();
    let Some(storage) = cx.storage.clone().filter(|_| !host.is_empty()) else {
        // Nothing is deleted, so whatever is ours is a failure. Without the host nobody can say what is ours.
        for url in &urls {
            result.count(if listing_object_key(url, &host).is_some() {
                Outcome::Failed(name_of(url, &host), Why::Unreached)
            } else if host.is_empty()
                || is_first_party_storage_url(&Value::from(url.as_str()), &host)
            {
                Outcome::Failed(name_of(url, &host), Why::Unparsed)
            } else {
                Outcome::Foreign
            });
        }
        return Ok(serde_json::to_value(result)?);
    };
    let purge = Arc::new(Purge {
        cx: cx.clone(),
        storage,
        host,
        outcomes: Mutex::new(vec![None; urls.len()]),
        urls,
        next: AtomicUsize::new(0),
        deadline: Instant::now() + BUDGET,
    });
    let work = {
        let purge = Arc::clone(&purge);
        cx.db.run_to_end(async move {
            let workers: [_; WORKERS] = std::array::from_fn(|_| purge.work());
            futures_util::future::join_all(workers).await;
            Ok::<_, DbError>(())
        })
    };
    // Past the limit the answer says what is known by then. The work itself goes on to its end.
    if let Ok(Err(error)) = timeout(BUDGET + SPARE, work).await {
        tracing::error!(%error, "storage purge");
    }
    let outcomes = {
        let mut outcomes = purge
            .outcomes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *outcomes)
    };
    for (outcome, url) in outcomes.into_iter().zip(&purge.urls) {
        result.count(
            outcome.unwrap_or_else(|| Outcome::Failed(name_of(url, &purge.host), Why::Unreached)),
        );
    }
    Ok(serde_json::to_value(result)?)
}
