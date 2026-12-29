//! `src/app/api/ads/[id]/event/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The browser says that it showed an ad (`t: "i"`) or that it was clicked (`t: "c"`), with the id of its session (`s`). Anybody may, there is
//! no sign-in and no limit: [`AdStats`] counts a session and an address only so often. The answer is always an empty 204, whatever came.
//!
//! A known bot, a prefetch and an ad that does not run now count as invalid traffic, an id that is no ad as nothing. These are the figures an
//! advertiser reads, not a bill: the price is flat. ⛔ [`AdStats`] is the one that `/api/ads/mine` reads.
#![warn(unused, clippy::all, clippy::todo)]

use std::{future::Future, pin::Pin, sync::Arc};

use axum::{
    Extension, Router,
    body::{Body, HttpBody},
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use eno_base::bot_ua::is_bot_request;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ClientIp, exports, rate_key_for_ip};
use js_compat::{json, text::utf16_truncate};

use crate::{
    serve::{AdEventState, AdServe},
    stats::{AdEvent, AdEventKind, AdStats},
};

/// As much of a body as is read, in UTF-16 units. A longer one is cut, not refused.
const MOST_UNITS: usize = 300;
/// They need no more bytes: three for each unit, and the mark at the start, which is no text.
const MOST_BYTES: usize = 3 * MOST_UNITS + 3;

/// The ads that run, and the counters.
trait Ads: Clone + Send + Sync + 'static {
    /// Never fails: ads that cannot be read are none.
    fn state(&self, id: &str, now: DbTime) -> impl Future<Output = AdEventState> + Send;
    fn count(&self, event: AdEvent<'_>);
}

#[derive(Clone)]
struct Live {
    serve: Arc<AdServe>,
    stats: Arc<AdStats>,
}

impl Ads for Live {
    async fn state(&self, id: &str, now: DbTime) -> AdEventState {
        self.serve.ad_event_state(id, now).await
    }

    fn count(&self, event: AdEvent<'_>) {
        self.stats.record(event);
    }
}

/// Both are those of the service: the set of ads that the feed serves, and the counters that every reader of figures has.
pub fn routes(serve: Arc<AdServe>, stats: Arc<AdStats>) -> Router<Cx> {
    routes_for(Live { serve, stats })
}

fn routes_for(ads: impl Ads) -> Router<Cx> {
    let post = async move |State(cx): State<Cx>,
                           id: Result<Path<String>, PathRejection>,
                           ip: Extension<ClientIp>,
                           headers: HeaderMap,
                           body: Body| {
        if let Ok(Path(id)) = id {
            event(&cx.db, ads.clone(), id, &ip.0, &headers, body).await;
        }
        let kept = HeaderValue::from_static("no-store");
        (StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, kept)]).into_response()
    };
    Router::new().route("/api/ads/{id}/event", exports().post(post).done())
}

async fn event(
    db: &Db,
    ads: impl Ads,
    id: String,
    ClientIp(ip): &ClientIp,
    headers: &HeaderMap,
    body: Body,
) {
    // `/^[a-z0-9]{8,40}$/i`
    if !(8..=40).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return;
    }
    let Some((kind, sid)) = start_of(body).await.and_then(|body| beacon(&body)) else {
        return;
    };
    let ip = rate_key_for_ip(ip);
    let givt = is_bot_request(headers) || is_prefetch(headers);
    // The browser sends this while it leaves the page: what it said counts also when it no longer waits for the answer.
    let counted = db.run_to_end(async move {
        let now = DbTime::now();
        let state = ads.state(&id, now).await;
        if state != AdEventState::Unknown {
            ads.count(AdEvent {
                ad_id: &id,
                kind,
                sid: sid.as_deref(),
                ip: &ip,
                givt,
                running: state == AdEventState::Running,
                now,
            });
        }
        Ok::<_, DbError>(())
    });
    if let Err(error) = counted.await {
        tracing::error!(op = "ads.event", %error);
    }
}

/// The first [`MOST_BYTES`] of a body. `None` when the connection ended before that.
async fn start_of(mut body: Body) -> Option<Vec<u8>> {
    let mut start = Vec::new();
    while start.len() < MOST_BYTES {
        let frame = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx));
        let Some(frame) = frame.await else { break };
        if let Ok(data) = frame.ok()?.into_data() {
            let room = MOST_BYTES - start.len();
            start.extend(data.iter().take(room));
        }
    }
    Some(start)
}

/// What the browser says: the event, and the id of its session when that has the right form. `None`: nothing to count.
fn beacon(start: &[u8]) -> Option<(AdEventKind, Option<String>)> {
    let start = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    let text = utf16_truncate(&String::from_utf8_lossy(start), MOST_UNITS);
    let body = json::parse(&text).ok()?;
    let kind = match body.get("t")?.as_str()? {
        "i" => AdEventKind::Impression,
        "c" => AdEventKind::Click,
        _ => return None,
    };
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let sid = body.get("s").and_then(|sid| sid.as_str());
    let sid = sid.filter(|sid| (16..=64).contains(&sid.len()) && sid.bytes().all(known));
    Some((kind, sid.map(str::to_owned)))
}

/// A browser that loads ahead asked for this, not a person.
fn is_prefetch(headers: &HeaderMap) -> bool {
    let names = ["sec-purpose", "purpose", "x-moz", "x-purpose"];
    let mut values = names.iter().flat_map(|name| headers.get_all(*name));
    values.any(|value| {
        let value = value.as_bytes().to_ascii_lowercase();
        let has = |word: &[u8]| value.windows(word.len()).any(|part| part == word);
        has(b"prefetch") || has(b"prerender")
    })
}

#[cfg(test)]
#[path = "id_event_tests.rs"]
mod tests;
