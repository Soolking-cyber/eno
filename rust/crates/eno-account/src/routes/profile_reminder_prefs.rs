//! `src/app/api/profile/reminder-prefs/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The switch for the daily reminder.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::Cx;

use super::profile_digest_prefs::Switch;

static DAILY_REMINDER: Switch = Switch {
    path: "/api/profile/reminder-prefs",
    key: "dailyReminderOptIn",
    is_on: |profile| profile.daily_reminder_opt_in,
    write: r#"UPDATE "Profile" SET "dailyReminderOptIn" = $2, "updatedAt" = $3 WHERE id = $1"#,
};

pub fn routes() -> Router<Cx> {
    DAILY_REMINDER.routes()
}
