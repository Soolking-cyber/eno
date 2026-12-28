//! `src/lib/last-seen.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! ⛔ Only a day may leave the server, never the moment: a page kept for a month then says too little about a seller, never too much.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::date::{parse, to_iso_string};
use serde::Serialize;

const DAY_MS: f64 = 86_400_000.0;

/// When a seller was last here, as a word. `key` is `today`, `week`, `month`, or nothing: then nothing is shown.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
pub struct LastSeenBucket {
    pub key: Option<&'static str>,
    pub en: &'static str,
    pub vi: &'static str,
}

impl LastSeenBucket {
    const NONE: Self = Self {
        key: None,
        en: "",
        vi: "",
    };

    const fn new(key: &'static str, en: &'static str, vi: &'static str) -> Self {
        Self {
            key: Some(key),
            en,
            vi,
        }
    }
}

/// The UTC day of a moment, `YYYY-MM-DD`.
#[must_use]
pub fn day_coarse(ms: Option<f64>) -> Option<String> {
    to_iso_string(ms?)?.get(..10).map(str::to_owned)
}

/// From 30 days on, and for a day that cannot be read, nothing. A form of date js-compat does not know counts as one that cannot be read.
#[must_use]
pub fn last_seen_bucket(day: Option<&str>, now_ms: f64) -> LastSeenBucket {
    let Some(day) = day.filter(|day| !day.is_empty()) else {
        return LastSeenBucket::NONE;
    };
    let start = parse(&format!("{day}T00:00:00Z")).unwrap_or(f64::NAN);
    let days = (now_ms - start) / DAY_MS;
    if days < 1.0 {
        LastSeenBucket::new("today", "Active today", "Hoạt động hôm nay")
    } else if days < 7.0 {
        LastSeenBucket::new("week", "Active this week", "Hoạt động tuần này")
    } else if days < 30.0 {
        LastSeenBucket::new("month", "Active this month", "Hoạt động tháng này")
    } else {
        // Also where `days` is NaN.
        LastSeenBucket::NONE
    }
}
