//! The jobs the server's timers start. `eno-cron.sh` calls them past nginx, on the port of the live container, so no group of `routes.toml`
//! moves one: a job is here only when [`JOBS`] names it, and comes here only when `infra/vn-node/cron/eno-cron-target.sh on` sent it.
//!
//! Beside each job stands its rehearsal, `/api/cron/<job>/rehearsal`: the numbers of a run now, of which nothing stays.

use std::{collections::BTreeSet, sync::Arc};

use axum::{
    Router,
    extract::State,
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx, Error};
use eno_db::{Db, DbTime};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_guard::{ApiError, Json, Secret, cron_routes, only_get};
use serde::Serialize;

/// Jobs that are ported and stay with Next (infra/vn-node/cron/README.md): the login for files deletes only clips of the last two hours, and the
/// texts of the interface may be older here. [`FAKE`] mounts them all the same, for the tests.
const STAY_WITH_NEXT: [Job; 2] = [Job::VideoGc, Job::WarmTranslations];
const FAKE: &str = "ENO_RS_FAKE_SERVICES";

/// The names of the jobs, with commas between them. Not set, or empty: none.
const JOBS: &str = "ENO_RS_TIMERS";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
const FILES_KEY: &str = "ENO_RS_FILES_KEY";
const SUPABASE: &str = "NEXT_PUBLIC_SUPABASE_URL";

const NEEDED: [&str; 2] = ["CRON_SECRET", "NEXT_PUBLIC_ENO_EDITION"];
/// Whose listings are not shown, each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 4] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Job {
    NewApple,
    PriceStats,
    SchoolProofRetention,
    SecondhandShowcase,
    TeacherDraftRetention,
    VideoGc,
    WarmTranslations,
}

impl Job {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "new-apple" => Self::NewApple,
            "price-stats" => Self::PriceStats,
            "school-proof-retention" => Self::SchoolProofRetention,
            "secondhand-showcase" => Self::SecondhandShowcase,
            "teacher-draft-retention" => Self::TeacherDraftRetention,
            "video-gc" => Self::VideoGc,
            "warm-translations" => Self::WarmTranslations,
            _ => return None,
        })
    }
}

/// What the jobs need beside the database.
pub struct Timers {
    jobs: BTreeSet<Job>,
    secret: Option<Secret>,
    storage: Option<Storage>,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// The jobs that can run, None without one, and why each other name of [`JOBS`] is not among them. One job that lacks its own setting does not
/// stop the others; what all of them share is an error, and then none is here. A text names the setting, never a value.
pub fn timers(
    var: impl Fn(&str) -> Option<String>,
) -> Result<(Option<Timers>, Vec<String>), String> {
    let asked = var(JOBS).unwrap_or_default();
    let names = asked.split(',').map(str::trim).filter(|n| !n.is_empty());
    let (mut jobs, mut refused) = (BTreeSet::new(), Vec::new());
    for name in names {
        match Job::named(name) {
            None => refused.push(format!("{JOBS}: no job {name:?} here")),
            Some(job) if STAY_WITH_NEXT.contains(&job) && var(FAKE).is_none() => {
                refused.push(format!("{JOBS}: {name} stays with Next"));
            }
            Some(job) => {
                jobs.insert(job);
            }
        }
    }
    if jobs.is_empty() {
        return Ok((None, refused));
    }
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set, and {JOBS} names a job"))
    };
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    EditionConfig::from_env(&var)?;
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    values.extend(
        crate::SETTINGS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), var(name)?))),
    );
    // On a developer's machine the storage is a stand-in at an address the client for the outside refuses.
    let public = var(SUPABASE).filter(|value| !value.is_empty());
    let here = public.as_deref().filter(|_| var(FAKE).is_some());
    let files = || {
        let storage = Storage::new(&needed(SUPABASE)?, here, &needed(FILES_KEY)?);
        storage.map_err(|error| format!("{FILES_KEY}: {error}"))
    };
    let mut storage = None;
    if jobs.contains(&Job::VideoGc) {
        match files() {
            Ok(files) => storage = Some(files),
            Err(error) => {
                jobs.remove(&Job::VideoGc);
                refused.push(format!("video-gc: {error}"));
            }
        }
    }
    // Once more: that may have been the only one.
    if jobs.is_empty() {
        return Ok((None, refused));
    }
    let config = Config::new(values);
    let timers = Timers {
        jobs,
        secret: config.secret("CRON_SECRET"),
        storage,
        fetch: match here {
            Some(address) => Fetch::inside(HangUp::Fails, &[address])?,
            None => Fetch::public()?,
        },
        bridge: Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?,
        config: Arc::new(config),
    };
    Ok((Some(timers), refused))
}

/// [`timers`], where each job that is not here is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Timers> {
    match timers(var) {
        Ok((timers, refused)) => {
            for error in refused {
                tracing::error!(%error, "a job is not mounted");
            }
            timers
        }
        Err(error) => {
            tracing::error!(%error, "no job is mounted");
            None
        }
    }
}

/// The numbers of a rehearsal, or a failure that says no more than a job's own.
fn said<T: Serialize, E: std::fmt::Display>(job: Job, answer: Result<T, E>) -> Response {
    match answer {
        Ok(counts) => Json(counts).into_response(),
        Err(error) => {
            tracing::error!(%error, ?job, "the rehearsal failed");
            ApiError::internal().into_response()
        }
    }
}

fn rehearsal(job: Job) -> Router<Cx> {
    use eno_ai::routes::cron_warm_translations as warm;
    use eno_imports::{
        new_apple_night::rehearse_new_apple, routes::cron_secondhand_showcase as showcase,
    };
    use eno_listings::routes::{cron_price_stats, cron_video_gc};
    use eno_teachers::routes::cron_teacher_draft_retention as drafts;

    let (path, answer) = match job {
        Job::NewApple => (
            "/api/cron/new-apple/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                said(job, rehearse_new_apple(&cx, DbTime::now()).await)
            }),
        ),
        Job::PriceStats => (
            "/api/cron/price-stats/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                said(job, cron_price_stats::rehearse(&cx).await)
            }),
        ),
        Job::SchoolProofRetention => (
            "/api/cron/school-proof-retention/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                let now = eno_db::DbTime::now();
                let counts = eno_schools::employment::rehearse_proof_retention(&cx, now).await;
                said::<_, Error>(job, counts)
            }),
        ),
        Job::SecondhandShowcase => (
            "/api/cron/secondhand-showcase/rehearsal",
            only_get(async move |State(cx): State<Cx>| said(job, showcase::rehearse(&cx).await)),
        ),
        Job::TeacherDraftRetention => (
            "/api/cron/teacher-draft-retention/rehearsal",
            only_get(async move |State(cx): State<Cx>| said(job, drafts::rehearse(&cx).await)),
        ),
        Job::VideoGc => (
            "/api/cron/video-gc/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                said(job, cron_video_gc::rehearse(&cx).await)
            }),
        ),
        Job::WarmTranslations => (
            "/api/cron/warm-translations/rehearsal",
            only_get(async move |State(cx): State<Cx>| said(job, warm::rehearse(&cx).await)),
        ),
    };
    Router::new().route(path, answer)
}

fn routes_of(job: Job) -> Router<Cx> {
    match job {
        Job::NewApple => eno_imports::routes::cron_new_apple::routes(),
        Job::PriceStats => eno_listings::routes::cron_price_stats::routes(),
        Job::SchoolProofRetention => eno_schools::routes::cron_school_proof_retention::routes(),
        Job::SecondhandShowcase => eno_imports::routes::cron_secondhand_showcase::routes(),
        Job::TeacherDraftRetention => eno_teachers::routes::cron_teacher_draft_retention::routes(),
        Job::VideoGc => eno_listings::routes::cron_video_gc::routes(),
        Job::WarmTranslations => eno_ai::routes::cron_warm_translations::routes(),
    }
}

impl Timers {
    pub(crate) fn routes(self, db: &Db) -> Router {
        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: self.storage,
            config: self.config,
        };
        let (mut jobs, mut rehearsals) = (Router::new(), Router::new());
        for job in self.jobs {
            jobs = jobs.merge(routes_of(job));
            rehearsals = rehearsals.merge(rehearsal(job));
        }
        // Each job looks at the secret itself, as its own tests say; the rehearsals have it in front of them.
        jobs.merge(cron_routes(self.secret, rehearsals))
            .with_state(cx)
    }
}
