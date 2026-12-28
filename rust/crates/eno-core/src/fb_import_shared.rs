//! `src/lib/fb-import/shared.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use js_compat::number::round;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const FB_IMPORT_MAX_ITEMS: usize = 100;
pub const FB_IMPORT_MAX_PHOTOS: usize = 8;
pub const FB_IMPORT_RETENTION_DAYS: i64 = 7;
pub const FB_IMPORT_LEASE_MINUTES: i64 = 20;
pub const FB_IMPORT_MAX_ATTEMPTS: i32 = 3;
/// A job nobody could read within a day says so.
pub const FB_IMPORT_QUEUE_HOURS: i64 = 24;
pub const ACTIVE_JOB_STATUSES: [&str; 3] = ["queued", "reading", "sorting"];
/// What the model says Facebook's number means.
pub const PRICE_UNITS: [&str; 4] = ["as_is", "thousand", "million", "unknown"];

/// One listing as the worker read it. Serialised, it is the row's `raw`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportedItem {
    pub fb_item_id: String,
    pub title: String,
    pub description: Option<String>,
    pub price_amount: Option<String>,
    pub currency: Option<String>,
    pub location: Option<String>,
    pub condition: Option<String>,
    pub photos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkerReport {
    Items {
        job_id: String,
        lease_id: String,
        items: Vec<ReportedItem>,
    },
    Finished {
        job_id: String,
        lease_id: String,
    },
    NotFound {
        job_id: String,
        lease_id: String,
    },
    Unavailable {
        job_id: String,
        lease_id: String,
    },
    Error {
        job_id: String,
        lease_id: String,
    },
}

/// `z.string().max(max)`: zod 4 counts code points here, not UTF-16 units.
fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let s = value?.as_str()?;
    (s.chars().count() <= max).then(|| s.to_owned())
}

/// `.nullable()`: the key must be there. The outer `None` refuses.
#[allow(clippy::option_option)]
fn nullable(object: &Map<String, Value>, key: &str, max: usize) -> Option<Option<String>> {
    match object.get(key)? {
        Value::Null => Some(None),
        value => text(Some(value), max).map(Some),
    }
}

/// `reportedItem`: unknown keys are dropped.
fn reported_item(value: &Value) -> Option<ReportedItem> {
    let o = value.as_object()?;
    let id = o.get("fbItemId")?.as_str()?;
    if !((5..=30).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let photos = o.get("photos")?.as_array().filter(|p| p.len() <= 20)?;
    Some(ReportedItem {
        fb_item_id: id.to_owned(),
        title: text(o.get("title"), 300)?,
        description: nullable(o, "description", 10_000)?,
        price_amount: nullable(o, "priceAmount", 32)?,
        currency: nullable(o, "currency", 8)?,
        location: nullable(o, "location", 300)?,
        condition: nullable(o, "condition", 60)?,
        photos: photos
            .iter()
            .map(|p| text(Some(p), 2_000).filter(|p| is_facebook_photo_url(p)))
            .collect::<Option<_>>()?,
    })
}

/// `workerReport.safeParse`; `None` is the route's 400.
#[must_use]
pub fn parse_worker_report(value: &Value) -> Option<WorkerReport> {
    let o = value.as_object()?;
    let kind = o.get("kind")?.as_str()?;
    let job_id = text(o.get("jobId"), 64)?;
    let lease_id = text(o.get("leaseId"), 64)?;
    Some(match kind {
        "items" => {
            let items = o.get("items")?.as_array().filter(|i| i.len() <= 25)?;
            WorkerReport::Items {
                job_id,
                lease_id,
                items: items.iter().map(reported_item).collect::<Option<_>>()?,
            }
        }
        "finished" => WorkerReport::Finished { job_id, lease_id },
        "not_found" => WorkerReport::NotFound { job_id, lease_id },
        "unavailable" => WorkerReport::Unavailable { job_id, lease_id },
        "error" => WorkerReport::Error { job_id, lease_id },
        _ => return None,
    })
}

/// Only Facebook's own image hosts.
#[must_use]
pub fn is_facebook_photo_url(value: &str) -> bool {
    let Ok(u) = url::Url::parse(value) else {
        return false;
    };
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none_or(str::is_empty)
        && u.port().is_none()
        && u.host_str()
            .is_some_and(|h| h.ends_with(".fbcdn.net") || h == "fbcdn.net")
}

/// `/^\d{1,13}(\.\d{1,2})?$/`, as a number.
fn vnd_amount(amount: Option<&str>) -> Option<f64> {
    let amount = amount?;
    let digits = |s: &str, most: usize| {
        (1..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    let ok = match amount.split_once('.') {
        Some((whole, cents)) => digits(whole, 13) && digits(cents, 2),
        None => digits(amount, 13),
    };
    if ok { amount.parse().ok() } else { None }
}

/// `"5000000.00"` in VND is 5000000. Under 1,000 is shorthand, not a price; 0 stays.
#[must_use]
pub fn vnd_from_facebook(amount: Option<&str>, currency: Option<&str>) -> Option<i64> {
    if currency != Some("VND") {
        return None;
    }
    let n = round(vnd_amount(amount)?);
    if n > 0.0 && n < 1000.0 {
        return None;
    }
    // A whole number from 0 to 10^12.
    (n <= 1e12).then_some(n as i64)
}

/// The seller's own digits at the scale the model picked. `unit` is `None` where the model's answer had no word.
#[must_use]
pub fn price_from_unit(
    amount: Option<&str>,
    currency: Option<&str>,
    unit: Option<&str>,
) -> Option<i64> {
    let (factor, below) = match unit {
        Some("unknown") => return None,
        Some("million") => (1_000_000.0, 1_000.0),
        Some("thousand") => (1_000.0, 100_000.0),
        _ => return vnd_from_facebook(amount, currency),
    };
    match vnd_amount(amount) {
        Some(n) if currency == Some("VND") && n < below => {
            // Scaled before rounding.
            let price = round(n * factor);
            (price >= 1000.0).then_some(price as i64)
        }
        _ => vnd_from_facebook(amount, currency),
    }
}

/// A kept draft's price after Facebook's changed: a price that is still Facebook's own follows it, a typed one stays.
/// `was` and `now` are `(priceAmount, currency)`.
#[must_use]
pub fn price_after_facebook_change(
    current: Option<f64>,
    was: (Option<&str>, Option<&str>),
    now: (Option<&str>, Option<&str>),
) -> Option<f64> {
    let current = current?;
    if was == now {
        return Some(current);
    }
    let unit = PRICE_UNITS[..3].iter().find(|unit| {
        price_from_unit(was.0, was.1, Some(unit)).is_some_and(|p| p as f64 == current)
    });
    match unit {
        Some(unit) => price_from_unit(now.0, now.1, Some(unit)).map(|p| p as f64),
        None => Some(current),
    }
}
