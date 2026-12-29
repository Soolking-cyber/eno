//! `src/app/api/admin/calls/route.ts`; unit `area:admin-calls#1`, note `area-admin-calls-1.md`.
//!
//! The switch for calls, for admins. `GET` shows it. `PUT {mode, cohortEmails?, video?, relay?}` sets it and answers the same, plus `unknown`:
//! the addresses nobody here has. No page calls it; an admin does, by hand.
//!
//! ⛔ "off" must work when little else does. Alone in the body it needs no reading: one write, and then every live call is ended. Whatever
//! names another field writes the whole switch, and is refused when the switch cannot be read: what the body leaves out would be lost.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use indexmap::IndexSet;
use js_compat::text::{is_space, to_lower_case, trim};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    server_config::{MODE_ALL_OPEN, RelayProvider, read_calls_config, reset_calls_config_cache},
    server_finish::after_call_ended,
    server_relay::relay_configured,
    server_session::{Ended, SweepOptions, sweep_is_fresh, sweep_stale},
};

const PATH: &str = "/api/admin/calls";
/// Four times the longest body the rules below let through.
const MAX_BODY: usize = 1024 * 1024;
const MAX_COHORT: usize = 500;
/// In code points, as zod counts.
const MAX_EMAIL: usize = 254;
/// Calls ended at a time, and how many times.
const BATCH: usize = 1000;
const ROUNDS: usize = 50;
/// After a call has ended: how many are cleared up at once, and how long one may take.
const LANES: usize = 4;
const CLEARED_WITHIN: Duration = Duration::from_secs(15);

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_get = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| gate(cx, &of_get, request).await;
    let put = async move |State(cx): State<Cx>, request: Request| gate(cx, &auth, request).await;
    Router::new().route(PATH, exports().get(get).put(put).done())
}

/// Admins only, by their cookies, and before the body is read.
async fn gate(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&"no sign-in with these settings").into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let shown = match caller.admin().await {
        None => Err(ApiError::not_admin()),
        Some(admin) if request.method() == Method::PUT => put(cx, admin, request).await,
        Some(_) => describe(&cx).await.map_err(|error| unhandled(&error)),
    };
    let mut answer = match shown {
        Ok(switch) => Json(switch).into_response(),
        Err(refusal) => refusal.into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

fn unhandled(error: &dyn Display) -> ApiError {
    tracing::error!(%error, op = "route.unhandled", path = PATH);
    ApiError::internal()
}

fn not_configured() -> ApiError {
    ApiError::new(code!("not_configured"), StatusCode::SERVICE_UNAVAILABLE)
}

// ---- What is shown

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Switch {
    mode: String,
    cohort: Vec<Member>,
    video: bool,
    relay: String,
    relay_configured: bool,
    updated_at: Option<DbTime>,
    updated_by: Option<String>,
    swept_at: Option<DbTime>,
    /// Of `PUT` alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
struct Member {
    id: Uuid,
    /// None: the account has gone, or has no address.
    email: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    mode: String,
    cohort: Vec<Uuid>,
    video: bool,
    relay: String,
    updated_at: OffsetDateTime,
    updated_by: Option<String>,
    swept_at: Option<OffsetDateTime>,
}

/// The switch as it is in the database now, never the copy the process keeps. Without a row: what the first row would hold.
async fn describe(cx: &Cx) -> Result<Switch, DbError> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT mode, cohort, video, relay, updated_at, updated_by, swept_at FROM public.call_config WHERE id = 1",
    )
    .fetch_optional(&cx.db)
    .await?;
    let mut switch = Switch {
        mode: "off".to_owned(),
        cohort: Vec::new(),
        video: true,
        relay: RelayProvider::Cloudflare.as_str().to_owned(),
        relay_configured: false,
        updated_at: None,
        updated_by: None,
        swept_at: None,
        unknown: None,
    };
    if let Some(row) = row {
        switch = Switch {
            mode: row.mode,
            cohort: members(&cx.db, row.cohort).await?,
            video: row.video,
            relay: row.relay,
            updated_at: Some(row.updated_at.into()),
            updated_by: row.updated_by,
            swept_at: row.swept_at.map(DbTime::from),
            ..switch
        };
    }
    switch.relay_configured = [RelayProvider::Cloudflare, RelayProvider::Eno]
        .into_iter()
        .any(|relay| relay.as_str() == switch.relay && relay_configured(cx, relay));
    Ok(switch)
}

/// In the order of the switch, doubles too.
async fn members(db: &Db, ids: Vec<Uuid>) -> Result<Vec<Member>, DbError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let people: Vec<(Uuid, Option<String>)> =
        sqlx::query_as(r#"SELECT "id", "email" FROM "Profile" WHERE "id" = ANY($1) ORDER BY "id""#)
            .bind(&ids)
            .fetch_all(db)
            .await?;
    let emails: HashMap<Uuid, Option<String>> = people.into_iter().collect();
    let member = |id| Member {
        id,
        email: emails.get(&id).cloned().flatten(),
    };
    Ok(ids.into_iter().map(member).collect())
}

// ---- What is asked

/// None: the body leaves it out, and it stays as it is.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    mode: &'static str,
    cohort_emails: Option<IndexSet<String>>,
    video: Option<bool>,
    relay: Option<RelayProvider>,
}

impl Asked {
    /// `null` is no way to leave a field out, and a field nobody knows refuses the whole body.
    fn read(body: &Value) -> Option<Self> {
        let mut mode = None;
        let mut asked = Self {
            mode: "off",
            cohort_emails: None,
            video: None,
            relay: None,
        };
        for (name, value) in body.as_object()? {
            match name.as_str() {
                "mode" => mode = Some(one_of(value, ["off", "staff", "beta", "all"], |mode| mode)?),
                "cohortEmails" => asked.cohort_emails = Some(addresses(value)?),
                "video" => asked.video = Some(value.as_bool()?),
                "relay" => {
                    let known = [RelayProvider::Cloudflare, RelayProvider::Eno];
                    asked.relay = Some(one_of(value, known, RelayProvider::as_str)?);
                }
                _ => return None,
            }
        }
        asked.mode = mode?;
        Some(asked)
    }

    /// The kill switch: "off" and nothing else.
    fn only_off(&self) -> bool {
        let Self {
            mode,
            cohort_emails,
            video,
            relay,
        } = self;
        *mode == "off" && cohort_emails.is_none() && video.is_none() && relay.is_none()
    }
}

fn one_of<T: Copy, const N: usize>(
    value: &Value,
    known: [T; N],
    word: impl Fn(T) -> &'static str,
) -> Option<T> {
    let value = value.as_str()?;
    known.into_iter().find(|one| word(*one) == value)
}

/// Trimmed, in small letters, each once. One that is no address refuses all of them.
fn addresses(value: &Value) -> Option<IndexSet<String>> {
    let list = value.as_array().filter(|list| list.len() <= MAX_COHORT)?;
    let one = |value: &Value| {
        let email = to_lower_case(trim(value.as_str()?));
        (email.chars().count() <= MAX_EMAIL && is_address(&email)).then_some(email)
    };
    list.iter().map(one).collect()
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]+$`
fn is_address(text: &str) -> bool {
    let Some((name, host)) = text.split_once('@') else {
        return false;
    };
    let dot_inside = host
        .char_indices()
        .any(|(at, c)| c == '.' && at > 0 && at + 1 < host.len());
    !name.is_empty() && dot_inside && !host.contains('@') && !text.chars().any(is_space)
}

// ---- What is done

async fn put(cx: Cx, admin: String, request: Request) -> Result<Switch, ApiError> {
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let asked = Asked::read(&body).ok_or_else(ApiError::bad_request)?;
    let db = cx.db.clone();
    // An admin who leaves now has still switched the calls off.
    let changed = db.run_to_end(async move { change(&cx, &admin, asked).await });
    changed.await.map_err(|fault| match fault {
        Fault::Refused(refusal) => refusal,
        Fault::Failed(error) => unhandled(&error),
    })
}

enum Fault {
    Refused(ApiError),
    Failed(Error),
}

impl From<ApiError> for Fault {
    fn from(refusal: ApiError) -> Self {
        Self::Refused(refusal)
    }
}

impl From<DbError> for Fault {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

async fn change(cx: &Cx, admin: &str, asked: Asked) -> Result<Switch, Fault> {
    if asked.mode == "all" && !MODE_ALL_OPEN {
        return Err(ApiError::new(code!("invalid_input"), StatusCode::BAD_REQUEST).into());
    }
    // ⛔ The sweep is what ends a call nobody beats for any more. Without it no call may begin.
    if asked.mode != "off" && !sweep_is_fresh(cx).await? {
        return Err(not_configured().into());
    }
    let unknown = if asked.only_off() {
        write_off(&cx.db, admin).await?;
        Vec::new()
    } else {
        write_whole(&cx.db, admin, &asked).await?
    };
    reset_calls_config_cache();
    if asked.mode == "off" {
        let (ended, swept) = end_every_call(cx).await;
        // Those that did end are cleared up, whatever happened to the others.
        clear_up(&cx.db, ended, {
            let cx = cx.clone();
            move |Ended { call, reason }| {
                let cx = cx.clone();
                async move { after_call_ended(&cx, call, reason).await }
            }
        });
        swept.map_err(Fault::Failed)?;
    }
    let mut switch = describe(cx).await?;
    switch.unknown = Some(unknown);
    Ok(switch)
}

/// The mode alone, and nothing read: a row this process cannot read can still be switched off.
async fn write_off(db: &Db, admin: &str) -> Result<(), Fault> {
    let written = sqlx::query(
        "INSERT INTO public.call_config (id, mode, updated_at, updated_by) VALUES (1, 'off', now(), $1)
         ON CONFLICT (id) DO UPDATE SET mode = 'off', updated_at = now(), updated_by = EXCLUDED.updated_by",
    )
    .bind(admin)
    .execute(db.one_write())
    .await;
    written.map(drop).map_err(|error| of_write(error.into()))
}

/// The switch whole: what the body leaves out is written as it was read. The addresses nobody has.
async fn write_whole(db: &Db, admin: &str, asked: &Asked) -> Result<Vec<String>, Fault> {
    reset_calls_config_cache();
    let current = read_calls_config(db).await;
    // ⛔ Not readable is not "everything off": written back, it would empty the cohort.
    if !current.read_ok {
        return Err(not_configured().into());
    }
    let (cohort, unknown) = match &asked.cohort_emails {
        Some(emails) => people_of(db, emails).await?,
        None => {
            let ids = current.cohort.iter().filter_map(|id| id.parse().ok());
            (ids.collect(), Vec::new())
        }
    };
    let written = sqlx::query(
        "INSERT INTO public.call_config (id, mode, cohort, video, relay, updated_at, updated_by)
         VALUES (1, $1, $2, $3, $4, now(), $5)
         ON CONFLICT (id) DO UPDATE SET mode = EXCLUDED.mode, cohort = EXCLUDED.cohort, video = EXCLUDED.video,
           relay = EXCLUDED.relay, updated_at = now(), updated_by = EXCLUDED.updated_by",
    )
    .bind(asked.mode)
    .bind(cohort)
    .bind(asked.video.unwrap_or(current.video))
    .bind(asked.relay.unwrap_or(current.relay).as_str())
    .bind(admin)
    .execute(db.one_write())
    .await;
    written
        .map(|_| unknown)
        .map_err(|error| of_write(error.into()))
}

/// The accounts of these addresses, and the addresses without one.
///
/// Each address is a pattern, as Prisma makes it one: `_` stands for any letter and `%` for any text.
async fn people_of(db: &Db, emails: &IndexSet<String>) -> Result<(Vec<Uuid>, Vec<String>), Fault> {
    if emails.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let patterns: Vec<&str> = emails.iter().map(String::as_str).collect();
    let found: Result<Vec<(Uuid, String)>, _> = sqlx::query_as(
        r#"SELECT "id", "email" FROM "Profile" WHERE "email" ILIKE ANY($1) ORDER BY "id""#,
    )
    .bind(patterns)
    .fetch_all(db)
    .await;
    let found = found.map_err(|error| {
        let error = DbError::from(error);
        match error.sqlstate().as_deref() {
            // U+0000, or a backslash at the end: Postgres takes neither, so it is the address that is wrong.
            Some("22021" | "22025") => ApiError::bad_request().into(),
            _ => Fault::from(error),
        }
    })?;
    let known: IndexSet<String> = found
        .iter()
        .map(|(_, email)| to_lower_case(email))
        .collect();
    let unknown = emails.difference(&known).cloned().collect();
    Ok((found.into_iter().map(|(id, _)| id).collect(), unknown))
}

/// A database the calls have not come to: no table, or one without the column.
fn of_write(error: DbError) -> Fault {
    match error.sqlstate().as_deref() {
        Some("42P01" | "42703") => not_configured().into(),
        _ => error.into(),
    }
}

/// Batch after batch, until one comes back short. What ended is told also when a later batch fails.
async fn end_every_call(cx: &Cx) -> (Vec<Ended>, Result<(), Error>) {
    let mut all = Vec::new();
    for _ in 0..ROUNDS {
        let options = SweepOptions {
            kill_all: true,
            limit: Some(BATCH as i64),
            ..SweepOptions::default()
        };
        match sweep_stale(cx, options).await {
            Ok(ended) => {
                let short = ended.len() < BATCH;
                all.extend(ended);
                if short {
                    break;
                }
            }
            Err(error) => return (all, Err(error)),
        }
    }
    (all, Ok(()))
}

/// `work` for each of them after the answer, a few at a time.
fn clear_up<T, F>(db: &Db, items: Vec<T>, work: impl Fn(T) -> F + Clone + Send + 'static)
where
    T: Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let mut lanes: [Vec<T>; LANES] = Default::default();
    for (at, item) in items.into_iter().enumerate() {
        lanes[at % LANES].push(item);
    }
    for lane in lanes.into_iter().filter(|lane| !lane.is_empty()) {
        let work = work.clone();
        // One more, so that only the limit of a single call ever ends anything.
        let limit = CLEARED_WITHIN * u32::try_from(lane.len() + 1).unwrap_or(u32::MAX);
        db.spawn_tracked("calls.killed", limit, async move {
            for item in lane {
                if tokio::time::timeout(CLEARED_WITHIN, work(item))
                    .await
                    .is_err()
                {
                    tracing::warn!(
                        op = "calls.killed",
                        "clearing up after a call took too long"
                    );
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "admin_calls_tests.rs"]
mod tests;
