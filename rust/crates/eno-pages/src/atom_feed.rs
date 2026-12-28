//! `src/lib/atom-feed.ts`; unit `area:page-feed_xml#1`, note `area-page-feed_xml-1.md`.
//!
//! The Atom feed of the newest public listings: the document, its one read, and the body the process holds (the cache of
//! `src/app/feed.xml/route.ts`). The body is fresh for 10 minutes; then served stale while the next one is built, up to 30
//! minutes of age; after a failed build no other starts for 60 seconds. Never an older body than 30 minutes.

use std::{
    fmt::{self, Display},
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::body::Bytes;
use eno_base::stale::listed_at;
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_listings::schema_feed::public_feed_scope;
use js_compat::{
    date::to_iso_string,
    text::{is_space, trim_end, utf16_len, utf16_truncate},
};
use sqlx::{Postgres, QueryBuilder};
use tokio::{sync::watch, time::Instant};
use url::Url;

/// Why a build failed. The text goes to the log, never to the visitor.
#[derive(Debug)]
pub enum FeedError {
    Db(DbError),
    /// The desks' settings cannot be read.
    Desks(ScopeError),
    /// The site's origin is no URL.
    Origin(url::ParseError),
}

impl Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => error.fmt(f),
            Self::Desks(error) => error.fmt(f),
            Self::Origin(error) => write!(f, "site origin: {error}"),
        }
    }
}

impl From<DbError> for FeedError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

pub const ATOM_FEED_PATH: &str = "/feed.xml";

pub const ATOM_FEED_CAP: i64 = 50;

/// In UTF-16 units.
const SUMMARY_CHARS: usize = 280;
/// A cut moves back to a space only past this place: `SUMMARY_CHARS * 0.6`.
const SUMMARY_WORD_FLOOR: usize = 168;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct AtomFeedRow {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub posted_at: DbTime,
    pub created_at: DbTime,
    pub listing_type: Option<String>,
    pub category_slug: String,
    pub category_name: String,
}

/// XML 1.0 text: the five entities, and the characters XML forbids dropped.
#[must_use]
pub fn xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// The start of a description, on one line, cut at a word.
#[must_use]
pub fn summary_of(description: Option<&str>) -> String {
    let words = description.unwrap_or_default().split(is_space);
    let flat = words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if utf16_len(&flat) <= SUMMARY_CHARS {
        return flat;
    }
    // A cut through a surrogate pair leaves U+FFFD, which is what the lone half becomes on the wire.
    let cut = utf16_truncate(&flat, SUMMARY_CHARS);
    let kept = match cut.rfind(' ') {
        Some(space) if utf16_len(&cut[..space]) > SUMMARY_WORD_FLOOR => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", trim_end(kept))
}

/// `toISOString()`. Every moment that a row or the clock can hold has one.
fn iso(millis: i64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let millis = millis as f64;
    to_iso_string(millis).unwrap_or_default()
}

/// `new URL(origin).host`.
fn host(origin: &str) -> Result<String, url::ParseError> {
    let url = Url::parse(origin)?;
    let name = url.host_str().unwrap_or_default();
    Ok(match url.port() {
        Some(port) => format!("{name}:{port}"),
        None => name.to_owned(),
    })
}

/// The document, newest entry first. `updated` is the newest entry's date, or `now_ms` with no entries.
///
/// # Errors
/// An origin that is no URL.
pub fn atom_feed_xml(
    rows: &[AtomFeedRow],
    origin: &str,
    now_ms: i64,
) -> Result<String, url::ParseError> {
    let mut dated: Vec<(DbTime, &AtomFeedRow)> = rows
        .iter()
        .map(|r| {
            let at = listed_at(r.posted_at, Some(r.created_at), r.listing_type.as_deref());
            (at, r)
        })
        .collect();
    // Newest first, then the greater id as JavaScript compares texts.
    dated.sort_by(|(a_at, a), (b_at, b)| {
        b_at.cmp(a_at)
            .then_with(|| b.id.encode_utf16().cmp(a.id.encode_utf16()))
    });
    let updated = iso(dated.first().map_or(now_ms, |(at, _)| at.millis()));
    let site = host(origin)?;
    let own = xml_text(&format!("{origin}{ATOM_FEED_PATH}"));
    let home = xml_text(&format!("{origin}/"));
    let mut lines = vec![
        r#"<?xml version="1.0" encoding="utf-8"?>"#.to_owned(),
        r#"<feed xmlns="http://www.w3.org/2005/Atom">"#.to_owned(),
        format!("  <id>{own}</id>"),
        format!(
            "  <title>{}</title>",
            xml_text(&format!("{site} — newest listings"))
        ),
        format!(r#"  <link rel="self" type="application/atom+xml" href="{own}"/>"#),
        format!(r#"  <link rel="alternate" type="text/html" href="{home}"/>"#),
        format!("  <updated>{updated}</updated>"),
        format!(
            "  <author><name>{}</name><uri>{home}</uri></author>",
            xml_text(&site)
        ),
    ];
    for (at, r) in dated {
        let url = xml_text(&format!("{origin}/listings/{}", r.id));
        let at = iso(at.millis());
        let summary = summary_of(r.description.as_deref());
        lines.push("  <entry>".to_owned());
        lines.push(format!("    <id>{url}</id>"));
        lines.push(format!("    <title>{}</title>", xml_text(&r.title)));
        lines.push(format!(
            r#"    <link rel="alternate" type="text/html" href="{url}"/>"#
        ));
        lines.push(format!("    <published>{at}</published>"));
        lines.push(format!("    <updated>{at}</updated>"));
        lines.push(format!(
            r#"    <category term="{}" label="{}"/>"#,
            xml_text(&r.category_slug),
            xml_text(&r.category_name)
        ));
        if !summary.is_empty() {
            lines.push(format!(
                r#"    <summary type="text">{}</summary>"#,
                xml_text(&summary)
            ));
        }
        lines.push("  </entry>".to_owned());
    }
    lines.push("</feed>".to_owned());
    lines.push(String::new());
    Ok(lines.join("\n"))
}

/// The newest rows that `condition` lets through.
async fn newest(
    db: &Db,
    condition: impl FnOnce(&mut QueryBuilder<Postgres>),
) -> Result<Vec<AtomFeedRow>, DbError> {
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT l.id, l.title, l.description, l."postedAt" AS posted_at, l."createdAt" AS created_at,
  l."listingType" AS listing_type, c.slug AS category_slug, c.name AS category_name
FROM "Listing" l
JOIN "Category" c ON c.id = l."categoryId"
WHERE "#,
    );
    condition(&mut sql);
    sql.push(r#" ORDER BY l."postedAt" DESC, l.id DESC LIMIT "#)
        .push_bind(ATOM_FEED_CAP);
    Ok(sql.build_query_as().fetch_all(db).await?)
}

/// One bounded read of the public set (the schema feed's), then the document.
///
/// # Errors
/// A read that fails, or an origin that is no URL.
pub async fn atom_feed_body(
    db: &Db,
    scope: &EditionScope,
    origin: &str,
) -> Result<String, FeedError> {
    let scope = public_feed_scope(db, scope).await?;
    let rows = newest(db, |sql| scope.push_where(sql)).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now_ms = now.map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX));
    atom_feed_xml(&rows, origin, now_ms).map_err(FeedError::Origin)
}

const TTL: Duration = Duration::from_millis(600_000);
/// A taken-down listing must leave the feed: past this age a body is never served, stale or not.
const MAX_STALE: Duration = Duration::from_millis(1_800_000);
/// After a failed read, wait before the next one.
const RETRY: Duration = Duration::from_millis(60_000);
/// A stalled read must not hold the single flight for ever.
const BUILD_LIMIT: Duration = Duration::from_millis(30_000);

/// What a build in flight tells those who wait: nothing yet, then the body or that it failed.
type Flight = watch::Receiver<Option<Option<Bytes>>>;

#[derive(Debug, Default)]
struct Held {
    /// The body and when its build ended.
    body: Option<(Bytes, Instant)>,
    building: Option<Flight>,
    failed_at: Option<Instant>,
}

/// One of these for each process: the body, and the one build that may be under way.
#[derive(Debug, Default)]
pub struct AtomFeedCache {
    held: Mutex<Held>,
}

impl AtomFeedCache {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The body to send, or `None` for 503. `build` is called only where a build is due.
    pub async fn body<F, Fut, E>(self: &Arc<Self>, build: F) -> Option<Bytes>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, E>> + Send + 'static,
        E: Display + Send + 'static,
    {
        let mut flight = {
            let now = Instant::now();
            let mut held = self.held();
            let age = held.body.as_ref().map(|(_, at)| now.duration_since(*at));
            if age.is_some_and(|age| age < TTL) {
                return held.body.as_ref().map(|(body, _)| body.clone());
            }
            let waited = held
                .failed_at
                .is_none_or(|at| now.duration_since(at) >= RETRY);
            if held.building.is_none() && waited {
                held.building = Some(self.start(build));
            }
            if age.is_some_and(|age| age < MAX_STALE) {
                return held.body.as_ref().map(|(body, _)| body.clone());
            }
            held.building.clone()?
        };
        let end = flight.wait_for(Option::is_some).await.ok()?;
        end.clone().flatten()
    }

    /// Starts a build that needs nobody to wait for it.
    fn start<F, Fut, E>(self: &Arc<Self>, build: F) -> Flight
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, E>> + Send + 'static,
        E: Display + Send + 'static,
    {
        let (tell, flight) = watch::channel(None);
        let cache = Arc::clone(self);
        tokio::spawn(async move {
            // A task of its own: past the time limit it goes on and its result is dropped, as the read does in TypeScript.
            // A panic in it is a failed build like any other.
            let work = tokio::spawn(async move { build().await });
            let built = match tokio::time::timeout(BUILD_LIMIT, work).await {
                Ok(Ok(Ok(body))) => Ok(Bytes::from(body)),
                Ok(Ok(Err(error))) => Err(error.to_string()),
                Ok(Err(panic)) => Err(panic.to_string()),
                Err(_) => Err("atom feed read timed out".to_owned()),
            };
            let body = {
                let mut held = cache.held();
                held.building = None;
                match built {
                    Ok(body) => {
                        held.body = Some((body.clone(), Instant::now()));
                        Some(body)
                    }
                    Err(error) => {
                        held.failed_at = Some(Instant::now());
                        tracing::error!(%error, "feed.xml rebuild failed");
                        None
                    }
                }
            };
            // Nobody may be listening.
            let _ = tell.send(Some(body));
        });
        flight
    }
}

#[cfg(test)]
#[path = "atom_feed_tests.rs"]
mod tests;
