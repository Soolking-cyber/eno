//! `src/app/api/profile/reminder-prefs/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The switch for the daily reminder.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, response::Response};
use eno_core::cx::Cx;

use super::profile_digest_prefs::Switch;

static DAILY_REMINDER: Switch = Switch {
    path: "/api/profile/reminder-prefs",
    key: "dailyReminderOptIn",
    name: "daily",
};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    DAILY_REMINDER.routes(to_next)
}
