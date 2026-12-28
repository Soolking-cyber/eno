//! `src/lib/indexnow-diff.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.
//!
//! What changed between two snapshots of the sitemaps and what one cron run does about it. No I/O.

use std::collections::{HashMap, HashSet};

use eno_base::lang_pinned::{VI_PILOT, folder_prefixed, strip_vi_prefix};
use eno_db::DbTime;
use indexmap::IndexMap;
use js_compat::order::compare_utf16;
use js_compat::text::trim;
use serde::Serialize;
use serde_json::{Map, Value};
use url::Url;

pub const INDEXNOW_HOST: &str = "eno.vn";
/// IndexNow takes up to this many URLs in one POST.
pub const BATCH_MAX: usize = 10_000;
/// The guard: more removals than this in one run...
pub const GUARD_MAX_REMOVALS: usize = 50;
/// ...or the count of URLs falling by more than this share.
pub const GUARD_MAX_DROP: f64 = 0.3;
/// A trip continues the hold while it still removes this share of the hold's first set.
pub const HOLD_OVERLAP: f64 = 0.9;
/// The automatic re-baseline: this many trips of one hold...
pub const REBASELINE_TRIPS: f64 = 3.0;
/// ...and this long since the first.
pub const REBASELINE_AFTER_MS: f64 = 72_000_000.0;

/// A stored address that `new URL` refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadUrl(pub String);

impl std::fmt::Display for BadUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid URL: {}", self.0)
    }
}

impl std::error::Error for BadUrl {}

/// Stored under `indexnow:v1:eno.vn`: every loc and its `<lastmod>`, `""` when it has none.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub v: u8,
    pub saved_at: String,
    pub urls: HashMap<String, String>,
}

/// Stored under `indexnow:hold` while the guard is tripped.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hold {
    pub reason: String,
    pub removed: Vec<String>,
    /// A JavaScript number.
    pub count: f64,
    pub first_at: String,
    pub last_at: String,
    pub overlap: f64,
    /// Fields of a stored hold that nothing here names: a continued hold keeps them.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// The snapshot to save if the run is accepted.
    pub next: HashMap<String, String>,
    pub prev_count: usize,
    pub curr_count: usize,
    pub frozen_kept: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunPlan {
    /// No stored snapshot: save one, send nothing.
    Baseline { next: Snapshot, count: usize },
    /// `?rebaseline=1`: accept, send nothing.
    ManualRebaseline { next: Snapshot, diff: Diff },
    /// Under the guard: send, accept, drop the hold.
    Send {
        url_list: Vec<String>,
        next: Snapshot,
        diff: Diff,
    },
    /// The guard tripped and the hold is not ripe: save it, send nothing.
    Trip { hold: Hold, diff: Diff },
    /// The hold is ripe: send what was added and changed, all of it, then accept.
    AutoRebaseline {
        url_list: Vec<String>,
        hold: Hold,
        next: Snapshot,
        diff: Diff,
    },
}

/// One pass each, `&amp;` last.
fn decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// `https://eno.vn/…` only.
pub fn is_eligible_url(loc: &str) -> bool {
    Url::parse(loc).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str() == Some(INDEXNOW_HOST) && u.port().is_none()
    })
}

/// The first `open…close` of `s`, as a lazy regular expression finds it: what is inside and what follows.
fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    let (_, after) = s.split_once(open)?;
    after.split_once(close)
}

/// A `<urlset>` as loc to lastmod, eno.vn only, and the count of every `<loc>`.
pub fn parse_urlset(xml: &str) -> (IndexMap<String, String>, usize) {
    let mut urls = IndexMap::new();
    let mut raw_count = 0;
    let mut rest = xml;
    while let Some((entry, after)) = between(rest, "<url>", "</url>") {
        rest = after;
        let Some((loc, _)) = between(entry, "<loc>", "</loc>") else {
            continue;
        };
        if loc.is_empty() {
            continue;
        }
        raw_count += 1;
        let url = decode(trim(loc));
        if !is_eligible_url(&url) {
            continue;
        }
        let lastmod = between(entry, "<lastmod>", "</lastmod>").map_or("", |(v, _)| trim(v));
        urls.insert(url, decode(lastmod));
    }
    (urls, raw_count)
}

/// A `<sitemapindex>`'s child locs, in order.
pub fn parse_sitemap_index(xml: &str) -> Vec<String> {
    let mut locs = Vec::new();
    let mut rest = xml;
    while let Some((_, entry)) = rest.split_once("<sitemap>") {
        let Some((loc, after)) = between(entry, "<loc>", "</loc>") else {
            break;
        };
        let Some((_, after)) = after.split_once("</sitemap>") else {
            break;
        };
        locs.push(decode(trim(loc)));
        rest = after;
    }
    locs
}

/// A frozen entry that ends in `/` is a path prefix; any other is one path.
pub fn is_frozen(loc: &str, frozen: &[String]) -> bool {
    if frozen.is_empty() {
        return false;
    }
    let Ok(url) = Url::parse(loc) else {
        return false;
    };
    let path = url.path();
    frozen.iter().any(|f| {
        if f.ends_with('/') {
            path.starts_with(f.as_str())
        } else {
            path == f
        }
    })
}

fn sorted(mut list: Vec<String>) -> Vec<String> {
    list.sort_by(|a, b| compare_utf16(a, b));
    list
}

/// Changed: both sides carry a lastmod and it moved. A frozen URL keeps its old entry and counts for nothing.
pub fn diff_snapshots(
    prev: &HashMap<String, String>,
    curr: &IndexMap<String, String>,
    frozen: &[String],
) -> Diff {
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut removed = Vec::new();
    let mut next = HashMap::new();
    let (mut prev_count, mut curr_count, mut frozen_kept) = (0, 0, 0);
    for (loc, lastmod) in prev {
        if is_frozen(loc, frozen) {
            next.insert(loc.clone(), lastmod.clone());
            frozen_kept += 1;
            continue;
        }
        prev_count += 1;
        if !curr.contains_key(loc) {
            removed.push(loc.clone());
        }
    }
    for (loc, lastmod) in curr {
        if is_frozen(loc, frozen) {
            continue;
        }
        curr_count += 1;
        match prev.get(loc) {
            None => {
                added.push(loc.clone());
                next.insert(loc.clone(), lastmod.clone());
            }
            Some(before) => {
                if !before.is_empty() && !lastmod.is_empty() && before != lastmod {
                    changed.push(loc.clone());
                }
                let kept = if lastmod.is_empty() { before } else { lastmod };
                next.insert(loc.clone(), kept.clone());
            }
        }
    }
    Diff {
        added: sorted(added),
        changed: sorted(changed),
        removed: sorted(removed),
        next,
        prev_count,
        curr_count,
        frozen_kept,
    }
}

/// Pages, not addresses: a page's own URL, its `/vi` one and its copies in the language folders count once between them. A listing whose
/// own page stays (`next`) is not counted for a language it lost.
pub fn guarded_removals(
    removed: &[String],
    next: &HashMap<String, String>,
) -> Result<usize, BadUrl> {
    let mut pages = HashSet::new();
    for loc in removed {
        let url = Url::parse(loc).map_err(|_| BadUrl(loc.clone()))?;
        let path = folder_prefixed(url.path(), &VI_PILOT).map_or(url.path(), |(_, plain)| plain);
        let plain = plain_of_listing(path).unwrap_or_else(|| strip_vi_prefix(path, &VI_PILOT));
        let stays = plain.starts_with("/listings/")
            && next.contains_key(&format!("{}{plain}", url.origin().ascii_serialization()));
        if !stays {
            pages.insert(plain.to_owned());
        }
    }
    Ok(pages.len())
}

/// `/vi/listings/<id>`, which each listing decides for itself, so that no list of families has it.
fn plain_of_listing(path: &str) -> Option<&str> {
    let plain = path.strip_prefix("/vi")?;
    let id = plain.strip_prefix("/listings/")?;
    (!id.is_empty() && !id.contains('/')).then_some(plain)
}

/// Why the guard trips, `None` when it does not.
pub fn guard_trip(d: &Diff) -> Result<Option<String>, BadUrl> {
    let counted = guarded_removals(&d.removed, &d.next)?;
    let max = GUARD_MAX_REMOVALS;
    if counted > max {
        let all = d.removed.len();
        return Ok(Some(if counted == all {
            format!("removed {counted} URLs (more than {max})")
        } else {
            format!(
                "removed {all} URLs, {counted} with a page's languages as one (more than {max})"
            )
        }));
    }
    let (prev, curr) = (d.prev_count, d.curr_count);
    if prev > 0 && (curr as f64) < prev as f64 * (1.0 - GUARD_MAX_DROP) {
        let percent = js_compat::number::to_string(GUARD_MAX_DROP * 100.0);
        return Ok(Some(format!(
            "URL count fell from {prev} to {curr} (more than {percent}%)"
        )));
    }
    Ok(None)
}

/// The share of the hold's first removed set that this run still removes.
pub fn hold_overlap(original: &[String], removed: &[String]) -> f64 {
    if original.is_empty() {
        return 0.0;
    }
    let now: HashSet<&str> = removed.iter().map(String::as_str).collect();
    let hit = original.iter().filter(|u| now.contains(u.as_str())).count();
    hit as f64 / original.len() as f64
}

/// The hold after a trip: it goes on while the run covers enough of its first set, else a new one starts.
pub fn next_hold(hold: Option<&Hold>, removed: &[String], now: DbTime, reason: &str) -> Hold {
    let at = now.to_string();
    if let Some(hold) = hold {
        let overlap = hold_overlap(&hold.removed, removed);
        if overlap >= HOLD_OVERLAP {
            return Hold {
                reason: reason.to_owned(),
                count: hold.count + 1.0,
                last_at: at,
                overlap,
                ..hold.clone()
            };
        }
    }
    Hold {
        reason: reason.to_owned(),
        removed: sorted(removed.to_vec()),
        count: 1.0,
        first_at: at.clone(),
        last_at: at,
        overlap: 1.0,
        extra: Map::new(),
    }
}

/// Enough trips, the first long enough ago: the removal is real. A `firstAt` that is no date is never ripe.
pub fn should_rebaseline(hold: &Hold, now: DbTime) -> bool {
    hold.count >= REBASELINE_TRIPS
        && js_compat::date::parse(&hold.first_at)
            .is_ok_and(|first| now.millis() as f64 - first >= REBASELINE_AFTER_MS)
}

pub fn batches(u: &[String]) -> std::slice::Chunks<'_, String> {
    u.chunks(BATCH_MAX)
}

/// A stored value that is not a v1 snapshot is no snapshot. What this code never writes (a list for `urls`, a lastmod that is not
/// text) is read as JavaScript would compare it: the keys are present, a falsy lastmod is `""`.
pub fn as_snapshot(v: &Value) -> Option<Snapshot> {
    if v.get("v").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let lastmod = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null | Value::Bool(false) => String::new(),
        Value::Number(n) if n.as_f64() == Some(0.0) => String::new(),
        other => other.to_string(),
    };
    let urls = match v.get("urls")? {
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), lastmod(v))).collect(),
        Value::Array(list) => list
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), lastmod(v)))
            .collect(),
        _ => return None,
    };
    let saved_at = v.get("savedAt").and_then(Value::as_str).unwrap_or_default();
    Some(Snapshot {
        v: 1,
        saved_at: saved_at.to_owned(),
        urls,
    })
}

/// A hold needs a list, a number and a text; the other fields are not checked.
pub fn as_hold(v: &Value) -> Option<Hold> {
    let mut extra = v.as_object()?.clone();
    let removed = extra.get("removed")?.as_array()?;
    // Something that is not text can match no URL; its JSON text cannot either.
    let removed = removed
        .iter()
        .map(|u| u.as_str().map_or_else(|| u.to_string(), str::to_owned))
        .collect();
    let count = extra.get("count")?.as_f64()?;
    let first_at = extra.get("firstAt")?.as_str()?.to_owned();
    let text = |key: &str| extra.get(key).and_then(Value::as_str).unwrap_or_default();
    let reason = text("reason").to_owned();
    let last_at = text("lastAt").to_owned();
    let overlap = extra.get("overlap").and_then(Value::as_f64).unwrap_or(0.0);
    for key in ["reason", "removed", "count", "firstAt", "lastAt", "overlap"] {
        extra.remove(key);
    }
    Some(Hold {
        reason,
        removed,
        count,
        first_at,
        last_at,
        overlap,
        extra,
    })
}

/// One cron run's decision, from what it read.
pub fn plan_run(
    prev: Option<&Snapshot>,
    curr: &IndexMap<String, String>,
    frozen: &[String],
    hold: Option<&Hold>,
    now: DbTime,
    rebaseline: bool,
) -> Result<RunPlan, BadUrl> {
    let snapshot = |urls| Snapshot {
        v: 1,
        saved_at: now.to_string(),
        urls,
    };
    let Some(prev) = prev else {
        // A first run has nothing to carry for a frozen URL: it leaves it out.
        let urls: HashMap<String, String> = curr
            .iter()
            .filter(|(loc, _)| !is_frozen(loc, frozen))
            .map(|(loc, lastmod)| (loc.clone(), lastmod.clone()))
            .collect();
        let count = urls.len();
        return Ok(RunPlan::Baseline {
            next: snapshot(urls),
            count,
        });
    };
    let diff = diff_snapshots(&prev.urls, curr, frozen);
    let next = snapshot(diff.next.clone());
    if rebaseline {
        return Ok(RunPlan::ManualRebaseline { next, diff });
    }
    let added_and_changed = || diff.added.iter().chain(&diff.changed).cloned();
    let Some(reason) = guard_trip(&diff)? else {
        let url_list = added_and_changed()
            .chain(diff.removed.iter().cloned())
            .collect();
        return Ok(RunPlan::Send {
            url_list,
            next,
            diff,
        });
    };
    let held = next_hold(hold, &diff.removed, now, &reason);
    if !should_rebaseline(&held, now) {
        return Ok(RunPlan::Trip { hold: held, diff });
    }
    Ok(RunPlan::AutoRebaseline {
        url_list: added_and_changed().collect(),
        hold: held,
        next,
        diff,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "indexnow_diff_tests.rs"]
mod tests;
