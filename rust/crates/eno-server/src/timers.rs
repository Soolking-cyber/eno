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
/// The partner's feed of the job affiliate-prices. Each is optional in Next: without them its answer is that nothing was read.
const SHOPS: [&str; 2] = ["ACCESSTRADE_KEY", "ACCESSTRADE_CAMPAIGNS"];
/// Whose listings are not shown, each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 4] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Job {
    AffiliatePrices,
    IdentityMarks,
    NewApple,
    PriceStats,
    SchoolProofRetention,
    TeacherDraftRetention,
    VideoGc,
    WarmTranslations,
}

impl Job {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "affiliate-prices" => Self::AffiliatePrices,
            "identity-marks" => Self::IdentityMarks,
            "new-apple" => Self::NewApple,
            "price-stats" => Self::PriceStats,
            "school-proof-retention" => Self::SchoolProofRetention,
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

/// None where [`JOBS`] names no job. The error names the setting, never a value.
pub fn timers(var: impl Fn(&str) -> Option<String>) -> Result<Option<Timers>, String> {
    let asked = var(JOBS).unwrap_or_default();
    let names = asked.split(',').map(str::trim).filter(|n| !n.is_empty());
    let jobs = names
        .map(|name| match Job::named(name) {
            None => Err(format!("{JOBS}: no job {name:?} here")),
            Some(job) if STAY_WITH_NEXT.contains(&job) && var(FAKE).is_none() => {
                Err(format!("{JOBS}: {name} stays with Next"))
            }
            Some(job) => Ok(job),
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if jobs.is_empty() {
        return Ok(None);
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
    if jobs.contains(&Job::AffiliatePrices) {
        for name in SHOPS {
            values.push((name.to_owned(), needed(name)?));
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
    let storage = if jobs.contains(&Job::VideoGc) {
        let storage = Storage::new(&needed(SUPABASE)?, here, &needed(FILES_KEY)?);
        Some(storage.map_err(|error| format!("{FILES_KEY}: {error}"))?)
    } else {
        None
    };
    let config = Config::new(values);
    Ok(Some(Timers {
        jobs,
        secret: config.secret("CRON_SECRET"),
        storage,
        fetch: match here {
            Some(address) => Fetch::inside(HangUp::Fails, &[address])?,
            None => Fetch::public()?,
        },
        bridge: Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?,
        config: Arc::new(config),
    }))
}

/// [`timers`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Timers> {
    timers(var).unwrap_or_else(|error| {
        tracing::error!(%error, "no job is mounted");
        None
    })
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
    use eno_imports::affiliate_night::{NightSource, rehearse_affiliate_night};
    use eno_imports::new_apple_night::rehearse_new_apple;
    use eno_listings::routes::{cron_price_stats, cron_video_gc};
    use eno_teachers::routes::cron_teacher_draft_retention as drafts;
    use eno_trust::compliance_identity_reconcile::rehearse_identity_marks;

    let (path, answer) = match job {
        Job::AffiliatePrices => (
            "/api/cron/affiliate-prices/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                said(job, rehearse_affiliate_night(&cx, NightSource::Feed).await)
            }),
        ),
        Job::IdentityMarks => (
            "/api/cron/identity-marks/rehearsal",
            only_get(async move |State(cx): State<Cx>| {
                said(job, rehearse_identity_marks(&cx.db, DbTime::now()).await)
            }),
        ),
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
                let now = DbTime::now();
                let counts = eno_schools::employment::rehearse_proof_retention(&cx, now).await;
                said::<_, Error>(job, counts)
            }),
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
        Job::AffiliatePrices => eno_imports::routes::cron_affiliate_prices::routes(),
        Job::IdentityMarks => eno_trust::routes::cron_identity_marks::routes(),
        Job::NewApple => eno_imports::routes::cron_new_apple::routes(),
        Job::PriceStats => eno_listings::routes::cron_price_stats::routes(),
        Job::SchoolProofRetention => eno_schools::routes::cron_school_proof_retention::routes(),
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
