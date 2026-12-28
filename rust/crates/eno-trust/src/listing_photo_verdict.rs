//! `src/lib/listing-photo-verdict.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
//!
//! What is known about one photo. The reads are kept by the photo's content, so the same picture is paid for once whoever uploads it; an
//! admin may clear a content for good or one photo in one listing.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::body::Bytes;
use eno_ai::claude_first::{Ai, AiEnv};
use eno_ai::gemini::GeminiClients;
use eno_core::cx::{Cx, Error};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use eno_photos::{PhotoError, Photos};
use js_compat::date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::ai_guard::{
    PhotoCheckLane, charge_account_photo_check, charge_ai_photo_check, photo_lane_open,
};
use crate::listing_photo_check::{
    Charge, PHOTO_MODELS, PhotoDecision, PhotoRead, PhotoRule, ReadError, Refused, RuleOptions,
    decide_reads, hedged_read, is_budget_refused, other_model, photo_rule, read_photo,
};

pub use crate::listing_photo_check::Refused as Rule;

const LISTINGS_BUCKET: &str = "listings";
const CACHE_LIVES: Duration = Duration::from_secs(180 * 24 * 3600);
/// New: the TypeScript loads a photo of any size.
const MOST_BYTES: usize = 25 * 1024 * 1024;

fn sha_key(sha: &str) -> String {
    format!("listing-photo:v2:sha:{sha}")
}
fn object_key(key: &str) -> String {
    format!("listing-photo:v2:key:{key}")
}
fn cleared_key(rule: Refused, sha: &str) -> String {
    format!("listing-photo:v2:cleared:{}:{sha}", rule.as_str())
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredRead {
    #[serde(flatten)]
    read: PhotoRead,
    at: String,
}

/// The photo, by whatever of it the caller has.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub sha: Option<String>,
    /// Its name in the bucket of listing photos.
    pub key: Option<String>,
    pub bytes: Option<Bytes>,
}

/// When a second model is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// If the first one refuses.
    After,
    /// At once: a visitor waits.
    Parallel,
    /// Always, and either of them is enough to refuse. For a listing that is held already.
    Both,
}

#[derive(Clone, Debug)]
pub struct VerdictOptions {
    pub lane: PhotoCheckLane,
    pub flyer_rule: bool,
    /// Where the photo stands: an admin may have allowed it there.
    pub listing_id: Option<String>,
    pub confirm: Option<Confirm>,
    /// After it the answer is [`Verdict::Unavailable`]; the work goes on and is kept.
    pub deadline: Option<Duration>,
    /// Only what is known already. Nothing is loaded and nothing spent.
    pub cache_only: bool,
    /// The account whose own limit pays for a new read (`beforeRead`).
    pub charge_account: Option<String>,
}

impl VerdictOptions {
    #[must_use]
    pub const fn new(lane: PhotoCheckLane, flyer_rule: bool) -> Self {
        Self {
            lane,
            flyer_rule,
            listing_id: None,
            confirm: None,
            deadline: None,
            cache_only: false,
            charge_account: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok {
        sha: Option<String>,
        /// An admin said so against the models.
        overridden: bool,
    },
    Refused {
        rule: Refused,
        confirmed: bool,
        sha: Option<String>,
    },
    Unavailable,
    /// Today's budget is used up.
    Budget,
}

/// What an admin cleared: this content, for this rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoClearance {
    pub key: String,
    pub sha: String,
    pub rule: Refused,
}

/// The two things a new read needs from outside.
pub trait PhotoTools: Send + Sync {
    fn ai(&self) -> Option<Ai>;
    /// `photoForCheck`: turned upright, at most 768 pixels a side, on white, as a JPEG of quality 82. After either
    /// error nothing is known about the photo and its listing stays as it is.
    fn for_check<'a>(&'a self, photo: &'a [u8]) -> BoxFuture<'a, Result<Vec<u8>, PhotoError>>;
}

/// The clients of the settings and the photo process. ⚠️ Without that process no model is offered either: an account would pay for a read
/// that cannot be made. A photo nobody has read then stays unknown and waits.
struct Live(Option<(Ai, Photos)>);

impl PhotoTools for Live {
    fn ai(&self) -> Option<Ai> {
        self.0.as_ref().map(|(ai, _)| ai.clone())
    }
    fn for_check<'a>(&'a self, photo: &'a [u8]) -> BoxFuture<'a, Result<Vec<u8>, PhotoError>> {
        Box::pin(async move {
            let (_, photos) = self
                .0
                .as_ref()
                .ok_or_else(|| PhotoError::Unavailable("not installed".to_owned()))?;
            Ok(photos.for_check(photo).await?.bytes)
        })
    }
}

/// `photos`: the photo process of the site, or none.
pub(crate) fn tools_of(clients: &GeminiClients, photos: Option<Photos>) -> Arc<dyn PhotoTools> {
    Arc::new(Live(clients.get_gemini().cloned().zip(photos)))
}

/// Only an upload has somebody waiting for it.
fn live(ctx: &Cx, lane: PhotoCheckLane) -> Arc<dyn PhotoTools> {
    /// One set for the life of the process, as in the TypeScript.
    static CLIENTS: OnceLock<GeminiClients> = OnceLock::new();
    let clients = CLIENTS.get_or_init(|| GeminiClients::new(AiEnv::new(ctx.config.clone())));
    let photos = Photos::installed().map(|photos| match lane {
        PhotoCheckLane::Upload => photos,
        _ => photos.for_timers(),
    });
    tools_of(clients, photos)
}

#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An admin allowed this photo in this listing.
pub async fn photo_overridden(db: &Db, listing_id: &str, key: &str) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM compliance_audit WHERE action = 'listing.photo.override' AND "subjectType" = 'listing'
            AND "subjectId" = $1 AND detail -> 'key' = to_jsonb($2::text))"#,
    )
    .bind(listing_id)
    .bind(key)
    .fetch_one(db)
    .await?)
}

/// Which content stands behind a name in the bucket, so that the photo is not loaded again to find out.
pub async fn remember_photo_key(db: &Db, key: &str, sha: &str) {
    let value = json!({ "sha": sha });
    if let Err(error) = db
        .kv()
        .set(&object_key(key), &value, Some(CACHE_LIVES))
        .await
    {
        tracing::error!(op = "listing-photo.key", %error, "photo check");
    }
}

/// What clearing the photo `key` for these rules would mean. Empty while its content is not known.
pub async fn photo_clearances(db: &Db, key: &str, rules: &[Refused]) -> Vec<PhotoClearance> {
    let Some(sha) = cached_sha(db, key).await else {
        return Vec::new();
    };
    let mut once: Vec<Refused> = Vec::new();
    for rule in rules {
        if !once.contains(rule) {
            once.push(*rule);
        }
    }
    let clearance = |rule| PhotoClearance {
        key: key.to_owned(),
        sha: sha.clone(),
        rule,
    };
    once.into_iter().map(clearance).collect()
}

/// Allows the content everywhere. False: it was not kept. The audit row says it as well, so a lost one still counts.
pub async fn clear_photo_content(db: &Db, clearances: &[PhotoClearance], admin: &str) -> bool {
    let at = date::to_iso_string(DbTime::now().millis() as f64).unwrap_or_default();
    let value = json!({ "at": at, "by": admin });
    let mut kept = !clearances.is_empty();
    for c in clearances {
        let key = cleared_key(c.rule, &c.sha);
        if let Err(error) = db.kv().set(&key, &value, Some(CACHE_LIVES)).await {
            tracing::error!(op = "listing-photo.cleared", %error, "photo check");
            kept = false;
        }
    }
    kept
}

async fn cached_sha(db: &Db, key: &str) -> Option<String> {
    let kept: Value = db.kv().get(&object_key(key)).await.ok()??;
    Some(kept.as_object()?.get("sha")?.as_str()?.to_owned())
}

/// `Err` for a kept value this cannot read: the TypeScript falls over it a moment later, and the answer is "unavailable" too.
async fn cached_reads(db: &Db, sha: &str) -> Result<Vec<StoredRead>, Error> {
    let Ok(Some(kept)) = db.kv().get::<Value>(&sha_key(sha)).await else {
        return Ok(Vec::new());
    };
    match kept.get("reads") {
        Some(reads @ Value::Array(_)) => Ok(Vec::deserialize(reads)?),
        _ => Ok(Vec::new()),
    }
}

/// The rules without those an admin cleared this content for.
async fn less_cleared(db: &Db, mut rules: RuleOptions, sha: &str) -> RuleOptions {
    let keys = Refused::ALL.map(|rule| cleared_key(rule, sha));
    let cleared = db.kv().get_many::<Value>(&keys).await.unwrap_or_default();
    let on = |rule| !cleared.contains_key(&cleared_key(rule, sha));
    rules.flyer_rule &= on(Refused::Flyer);
    rules.contact_rule = on(Refused::Contact);
    rules
}

async fn cleared_in_audit(db: &Db, sha: &str, rule: Refused) -> bool {
    let lives = i64::try_from(CACHE_LIVES.as_millis()).unwrap_or(i64::MAX);
    let since = DbTime::from_millis(DbTime::now().millis().saturating_sub(lives));
    let found = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM compliance_audit WHERE action = 'listing.photo.cleared' AND "occurredAt" >= $1
            AND detail -> 'sha' = to_jsonb($2::text) AND detail -> 'rule' = to_jsonb($3::text))"#,
    )
    .bind(since)
    .bind(sha)
    .bind(rule.as_str())
    .fetch_one(db)
    .await;
    found.unwrap_or_else(|error| {
        tracing::error!(op = "listing-photo.cleared-audit", error = %DbError::from(error), "photo check");
        false
    })
}

/// Whether another read could change nothing.
fn enough(reads: &[PhotoRead], confirm: Option<Confirm>, rules: RuleOptions) -> bool {
    if reads.is_empty() {
        return false;
    }
    match confirm {
        Some(Confirm::Both) => {
            let asked = |model: &str| reads.iter().any(|read| read.model == model);
            PHOTO_MODELS.into_iter().all(asked)
        }
        None => true,
        Some(_) => !matches!(
            decide_reads(reads, rules),
            PhotoDecision::Refused {
                confirmed: false,
                ..
            }
        ),
    }
}

fn decide(reads: &[PhotoRead], confirm: Option<Confirm>, rules: RuleOptions) -> PhotoDecision {
    if confirm != Some(Confirm::Both) {
        return decide_reads(reads, rules);
    }
    let refused = reads
        .iter()
        .find_map(|read| photo_rule(&read.facts, rules).refused());
    refused.map_or(PhotoDecision::Ok, |rule| PhotoDecision::Refused {
        rule,
        confirmed: true,
    })
}

/// Every read of the lane's budget; remembers that there was none left.
struct LaneCharge<'a> {
    db: &'a Db,
    lane: PhotoCheckLane,
    spent: AtomicBool,
}

impl Charge for LaneCharge<'_> {
    fn charge<'a>(&'a self, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async {
            let paid = charge_ai_photo_check(self.db, self.lane).await;
            if !paid {
                self.spent.store(true, Ordering::Relaxed);
            }
            paid
        })
    }
}

fn log_read(error: &ReadError) {
    if !is_budget_refused(error) {
        tracing::error!(op = "listing-photo.read", %error, "photo check");
    }
}

async fn new_reads(
    ai: &Ai,
    jpeg: &[u8],
    have: &[PhotoRead],
    confirm: Option<Confirm>,
    rules: RuleOptions,
    charge: &dyn Charge,
) -> Vec<PhotoRead> {
    let read = |model: &'static str| async move {
        let read = read_photo(ai, jpeg, model, charge).await;
        read.map_err(|error| log_read(&error)).ok()
    };
    if let Some(first) = have.first() {
        return read(other_model(&first.model)).await.into_iter().collect();
    }
    if confirm == Some(Confirm::Parallel) {
        let (a, b) = tokio::join!(read(PHOTO_MODELS[0]), read(PHOTO_MODELS[1]));
        return a.into_iter().chain(b).collect();
    }
    let mut got = hedged_read(ai, jpeg, charge).await.unwrap_or_else(|error| {
        log_read(&error);
        Vec::new()
    });
    if let [only] = got.as_slice() {
        let more = match confirm {
            Some(Confirm::Both) => true,
            Some(Confirm::After) => photo_rule(&only.facts, rules) != PhotoRule::Ok,
            _ => false,
        };
        if more {
            let second = read(other_model(&only.model)).await;
            got.extend(second);
        }
    }
    got
}

async fn download(ctx: &Cx, key: &str) -> Result<Bytes, Error> {
    let storage = ctx.storage.as_ref();
    let storage = storage.ok_or_else(|| Error::Other("no login for files".to_owned()))?;
    let photos = storage.bucket(LISTINGS_BUCKET);
    let reply = photos.download(key, MOST_BYTES).await?;
    Ok(reply.bytes().await?.into())
}

fn facts_of(reads: &[StoredRead]) -> Vec<PhotoRead> {
    reads.iter().map(|stored| stored.read.clone()).collect()
}

async fn verdict_now(
    ctx: &Cx,
    tools: &dyn PhotoTools,
    src: Source,
    o: &VerdictOptions,
) -> Result<Verdict, Error> {
    let db = &ctx.db;
    let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let (key, given_sha) = (given(&src.key), given(&src.sha));
    if let (Some(listing), Some(key)) = (given(&o.listing_id), &key)
        && photo_overridden(db, &listing, key).await?
    {
        return Ok(Verdict::Ok {
            sha: src.sha,
            overridden: true,
        });
    }
    let pointed = match &key {
        Some(key) if given_sha.is_none() => cached_sha(db, key).await,
        _ => None,
    };
    let asked = RuleOptions {
        flyer_rule: o.flyer_rule,
        contact_rule: true,
    };
    let known = given_sha.or(pointed.clone()).filter(|sha| !sha.is_empty());
    let (mut sha, mut rules, mut stored) = (known, asked, Vec::new());
    if let Some(sha) = &sha {
        rules = less_cleared(db, asked, sha).await;
        stored = cached_reads(db, sha).await?;
    }
    let mut reads = facts_of(&stored);
    let mut spent = false;
    if !enough(&reads, o.confirm, rules) && !o.cache_only {
        if !photo_lane_open(db, o.lane).await {
            return Ok(Verdict::Budget);
        }
        let bytes = match (src.bytes, &key) {
            (Some(bytes), _) => bytes,
            (None, Some(key)) => download(ctx, key).await?,
            (None, None) => return Ok(Verdict::Unavailable),
        };
        let known = match &sha {
            Some(sha) => sha.clone(),
            None => {
                let new = sha256(&bytes);
                rules = less_cleared(db, asked, &new).await;
                stored = cached_reads(db, &new).await?;
                reads = facts_of(&stored);
                sha.insert(new).clone()
            }
        };
        if !enough(&reads, o.confirm, rules)
            && let Some(ai) = tools.ai()
            && account_pays(db, o.charge_account.as_deref()).await
        {
            let charge = LaneCharge {
                db,
                lane: o.lane,
                spent: AtomicBool::new(false),
            };
            let jpeg = tools.for_check(&bytes).await;
            let jpeg = jpeg.map_err(|error| Error::Other(error.to_string()))?;
            let fresh = new_reads(&ai, &jpeg, &reads, o.confirm, rules, &charge).await;
            spent = charge.spent.into_inner();
            let at = date::to_iso_string(DbTime::now().millis() as f64).unwrap_or_default();
            let before = stored.len();
            let new = |read: &PhotoRead| !reads.iter().any(|have| have.model == read.model);
            stored.extend(fresh.into_iter().filter(new).map(|read| StoredRead {
                read,
                at: at.clone(),
            }));
            if stored.len() > before {
                reads = facts_of(&stored);
                let value = json!({ "reads": stored });
                let kept = db
                    .kv()
                    .set(&sha_key(&known), &value, Some(CACHE_LIVES))
                    .await;
                if let Err(error) = kept {
                    tracing::error!(op = "listing-photo.cache", %error, "photo check");
                }
            }
        }
    }
    if let (Some(key), Some(sha), None) = (&key, &sha, &pointed) {
        remember_photo_key(db, key, sha).await;
    }
    let settled = enough(&reads, o.confirm, rules);
    if spent && !settled {
        return Ok(Verdict::Budget);
    }
    if reads.is_empty() || (o.confirm == Some(Confirm::Both) && !settled) {
        return Ok(Verdict::Unavailable);
    }
    let mut decision = decide(&reads, o.confirm, rules);
    if let Some(sha) = &sha {
        for _ in Refused::ALL {
            let PhotoDecision::Refused { rule, .. } = decision else {
                break;
            };
            if !cleared_in_audit(db, sha, rule).await {
                break;
            }
            match rule {
                Refused::Flyer => rules.flyer_rule = false,
                Refused::Contact => rules.contact_rule = false,
            }
            decision = decide(&reads, o.confirm, rules);
        }
    }
    Ok(match decision {
        PhotoDecision::Ok => Verdict::Ok {
            overridden: decide(&reads, o.confirm, asked) != PhotoDecision::Ok,
            sha,
        },
        PhotoDecision::Refused { rule, confirmed } => Verdict::Refused {
            rule,
            confirmed,
            sha,
        },
    })
}

async fn account_pays(db: &Db, account: Option<&str>) -> bool {
    match account {
        Some(account) => charge_account_photo_check(db, account).await,
        None => true,
    }
}

/// Never fails: what cannot be found out is [`Verdict::Unavailable`], and nobody's listing is held for that.
pub async fn listing_photo_verdict(ctx: &Cx, src: Source, o: VerdictOptions) -> Verdict {
    verdict_with(ctx, live(ctx, o.lane), src, o).await
}

/// How long the work may go on after a deadline: a download, two reads and their backups.
const WORK: Duration = Duration::from_secs(120);

pub(crate) async fn verdict_with(
    ctx: &Cx,
    tools: Arc<dyn PhotoTools>,
    src: Source,
    o: VerdictOptions,
) -> Verdict {
    let (cx, deadline) = (ctx.clone(), o.deadline);
    let work = async move {
        verdict_now(&cx, &*tools, src, &o)
            .await
            .unwrap_or_else(|error| {
                tracing::error!(op = "listing-photo.verdict", %error, "photo check");
                Verdict::Unavailable
            })
    };
    let Some(deadline) = deadline.filter(|deadline| !deadline.is_zero()) else {
        return work.await;
    };
    let (tell, told) = tokio::sync::oneshot::channel();
    ctx.db
        .spawn_tracked("listing-photo.verdict", WORK, async move {
            // Nobody may be waiting any more.
            let _ = tell.send(work.await);
        });
    match tokio::time::timeout(deadline, told).await {
        Ok(Ok(verdict)) => verdict,
        _ => Verdict::Unavailable,
    }
}
