//! `src/lib/concierge/config.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! The concierge's runtime switch and its sessions, all in the key-value store: nothing else is read but the staff list. eno.vn
//! only. Every reading fails closed.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eno_base::{
    app_review_gates::{is_native_app_ua, is_native_voice_user_agent},
    log::{ErrorInfo, log_error},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_trust::user_blocks::is_staff_profile;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub const MODE_KEY: &str = "concierge:mode";
/// `/privacy` names the guide's recipients, so `all` may open it.
const VOICE_GUIDE_IN_PRIVACY: bool = true;
const MODE_CACHE_MS: i64 = 30_000;
pub const SESSION_MINUTES: i64 = 15;
/// What an account that is not the team's may use in one Vietnam day.
pub const DAILY_SECONDS: i64 = 600;
pub const MIN_SESSION_SECONDS: i64 = 30;
/// The least a session costs, however soon it is closed.
pub const MIN_CHARGE_SECONDS: i64 = 60;
pub const SITE_SESSIONS_PER_DAY: i64 = 600;
const ICT_OFFSET_MS: i64 = 7 * 3_600_000;
const DAY_MS: i64 = 24 * 3_600_000;
const DAY_TTL: Duration = Duration::from_secs(2 * 24 * 3600);
const SESSION_TTL: Duration = Duration::from_secs(15 * 60 + 60);
const ENDED_TTL: Duration = Duration::from_secs(15 * 60 + 120);
const OFFER_TTL: Duration = Duration::from_secs(120);
/// A hold younger than this with no session row is a start still on its way.
const HOLD_SETTLE_MS: i64 = 10_000;
const HOLD_WAIT_MS: i64 = 3_000;
const HOLD_POLL_MS: i64 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Staff,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Evisa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Account,
    Site,
}

/// `ConciergeSession`, as it is stored. The team's holds nothing, so it has no `budgetKey` and no `reserved`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub profile_id: String,
    pub deadline: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserved: Option<i64>,
}

fn session_key(id: &str) -> String {
    format!("concierge:session:{id}")
}

fn live_key(profile_id: &str) -> String {
    format!("concierge:live:{profile_id}")
}

fn offer_key(id: &str) -> String {
    format!("concierge:offer:{id}")
}

/// A stored number. The rows are written here and by the TypeScript, in whole numbers; a fraction is cut.
#[allow(clippy::cast_possible_truncation)]
fn number(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    v.as_i64().or_else(|| v.as_f64().map(|f| f.floor() as i64))
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// A stored row as a session. What is missing or of another type gives what it gives in JavaScript: no refund.
fn session_of(row: &Value, profile_id: &str) -> Session {
    Session {
        id: text(row, "id").unwrap_or("undefined").to_owned(),
        profile_id: profile_id.to_owned(),
        deadline: number(row.get("deadline")).unwrap_or(0),
        started_at: number(row.get("startedAt")),
        budget_key: text(row, "budgetKey").map(str::to_owned),
        reserved: number(row.get("reserved")),
    }
}

fn log(error: &DbError, op: &str) {
    let mut ctx = serde_json::Map::new();
    ctx.insert("op".to_owned(), op.into());
    log_error(
        ErrorInfo {
            name: Some("Error".to_owned()),
            message: error.to_string(),
            stack: None,
        },
        ctx,
    );
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> DbError {
    sqlx::Error::Io(std::io::Error::other(error)).into()
}

/// The switch as this process last read it, and when.
type Cache = Mutex<Option<(i64, Mode)>>;
static MODE: Cache = Mutex::new(None);

async fn mode_in(db: &Db, cache: &Cache, fresh: bool, now_ms: i64) -> Mode {
    let cached = cache.lock().ok().and_then(|c| *c);
    if let Some((at, mode)) = cached
        && !fresh
        && now_ms - at < MODE_CACHE_MS
    {
        return mode;
    }
    let mode = match db.kv().get::<Value>(MODE_KEY).await {
        Ok(Some(Value::String(v))) if v == "staff" => Mode::Staff,
        Ok(Some(Value::String(v))) if v == "all" => Mode::All,
        Ok(_) => Mode::Off,
        Err(error) => {
            log(&error, "concierge.mode");
            Mode::Off
        }
    };
    if let Ok(mut c) = cache.lock() {
        *c = Some((now_ms, mode));
    }
    mode
}

/// `readConciergeMode`: off for a missing, unreadable or unknown value.
pub async fn read_concierge_mode(cx: &Cx, fresh: bool, now_ms: i64) -> Mode {
    mode_in(&cx.db, &MODE, fresh, now_ms).await
}

fn clock_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

/// The answer of everything but the staff list; `None`: open to the team only.
async fn gate(db: &Db, cache: &Cache, ua: Option<&str>, fresh: bool, now_ms: i64) -> Option<bool> {
    // An app binary built before the voice guide is closed whatever the switch says.
    if is_native_app_ua(ua) && !is_native_voice_user_agent(ua) {
        return Some(false);
    }
    match mode_in(db, cache, fresh, now_ms).await {
        Mode::All if VOICE_GUIDE_IN_PRIVACY => Some(true),
        Mode::Off => Some(false),
        Mode::All | Mode::Staff => None,
    }
}

/// An unreadable staff list is not staff.
async fn is_staff(cx: &Cx, profile_id: &str) -> bool {
    // A text that is no id fails the read in TypeScript too.
    let Ok(id) = Uuid::parse_str(profile_id) else {
        return false;
    };
    is_staff_profile(cx, id).await.unwrap_or(false)
}

/// `conciergeOpenFor`: may this account use the concierge now, from this client?
pub async fn concierge_open_for(cx: &Cx, profile_id: &str, ua: Option<&str>, fresh: bool) -> bool {
    match gate(&cx.db, &MODE, ua, fresh, clock_ms()).await {
        Some(open) => open,
        None => is_staff(cx, profile_id).await,
    }
}

/// `randomBytes(16).toString('base64url')`.
fn new_id() -> Result<String, DbError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(failed)?;
    Ok(js_compat::base64::encode_url(&bytes))
}

/// Takes the account's one-session hold, ending the session behind it. How long it waited; `None`: refused.
async fn take_hold(db: &Db, profile_id: &str, id: &str, now: i64) -> Result<Option<i64>, DbError> {
    let kv = db.kv();
    let key = live_key(profile_id);
    let mut waited = 0;
    while waited <= HOLD_WAIT_MS {
        let at = now + waited;
        if kv
            .set_if_absent(&key, &json!({ "id": id, "at": at }), Some(SESSION_TTL))
            .await?
        {
            return Ok(Some(waited));
        }
        if let Some(held) = kv.get::<Value>(&key).await?.filter(truthy) {
            let behind = match text(&held, "id") {
                Some(held_id) => kv.get::<Value>(&session_key(held_id)).await?,
                None => None,
            };
            match behind.filter(|b| text(b, "profileId") == Some(profile_id)) {
                Some(behind) => end_in(db, &session_of(&behind, profile_id), at).await,
                None => {
                    let settled = held.get("at").and_then(Value::as_f64).is_none_or(|since| {
                        #[allow(clippy::cast_precision_loss)]
                        let age = at as f64 - since;
                        age >= HOLD_SETTLE_MS as f64
                    });
                    if text(&held, "id").is_none() || settled {
                        let current = kv.get::<Value>(&key).await?;
                        if same(current.as_ref().and_then(|c| c.get("id")), held.get("id")) {
                            kv.delete(&key).await?;
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(HOLD_POLL_MS.unsigned_abs())).await;
        waited += HOLD_POLL_MS;
    }
    Ok(None)
}

/// What JavaScript takes for true.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `===` of two values read separately: two objects are never the same one.
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    a == b && !matches!(a, Some(Value::Array(_) | Value::Object(_)))
}

/// What one start has taken, so that a give-back undoes exactly that.
#[derive(Default)]
struct Taken {
    counts: Vec<(String, i64)>,
    holding: bool,
}

impl Taken {
    async fn take(&mut self, db: &Db, key: &str, by: i64) -> Result<i64, DbError> {
        let n = db.kv().incr_by(key, by, Some(DAY_TTL)).await?;
        self.counts.push((key.to_owned(), by));
        Ok(n)
    }

    async fn give_back(&mut self, db: &Db, hold_key: &str, id: &str) {
        let kv = db.kv();
        for (key, by) in self.counts.drain(..) {
            // What cannot be handed back stays charged.
            let _ = kv.incr_by(&key, -by, Some(DAY_TTL)).await;
        }
        // Only while the hold is still this start's; else it ends with its TTL.
        if self.holding
            && let Ok(Some(hold)) = kv.get::<Value>(hold_key).await
            && text(&hold, "id") == Some(id)
        {
            let _ = kv.delete(hold_key).await;
        }
        self.holding = false;
    }
}

/// The day's caps, the hold and the session row of an account that is not the team's.
async fn claim(
    db: &Db,
    taken: &mut Taken,
    profile_id: &str,
    id: &str,
    now: i64,
) -> Result<Result<Session, Cap>, DbError> {
    let kv = db.kv();
    // The day the time comes out of: a start in its last seconds counts on the next.
    let to_midnight = |t: i64| (DAY_MS - ((t + ICT_OFFSET_MS) % DAY_MS)) / 1000;
    let late = to_midnight(now) < MIN_SESSION_SECONDS;
    let counted = if late {
        now + MIN_SESSION_SECONDS * 1000
    } else {
        now
    };
    let day = time::OffsetDateTime::from_unix_timestamp((counted + ICT_OFFSET_MS).div_euclid(1000))
        .map_err(failed)?
        .date();
    let day_left = if late {
        DAY_MS / 1000
    } else {
        to_midnight(now)
    };
    let budget_key = format!("concierge:seconds:{day}:{profile_id}");
    let hold_key = live_key(profile_id);
    // The site's day first: a start the site refuses must not have ended the account's live session.
    if taken
        .take(db, &format!("concierge:starts:{day}"), 1)
        .await?
        > SITE_SESSIONS_PER_DAY
    {
        return Ok(Err(Cap::Site));
    }
    let Some(waited) = take_hold(db, profile_id, id, now).await? else {
        return Ok(Err(Cap::Account));
    };
    taken.holding = true;
    let now = now + waited;
    // Hold everything left of the day.
    let held = taken.take(db, &budget_key, DAILY_SECONDS).await?;
    let mut used = held - DAILY_SECONDS;
    if used < 0 {
        // A negative day (a refund on an emptied key) is mended, never spent.
        kv.incr_by(&budget_key, -used, Some(DAY_TTL)).await?;
        used = 0;
    }
    let reserved = (DAILY_SECONDS - used)
        .min(SESSION_MINUTES * 60)
        .min(day_left - (waited + 999) / 1000);
    if reserved < MIN_SESSION_SECONDS {
        return Ok(Err(Cap::Account));
    }
    if reserved < DAILY_SECONDS {
        taken
            .take(db, &budget_key, -(DAILY_SECONDS - reserved))
            .await?;
    }
    // The hold lasts exactly as long as the session.
    let hold_ttl = Duration::from_secs(reserved.unsigned_abs());
    kv.set(&hold_key, &json!({ "id": id, "at": now }), Some(hold_ttl))
        .await?;
    let session = Session {
        id: id.to_owned(),
        profile_id: profile_id.to_owned(),
        deadline: now + reserved * 1000,
        started_at: Some(now),
        budget_key: Some(budget_key),
        reserved: Some(reserved),
    };
    kv.set(&session_key(id), &session, Some(SESSION_TTL))
        .await?;
    Ok(Ok(session))
}

async fn start_as(
    db: &Db,
    profile_id: &str,
    staff: bool,
    now: i64,
) -> Result<Result<Session, Cap>, DbError> {
    let id = new_id()?;
    if staff {
        let session = Session {
            id,
            profile_id: profile_id.to_owned(),
            deadline: now + SESSION_MINUTES * 60_000,
            started_at: Some(now),
            budget_key: None,
            reserved: None,
        };
        db.kv()
            .set(&session_key(&session.id), &session, Some(SESSION_TTL))
            .await?;
        return Ok(Ok(session));
    }
    let mut taken = Taken::default();
    let outcome = claim(db, &mut taken, profile_id, &id, now).await;
    // A refusal and a failure both give back what was taken.
    if !matches!(outcome, Ok(Ok(_))) {
        taken.give_back(db, &live_key(profile_id), &id).await;
    }
    outcome
}

/// `startSession`. An error: the caller refuses.
///
/// It runs in a task of its own: a caller that goes away must not leave the day's time taken and not handed back.
pub async fn start_session(
    cx: &Cx,
    profile_id: &str,
    now_ms: i64,
) -> Result<Result<Session, Cap>, DbError> {
    let (cx, profile_id) = (cx.clone(), profile_id.to_owned());
    tokio::spawn(async move {
        let staff = is_staff(&cx, &profile_id).await;
        start_as(&cx.db, &profile_id, staff, now_ms).await
    })
    .await
    .map_err(failed)?
}

async fn live_in(db: &Db, id: Option<&str>, profile_id: &str, now_ms: i64) -> Option<Session> {
    let id = id.filter(|id| {
        (16..=32).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })?;
    match db.kv().get::<Value>(&session_key(id)).await {
        Ok(row) => {
            let row = row?;
            let deadline = row.get("deadline").and_then(Value::as_f64)?;
            #[allow(clippy::cast_precision_loss)]
            let over = deadline <= now_ms as f64;
            (text(&row, "profileId") == Some(profile_id) && !over)
                .then(|| session_of(&row, profile_id))
        }
        Err(error) => {
            log(&error, "concierge.session");
            None
        }
    }
}

/// `liveSession`: the caller's session, or `None` (unknown, another's, over, or unreadable).
pub async fn live_session(
    cx: &Cx,
    id: Option<&str>,
    profile_id: &str,
    now_ms: i64,
) -> Option<Session> {
    live_in(&cx.db, id, profile_id, now_ms).await
}

async fn refund(db: &Db, s: &Session, budget_key: &str, reserved: i64, now: i64) -> bool {
    let kv = db.kv();
    let ended = format!("{}:ended", session_key(&s.id));
    let result = match kv.incr_by(&ended, 1, Some(ENDED_TTL)).await {
        Ok(1) => {
            let unused = (s.deadline.saturating_sub(now).div_euclid(1000))
                .max(0)
                .min(reserved.saturating_sub(MIN_CHARGE_SECONDS));
            if unused > 0 {
                kv.incr_by(budget_key, -unused, Some(DAY_TTL))
                    .await
                    .map(|_| ())
            } else {
                Ok(())
            }
        }
        // Ended before: the first end did the rest.
        Ok(_) => return false,
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        log(&error, "concierge.refund");
    }
    true
}

async fn end_in(db: &Db, s: &Session, now: i64) {
    let kv = db.kv();
    // The row goes first: time is handed back only for a session that can no longer be used.
    if kv.delete(&session_key(&s.id)).await.is_err() {
        return;
    }
    let Some(budget_key) = s.budget_key.as_deref().filter(|k| !k.is_empty()) else {
        return;
    };
    let Some(reserved) = s.reserved.filter(|r| *r > 0) else {
        return;
    };
    if !refund(db, s, budget_key, reserved, now).await {
        return;
    }
    // The hold goes last, and only while it is this session's; else it ends with its TTL.
    let key = live_key(&s.profile_id);
    if let Ok(Some(hold)) = kv.get::<Value>(&key).await
        && text(&hold, "id") == Some(s.id.as_str())
    {
        let _ = kv.delete(&key).await;
    }
}

/// `endSession`: ends it now and hands back the unused time, once. Never fails, and runs on when the caller goes away.
pub async fn end_session(cx: &Cx, s: &Session, now_ms: i64) {
    let (db, s) = (cx.db.clone(), s.clone());
    if let Err(error) = tokio::spawn(async move { end_in(&db, &s, now_ms).await }).await {
        log(&failed(error), "concierge.refund");
    }
}

async fn remember_in(db: &Db, session_id: &str) {
    let kv = db.kv();
    let key = offer_key(session_id);
    // A fresh offer starts its "taken" mark again. On a failure no offer is stored: the next yes is an ordinary turn.
    if kv.delete(&format!("{key}:taken")).await.is_ok() {
        let _ = kv.set(&key, &"evisa", Some(OFFER_TTL)).await;
    }
}

/// `rememberOffer`, of the one offer there is.
pub async fn remember_offer(cx: &Cx, session_id: &str) {
    remember_in(&cx.db, session_id).await;
}

async fn take_in(db: &Db, session_id: &str) -> Option<Offer> {
    let kv = db.kv();
    let key = offer_key(session_id);
    let offer = kv.get::<Value>(&key).await.ok()??;
    if offer.as_str() != Some("evisa") {
        return None;
    }
    // Only the first increment takes it.
    if kv
        .incr_by(&format!("{key}:taken"), 1, Some(OFFER_TTL))
        .await
        .ok()?
        != 1
    {
        return None;
    }
    let _ = kv.delete(&key).await;
    Some(Offer::Evisa)
}

/// `takeOffer`: taken once.
pub async fn take_offer(cx: &Cx, session_id: &str) -> Option<Offer> {
    take_in(&cx.db, session_id).await
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
