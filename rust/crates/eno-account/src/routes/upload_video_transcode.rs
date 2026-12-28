//! `src/app/api/upload/video/transcode/route.ts`; unit `area:upload#1`, note `area-upload-1.md`.
//!
//! The third step of a video: the stored clip is encoded anew, the result takes its place, and the browser asks until it is done. The work
//! takes minutes, so POST only claims it and answers; what became of it stands in the key-value store, where both apps read it.
//!
//! When the encode fails, a listing keeps its raw clip if every phone plays that. An HEVC clip and a teacher's intro video fail instead.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::video_length::VideoUploadKind;
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::{LISTING_VIDEOS_BUCKET, admin_storage},
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_fetch::{Bounds, Call, storage::Upload};
use eno_guard::{ApiError, Json, Limit, code, error_text, exports};
use eno_trust::{
    media::{VIDEO_MAX_BYTES, is_video_path},
    video_owner::{record_video_owner, video_owner},
    video_transcode::{Encoded, WorkDir, transcode_plan, transcode_to_mp4},
};
use js_compat::{json, value::truthy};
use serde_json::{Map, Value, json};

use super::upload_video_complete::evict;
use super::upload_video_sign::{Door, body, fresh_name, random, text};

const PATH: &str = "/api/upload/video/transcode";
/// Strict: no request of the app costs more.
pub(super) const LIMIT: Limit = Limit {
    bucket: "upload-video-transcode",
    max: 60,
    window_sec: 3600,
    strict: true,
};
pub(super) const POLL_LIMIT: Limit = Limit {
    bucket: "upload-video-transcode-poll",
    max: 600,
    window_sec: 3600,
    strict: false,
};
/// How long an outcome is kept.
const DONE_LIVES: Duration = Duration::from_secs(7200);
const RETRY_LIVES: Duration = Duration::from_secs(15);
/// What a claim has beyond the wall of its encode, for the way in and out.
const MARGIN: Duration = Duration::from_secs(150);
/// How long the storage may take for a whole clip.
const LOAD_WAIT: Duration = Duration::from_secs(120);
const CACHE_SECONDS: u32 = 31_536_000;
/// The program, by the name the TypeScript's package reads. It must be executable.
const FFMPEG: &str = "FFMPEG_BIN";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let of_get = door.clone();
    let places = Places::new();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let (own, places) = (cx.clone(), places.clone());
        let work = async move |me, request| {
            submit(own, &places, me, request)
                .await
                .unwrap_or_else(|error| {
                    tracing::error!(%error, "[POST /api/upload/video/transcode]");
                    error_text(StatusCode::INTERNAL_SERVER_ERROR, "transcode_failed")
                })
        };
        door.person(&cx, Some(&LIMIT), request, work).await
    };
    let get = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let work = async move |me, request| {
            let answer = poll(&own, me, request).await;
            answer.unwrap_or_else(IntoResponse::into_response)
        };
        of_get.person(&cx, Some(&POLL_LIMIT), request, work).await
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

// ── How many encodes at once ──

/// An encode takes several cores that the pages are served from. `most` run at once, `of_one` of them of one account; nobody waits here,
/// a full house tells the browser to ask again.
struct Slots {
    most: usize,
    of_one: usize,
    held: Mutex<HashMap<String, usize>>,
}

impl Slots {
    fn new(most: usize, of_one: usize) -> Arc<Self> {
        let held = Mutex::default();
        Arc::new(Self { most, of_one, held })
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(self: &Arc<Self>, who: &str) -> Option<Slot> {
        let mut held = self.held();
        let own = held.get(who).copied().unwrap_or(0);
        if own >= self.of_one || held.values().sum::<usize>() >= self.most {
            return None;
        }
        held.insert(who.to_owned(), own + 1);
        Some(Slot {
            of: self.clone(),
            who: who.to_owned(),
        })
    }
}

/// Free again when it is dropped, on every way out.
struct Slot {
    of: Arc<Slots>,
    who: String,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.of.held();
        if let Some(own) = held.get_mut(&self.who) {
            *own -= 1;
            if *own == 0 {
                held.remove(&self.who);
            }
        }
    }
}

/// Intro videos wait for each other only: one may take longer than a seller's upload keeps asking.
#[derive(Clone)]
struct Places {
    listings: Arc<Slots>,
    intros: Arc<Slots>,
}

impl Places {
    fn new() -> Self {
        Self {
            listings: Slots::new(3, 2),
            intros: Slots::new(2, 1),
        }
    }

    fn take(&self, kind: VideoUploadKind, who: &str) -> Option<Slot> {
        match kind {
            VideoUploadKind::TeacherIntro => self.intros.take(who),
            VideoUploadKind::Listing => self.listings.take(who),
        }
    }
}

// ── What the store keeps ──

fn job_key(path: &str) -> String {
    format!("xc:{path}")
}

/// Outlives the encode, and ends within the twelve minutes a browser waits for an intro video.
fn claim_lives(kind: VideoUploadKind) -> Duration {
    transcode_plan(kind).wall + MARGIN
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum JobState {
    /// `token`: whose job it is.
    Running {
        started_at: i64,
        token: String,
    },
    Done {
        url: String,
        /// The raw clip, because the encode failed.
        fallback: bool,
    },
    Failed {
        too_long: bool,
    },
}

impl JobState {
    fn value(&self) -> Value {
        match self {
            Self::Running { started_at, token } => {
                json!({ "state": "running", "startedAt": started_at, "token": token })
            }
            Self::Done { url, fallback } => {
                let mut job = json!({ "state": "done", "url": url });
                if *fallback {
                    job["fallback"] = Value::Bool(true);
                }
                job
            }
            Self::Failed { too_long: true } => json!({ "state": "failed", "reason": "too_long" }),
            Self::Failed { too_long: false } => json!({ "state": "failed" }),
        }
    }

    /// ⚠️ JSON in a JSON text, as the TypeScript keeps it: a job of one app is read by the other.
    fn kept(&self) -> Result<String, Error> {
        Ok(json::stringify(&self.value())?)
    }
}

/// A kept job: the JSON in the text, or an object as it stands.
fn read(kept: Value) -> Result<Value, Error> {
    match kept {
        Value::String(text) => Ok(json::parse(&text)?),
        job => Ok(job),
    }
}

fn state(job: &Value) -> Option<&str> {
    job.get("state")?.as_str()
}

fn done(first: &[(&str, &str)], job: &Value) -> Value {
    let mut answer: Map<String, Value> = first
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)))
        .collect();
    if let Some(url) = job.get("url") {
        answer.insert("url".to_owned(), url.clone());
    }
    if truthy(job.get("fallback")) {
        answer.insert("fallback".to_owned(), Value::Bool(true));
    }
    Value::Object(answer)
}

/// What POST says of a job.
fn respond(job: &Value) -> Response {
    let failed = StatusCode::UNPROCESSABLE_ENTITY;
    match state(job) {
        Some("running") => {
            (StatusCode::ACCEPTED, Json(json!({ "status": "running" }))).into_response()
        }
        Some("failed") if job.get("reason").and_then(Value::as_str) == Some("too_long") => {
            error_text(failed, "video_too_long")
        }
        Some("failed") => error_text(failed, "transcode_failed"),
        _ => Json(done(&[], job)).into_response(),
    }
}

// ── GET ──

async fn poll(cx: &Cx, me: String, request: Request) -> Result<Response, ApiError> {
    let query = request.uri().query().unwrap_or_default();
    let mut query = url::form_urlencoded::parse(query.as_bytes());
    let path = query.find(|(name, _)| name == "path");
    let path = path.map(|(_, path)| path.into_owned()).unwrap_or_default();
    if !is_video_path(&path) {
        return Err(ApiError::new(code!("bad_path"), StatusCode::BAD_REQUEST));
    }
    let unknown = ApiError::new(code!("unknown"), StatusCode::NOT_FOUND);
    if !is_owner(cx, &path, &me).await {
        return Err(unknown);
    }
    // Also when the store does not answer: the browser takes it for a job that is lost.
    let kept: Option<Value> = cx.db.kv().get(&job_key(&path)).await.unwrap_or_default();
    let kept = kept.filter(|kept| truthy(Some(kept))).ok_or(unknown)?;
    let job = read(kept)?;
    if job.is_null() {
        return Err(Error::Other("a kept job that is null".to_owned()).into());
    }
    let answer = match state(&job) {
        Some("running") => json!({ "status": "running" }),
        Some("failed") => {
            let mut answer = json!({ "status": "failed" });
            if let Some(reason) = job.get("reason").filter(|reason| truthy(Some(reason))) {
                answer["reason"] = reason.clone();
            }
            answer
        }
        _ => done(&[("status", "done")], &job),
    };
    Ok(Json(answer).into_response())
}

/// Whether this account uploaded the video in the last two days. Not when nobody can say: the clip is then uploaded again.
pub(super) async fn is_owner(cx: &Cx, path: &str, me: &str) -> bool {
    match video_owner(cx, path).await {
        Ok(owner) => owner.as_deref() == Some(me),
        Err(error) => {
            tracing::error!(op = "video.owner", %error, "an upload whose owner is not known");
            false
        }
    }
}

// ── POST ──

async fn submit(cx: Cx, places: &Places, me: String, request: Request) -> Result<Response, Error> {
    let body = body(request).await;
    let path = text(body.get("path"));
    let kind = body.get("kind").and_then(Value::as_str);
    let job = Job {
        hevc: body.get("hevc") == Some(&Value::Bool(true)),
        kind: kind
            .and_then(VideoUploadKind::parse)
            .unwrap_or(VideoUploadKind::Listing),
        path,
        me,
        cx,
    };
    if !is_video_path(&job.path) {
        return Ok(error_text(StatusCode::BAD_REQUEST, "bad_path"));
    }
    // ⛔ The job deletes the raw clip, and the address of a listing's video is public: one that a listing shows is never touched.
    if in_use(&job.cx.db, &job.raw_url()?).await? {
        return Ok(error_text(StatusCode::CONFLICT, "already_in_use"));
    }
    // ⛔ And one that nobody shows yet only by who uploaded it.
    if !is_owner(&job.cx, &job.path, &job.me).await {
        return Ok(error_text(StatusCode::FORBIDDEN, "forbidden"));
    }
    // A job that runs or is done answers without a slot of its own: a second tap is not told that the house is full.
    let standing = match job.cx.db.kv().get(&job_key(&job.path)).await {
        Ok(Some(kept)) => read(kept)?,
        Ok(None) | Err(_) => Value::Null,
    };
    if truthy(Some(&standing))
        && (state(&standing) != Some("failed") || truthy(standing.get("reason")))
    {
        return Ok(respond(&standing));
    }
    let Some(slot) = places.take(job.kind, &job.me) else {
        return Ok(try_again());
    };
    // It goes on if the visitor leaves: a claim without its work would hold the clip for minutes.
    let db = job.cx.db.clone();
    db.run_to_end(claim(job, slot)).await
}

async fn in_use(db: &Db, url: &str) -> Result<bool, DbError> {
    Ok(
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE video = $1)"#)
            .bind(url)
            .fetch_one(db)
            .await?,
    )
}

fn try_again() -> Response {
    error_text(StatusCode::SERVICE_UNAVAILABLE, "retry")
}

/// One job for a clip at a time: a second question joins the one that runs. Its token keeps a job that has lost its claim from writing an
/// outcome or deleting the clip. The slot is held until the encode ends.
async fn claim(job: Job, slot: Slot) -> Result<Response, Error> {
    let now = DbTime::now().millis();
    let token = format!("{now}-{}", random(8));
    let claim = JobState::Running {
        started_at: now,
        token: token.clone(),
    };
    let (key, kept, lives) = (job_key(&job.path), claim.kept()?, claim_lives(job.kind));
    let kv = job.cx.db.kv();
    let mut won = match kv.set_if_absent(&key, &kept, Some(lives)).await {
        Ok(won) => won,
        Err(error) => {
            tracing::error!(%error, "[transcode] claim");
            // Minutes are more than any proxy waits.
            if job.kind == VideoUploadKind::TeacherIntro {
                return Ok(try_again());
            }
            return Ok(respond(&job.run(None).await?.value()));
        }
    };
    if !won {
        let known = match kv.get(&key).await? {
            Some(kept) => read(kept)?,
            None => Value::Null,
        };
        // A failed encode is no lasting answer: this try takes its place. A video that is too long stays too long.
        if state(&known) == Some("failed") && !truthy(known.get("reason")) {
            // One at a time: the second must not delete the claim the first has just made.
            let retry = format!("{key}:retry");
            if !kv.set_if_absent(&retry, &"1", Some(RETRY_LIVES)).await? {
                return Ok(try_again());
            }
            kv.delete(&key).await?;
            won = kv.set_if_absent(&key, &kept, Some(lives)).await?;
        } else if truthy(Some(&known)) {
            return Ok(respond(&known));
        }
        if !won {
            return Ok(try_again());
        }
    }
    let db = job.cx.db.clone();
    // Every step has a limit of its own, and together they are shorter.
    let limit = lives + MARGIN;
    db.spawn_tracked("transcode", limit, async move {
        let _slot = slot;
        match job.run(Some(&token)).await {
            // A job that is done was written before the clip went; a failure is written here.
            Ok(outcome) => {
                job.persist(&token, &outcome).await;
            }
            // The claim runs out, and the browser is told that nobody knows the job.
            Err(error) => tracing::error!(%error, "[transcode] no place to work"),
        }
    });
    Ok(respond(&claim.value()))
}

struct Job {
    cx: Cx,
    path: String,
    hevc: bool,
    kind: VideoUploadKind,
    /// Who uploaded the clip and asks.
    me: String,
}

impl Job {
    fn raw_url(&self) -> Result<String, Error> {
        let videos = admin_storage(self.cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
        Ok(videos.public_url(&self.path))
    }

    /// `claim`: the token of a job that is polled. None: the visitor waits for this very answer.
    ///
    /// # Errors
    /// Without storage or a place for temporary files. Everything later is an outcome.
    async fn run(&self, claim: Option<&str>) -> Result<JobState, Error> {
        let raw = self.raw_url()?;
        let dir = WorkDir::new("xin-", "transcode.rm")
            .map_err(|error| Error::Other(format!("no temporary folder: {error}")))?;
        let began = Instant::now();
        let outcome = self.encode(&raw, &dir, claim).await;
        tracing::info!(took = ?began.elapsed(), ok = outcome.is_ok(), "[transcode] job");
        Ok(outcome.unwrap_or_else(|error| {
            tracing::error!(%error, "[transcode] job");
            self.fallback(raw)
        }))
    }

    /// The raw clip where every phone plays it. ⛔ Never for an intro video: it may be the long one that the encode exists to refuse.
    fn fallback(&self, raw: String) -> JobState {
        if self.hevc || self.kind == VideoUploadKind::TeacherIntro {
            JobState::Failed { too_long: false }
        } else {
            JobState::Done {
                url: raw,
                fallback: true,
            }
        }
    }

    async fn encode(
        &self,
        raw: &str,
        dir: &WorkDir,
        claim: Option<&str>,
    ) -> Result<JobState, Error> {
        let input = dir.file("in");
        if !self.load(raw, &input).await? {
            return Ok(self.fallback(raw.to_owned()));
        }
        let Some(ffmpeg) = self.cx.config.get(FFMPEG) else {
            tracing::error!("[transcode] ffmpeg binary missing");
            return Ok(self.fallback(raw.to_owned()));
        };
        let mp4 = match transcode_to_mp4(Path::new(ffmpeg), &input, self.kind).await {
            Encoded::Mp4(mp4) => mp4,
            Encoded::TooLong => return Ok(JobState::Failed { too_long: true }),
            Encoded::Failed => return Ok(self.fallback(raw.to_owned())),
        };
        let path = fresh_name("mp4");
        let videos = admin_storage(self.cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
        let how = Upload {
            content_type: "video/mp4",
            cache_seconds: CACHE_SECONDS,
            upsert: false,
        };
        if let Err(error) = videos.upload(&path, mp4, how).await {
            tracing::error!(%error, "[transcode] upload");
            return Ok(self.fallback(raw.to_owned()));
        }
        if let Err(error) = record_video_owner(&self.cx, &path, &self.me).await {
            tracing::error!(op = "video.recordOwner", %error, "a video without its owner");
        }
        let done = JobState::Done {
            url: videos.public_url(&path),
            fallback: false,
        };
        // ⛔ First the outcome, then the clip: whoever asks again after a crash between the two must still find one of them.
        let recorded = match claim {
            Some(token) => self.persist(token, &done).await,
            None => true,
        };
        if recorded && let Err(error) = evict(&self.cx, &self.path).await {
            tracing::error!(op = "transcode.evictRawSource", bucket = LISTING_VIDEOS_BUCKET, %error, "a raw clip stays");
        }
        Ok(done)
    }

    /// The raw clip into a file. False when there is none, an empty one or one that is too large.
    async fn load(&self, raw: &str, to: &Path) -> Result<bool, Error> {
        let most = usize::try_from(VIDEO_MAX_BYTES).unwrap_or(usize::MAX);
        let bounds = Bounds::new(LOAD_WAIT, most);
        let reply = self.cx.fetch.send(Call::get(raw), bounds).await?;
        if !reply.ok() {
            return Ok(false);
        }
        let file = tokio::fs::File::create(to).await;
        let mut file = file.map_err(|error| Error::Other(error.to_string()))?;
        Ok(reply.save(&mut file).await? > 0)
    }

    /// Writes the outcome, unless another job holds the claim by now. False: it is not written.
    async fn persist(&self, token: &str, outcome: &JobState) -> bool {
        let write = async {
            let (kv, key) = (self.cx.db.kv(), job_key(&self.path));
            if let Some(kept) = kv.get(&key).await? {
                let job = read(kept)?;
                let mine = job.get("token").and_then(Value::as_str) == Some(token);
                if state(&job) == Some("running") && !mine {
                    return Ok(false);
                }
            }
            kv.set(&key, &outcome.kept()?, Some(DONE_LIVES)).await?;
            Ok::<_, Error>(true)
        };
        write.await.unwrap_or_else(|error| {
            tracing::error!(%error, "[transcode] state write");
            false
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn two_encodes_of_an_account_three_in_all_and_intros_apart() {
        use VideoUploadKind::{Listing, TeacherIntro};
        let places = Places::new();
        let mut held: Vec<_> = ["a", "a", "b"]
            .map(|who| places.take(Listing, who).unwrap())
            .into();
        for who in ["a", "b", "c"] {
            assert!(places.take(Listing, who).is_none(), "{who}");
        }
        let intro = places.take(TeacherIntro, "a").unwrap();
        assert!(places.take(TeacherIntro, "a").is_none());
        let other = places.take(TeacherIntro, "b").unwrap();
        assert!(places.take(TeacherIntro, "c").is_none());
        // A place that is given back is the account's own again, and leaves nothing behind.
        drop(held.remove(0));
        held.push(places.take(Listing, "a").unwrap());
        assert!(places.take(Listing, "a").is_none());
        drop((held, intro, other));
        assert!(places.listings.held().is_empty() && places.intros.held().is_empty());
    }
}
