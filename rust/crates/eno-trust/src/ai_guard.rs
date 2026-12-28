//! `src/lib/ai-guard.ts`; unit `shared:lib#4`, note `shared-lib-4.md`.
//!
//! What may still be spent on AI today. Every limit is strict: without the database nothing is spent.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::StatusCode;
use axum::response::Response;
use eno_db::{Db, DbTime, Window};
use eno_guard::{ClientIp, error_text};
use js_compat::{date, text, value};
use serde_json::Value;

pub const AI_HOURLY_LIMIT: i32 = 10;
pub const AI_GLOBAL_DAILY_LIMIT: i32 = 1500;
/// Apart from the shared pool, so a busy day of the others leaves the teachers theirs.
pub const AI_TEACHER_RESERVE_DAILY: i32 = 500;
/// No feature takes more than half of the pool.
pub const AI_FEATURE_DAILY_SHARE: i32 = 750;
pub const AI_ACCOUNT_DAILY_LIMIT: i32 = 150;
pub const AI_GUEST_DAILY_LIMIT: i32 = 10;
pub const AI_GUEST_GLOBAL_DAILY: i32 = 300;

const EVERYBODY: &str = "global";

async fn within(db: &Db, name: &str, key: &str, limit: i32, window: Window) -> bool {
    db.rate_limit_strict(name, key, limit, window).await.success
}

pub async fn charge_ai_global(db: &Db, feature: &str) -> bool {
    let name = format!("ai-global-{feature}");
    within(
        db,
        &name,
        EVERYBODY,
        AI_FEATURE_DAILY_SHARE,
        Window::days(1),
    )
    .await
        && within(
            db,
            "ai-global",
            EVERYBODY,
            AI_GLOBAL_DAILY_LIMIT,
            Window::days(1),
        )
        .await
}

pub async fn charge_ai_teacher_reserve(db: &Db) -> bool {
    let limit = AI_TEACHER_RESERVE_DAILY;
    within(db, "ai-global-teachers", EVERYBODY, limit, Window::days(1)).await
}

/// Who asks for a photo check. Each has a budget of its own for the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoCheckLane {
    Upload,
    Pass,
    Sweep,
}

impl PhotoCheckLane {
    pub const ALL: [Self; 3] = [Self::Upload, Self::Pass, Self::Sweep];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Pass => "pass",
            Self::Sweep => "sweep",
        }
    }

    /// Checks in one day.
    #[must_use]
    pub const fn daily(self) -> i32 {
        match self {
            Self::Upload | Self::Pass => 3_000,
            Self::Sweep => 10_000,
        }
    }

    fn key(self, now: DbTime) -> String {
        let day = date::to_iso_string(now.millis() as f64).unwrap_or_default();
        let day = text::utf16_truncate(&day, 10);
        format!("ai-global-listing-photos-{}:{day}", self.as_str())
    }
}

/// `AI_LISTING_PHOTO_DAILY`: all three together.
pub const AI_LISTING_PHOTO_DAILY: i32 =
    PhotoCheckLane::Upload.daily() + PhotoCheckLane::Pass.daily() + PhotoCheckLane::Sweep.daily();

const TWO_DAYS: Duration = Duration::from_secs(2 * 86_400);

/// One check of the lane's budget. A refused one is given back.
pub async fn charge_ai_photo_check(db: &Db, lane: PhotoCheckLane) -> bool {
    let key = lane.key(DbTime::now());
    match db.kv().incr_by(&key, 1, Some(TWO_DAYS)).await {
        Ok(count) if count <= i64::from(lane.daily()) => true,
        // What cannot be given back only makes the day shorter.
        Ok(_) => {
            let _ = db.kv().incr_by(&key, -1, Some(TWO_DAYS)).await;
            false
        }
        Err(_) => false,
    }
}

/// Whether the lane has budget left, without taking any.
pub async fn photo_lane_open(db: &Db, lane: PhotoCheckLane) -> bool {
    match db.kv().get::<Value>(&lane.key(DbTime::now())).await {
        Ok(None) => true,
        Ok(Some(count)) => value::to_number(Some(&count)) < f64::from(lane.daily()),
        Err(_) => false,
    }
}

/// 40 an hour and 120 a day.
pub async fn charge_account_photo_check(db: &Db, profile: &str) -> bool {
    let (hour, day) = (Window::hours(1), Window::days(1));
    within(db, "ai-listing-photos-account-h", profile, 40, hour).await
        && within(db, "ai-listing-photos-account-d", profile, 120, day).await
}

fn refused() -> Response {
    error_text(StatusCode::TOO_MANY_REQUESTS, "rate_limited")
}

fn signed_out() -> Response {
    error_text(StatusCode::UNAUTHORIZED, "auth_required")
}

/// For an AI feature of an account: `hourly` uses an hour, the account's limit for the day and the pool everybody shares. `profile` is the
/// answer of `getCurrentProfileId()`. `skip_global`: the feature has a pool of its own. `Err` is the answer to send.
pub async fn ai_guard(
    db: &Db,
    profile: Option<&str>,
    name: &str,
    hourly: i32,
    skip_global: bool,
) -> Result<(), Box<Response>> {
    let Some(profile) = profile.filter(|profile| !profile.is_empty()) else {
        return Err(Box::new(signed_out()));
    };
    let (hour, day) = (format!("ai-{name}"), format!("ai-{name}-day"));
    let free = within(db, &hour, profile, hourly, Window::hours(1)).await
        && within(db, &day, profile, AI_ACCOUNT_DAILY_LIMIT, Window::days(1)).await
        && (skip_global || charge_ai_global(db, name).await);
    if free {
        Ok(())
    } else {
        Err(Box::new(refused()))
    }
}

async fn guest_may(db: &Db, name: &str, ip: &str) -> bool {
    // Without an address of its own a guest cannot be counted.
    if matches!(ip, "off-edge" | "anon") {
        return false;
    }
    let (own, all) = (
        format!("ai-guest-{name}"),
        format!("ai-guest-global-{name}"),
    );
    within(db, &own, ip, AI_GUEST_DAILY_LIMIT, Window::days(1)).await
        && within(db, &all, EVERYBODY, AI_GUEST_GLOBAL_DAILY, Window::days(1)).await
}

/// [`ai_guard`], and a few uses a day for somebody signed out.
pub async fn ai_guard_or_guest(
    db: &Db,
    profile: Option<&str>,
    ip: &ClientIp,
    name: &str,
    hourly: i32,
) -> Result<(), Box<Response>> {
    if profile.is_some_and(|profile| !profile.is_empty()) {
        return ai_guard(db, profile, name, hourly, false).await;
    }
    if guest_may(db, name, &ip.0).await {
        Ok(())
    } else {
        Err(Box::new(signed_out()))
    }
}

#[cfg(test)]
#[path = "ai_guard_tests.rs"]
mod tests;
