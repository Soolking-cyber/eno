//! `GET /api/geo/boundary`: the outline of one ward or district, stored for ever once OpenStreetMap has given it.
//!
//! Only an area that exists is looked up, a failure is never stored nor cached, and at most 50 look-ups a minute start on this server.
//! A look-up is one to six questions, 1.1 seconds apart, and is counted once, as in TypeScript.
//!
//! That can take longer than a visitor is kept waiting. The look-up then goes on alone, and whoever asks for the same area meanwhile waits
//! for it instead of starting another.

use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axum::{
    Extension,
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, Uri},
    response::Response,
};
use eno_fetch::Bounds;
use eno_guard::{ClientIp, Limit, rate_key_for_ip};
use js_compat::{
    text::{trim, utf16_len},
    url::stringify_query,
};
use serde_json::json;
use tokio::sync::watch;

use crate::{
    AGENT, Backend, Geo,
    names::{Kind, cache_key},
    outline::{count_points, pick, simplify},
    reply::{NO_STORE, Query, cached, in_time, json, text},
    units::CACHE,
};

/// Per visitor. Many phones share one address with their provider.
pub(crate) const MINE: Limit = Limit {
    bucket: "geo-boundary",
    max: 60,
    window_sec: 60,
    strict: true,
};
/// Counts look-ups: one for each area that is not stored, however many questions it takes.
pub(crate) const ALL: Limit = Limit {
    bucket: "geo-boundary-global",
    max: 50,
    window_sec: 60,
    strict: true,
};
/// Per question; an area has up to six. Ten outlines at full detail are a few megabytes at most.
const BOUNDS: Bounds = Bounds {
    time: Duration::from_secs(6),
    bytes: 16 << 20,
};
const BETWEEN_QUESTIONS: Duration = Duration::from_millis(1100);

const SOURCE: HeaderName = HeaderName::from_static("x-boundary-source");
const BROKEN: HeaderValue = HeaderValue::from_static("upstream-error");
const LIMITED: HeaderValue = HeaderValue::from_static("rate-limited");
const RUNNING: HeaderValue = HeaderValue::from_static("still-running");

/// The outline as JSON, or none for a miss, and where it is from; or why there is no answer.
type Found = Result<(Option<String>, &'static str), HeaderValue>;

pub(crate) struct Boundary<B> {
    geo: Arc<Geo>,
    db: B,
    /// One look-up for each area.
    running: Mutex<HashMap<String, watch::Receiver<Option<Found>>>>,
}

/// The one look-up for `key`. Whatever ends it, the next visitor can start another.
struct LookUp<B> {
    state: Arc<Boundary<B>>,
    key: String,
    found: watch::Sender<Option<Found>>,
}

impl<B> Drop for LookUp<B> {
    fn drop(&mut self) {
        self.state.running().remove(&self.key);
    }
}

impl<B> Boundary<B> {
    pub(crate) fn new(geo: &Arc<Geo>, db: &B) -> Arc<Self>
    where
        B: Clone,
    {
        Arc::new(Self {
            geo: geo.clone(),
            db: db.clone(),
            running: Mutex::default(),
        })
    }

    fn running(&self) -> MutexGuard<'_, HashMap<String, watch::Receiver<Option<Found>>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The result of the look-up for `key`, and the look-up itself if there was none.
    fn join(self: &Arc<Self>, key: &str) -> (watch::Receiver<Option<Found>>, Option<LookUp<B>>) {
        match self.running().entry(key.to_owned()) {
            Entry::Occupied(running) => (running.get().clone(), None),
            Entry::Vacant(free) => {
                let (found, result) = watch::channel(None);
                free.insert(result.clone());
                let look_up = LookUp {
                    state: self.clone(),
                    key: key.to_owned(),
                    found,
                };
                (result, Some(look_up))
            }
        }
    }
}

pub(crate) async fn get<B: Backend>(
    State(state): State<Arc<Boundary<B>>>,
    Extension(ip): Extension<ClientIp>,
    uri: Uri,
) -> Response {
    let query = Query::of(&uri);
    let name = trim(query.get("name").unwrap_or_default());
    let province = trim(query.get("province").unwrap_or_default());
    let kind = match query.get("kind") {
        Some("ward") => Some(Kind::Ward),
        Some("district") => Some(Kind::District),
        _ => None,
    };
    let geo = &state.geo;
    let known = |kind: &Kind| {
        utf16_len(name) <= 80
            && utf16_len(province) <= 80
            && match kind {
                Kind::Ward => geo.tables.ward(name, province).is_some(),
                Kind::District => geo.tables.is_district(name, province),
            }
    };
    let Some(kind) = kind.filter(known) else {
        let body = json!({ "boundary": null, "reason": "bad-request" });
        return json(StatusCode::BAD_REQUEST, Vec::new(), &body);
    };
    let key = cache_key(kind, name, province);
    let candidates = match kind {
        Kind::District => geo.patterns.district_candidates(name, province),
        Kind::Ward => vec![(format!("{name}, {province}"), name.to_owned())],
    };
    let area = Area {
        kind,
        key,
        province: province.to_owned(),
        candidates,
    };
    in_time(state.answer(ip, area), || failed(RUNNING)).await
}

struct Area {
    kind: Kind,
    key: String,
    province: String,
    candidates: Vec<(String, String)>,
}

impl<B: Backend> Boundary<B> {
    async fn answer(self: Arc<Self>, ip: ClientIp, area: Area) -> Response {
        if let Some((outline, source)) = self.stored(&area.key).await {
            return answer(outline.as_deref(), source);
        }
        let db = self.db.clone();
        db.to_end(async move {
            let mine = self.db.check(&MINE, &rate_key_for_ip(&ip.0)).await;
            if !mine.allowed {
                return failed(LIMITED);
            }
            let (mut result, look_up) = self.join(&area.key);
            if let Some(look_up) = look_up {
                let found = self.look_up(&area).await;
                look_up.found.send_replace(Some(found));
            }
            let found = match result.wait_for(Option::is_some).await {
                Ok(found) => found.clone().unwrap_or(Err(BROKEN)),
                Err(_) => Err(BROKEN),
            };
            match found {
                Ok((outline, source)) => answer(outline.as_deref(), source),
                Err(why) => failed(why),
            }
        })
        .await
    }

    async fn stored(&self, key: &str) -> Option<(Option<String>, &'static str)> {
        let hit = self.db.outline(key).await.ok()??;
        Some((hit.found.then(|| hit.json()), "cache"))
    }

    async fn look_up(&self, area: &Area) -> Found {
        // Another one may have ended after this visitor looked.
        if let Some(stored) = self.stored(&area.key).await {
            return Ok(stored);
        }
        if !self.db.check(&ALL, "global").await.allowed {
            return Err(LIMITED);
        }
        let outline = ask(&self.geo, area).await?;
        // Not to remember is survivable; the reason is in the log.
        let _ = self.db.keep(&area.key, outline.clone()).await;
        Ok((outline, "origin"))
    }
}

/// The first name OpenStreetMap knows the area by ends the search. Anything but a complete answer ends it too, as a failure: a miss is
/// only what was looked up and not there. The outline as JSON.
async fn ask(geo: &Geo, area: &Area) -> Result<Option<String>, HeaderValue> {
    let Area {
        kind,
        key,
        province,
        candidates,
    } = area;
    for (i, (question, expected)) in candidates.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(BETWEEN_QUESTIONS).await;
        }
        let query = stringify_query(&[
            ("q", question.as_str()),
            ("format", "jsonv2"),
            ("polygon_geojson", "1"),
            ("limit", "10"),
            ("countrycodes", "vn"),
            ("extratags", "1"),
        ]);
        let url = format!("{}/search?{query}", geo.services.nominatim);
        let reply = geo.out.get(&url, AGENT, BOUNDS).await.map_err(|error| {
            tracing::warn!(%error, key, "outline: OpenStreetMap");
            BROKEN
        })?;
        if !reply.ok() {
            let status = format!("upstream-{}", reply.status());
            return Err(HeaderValue::try_from(status).unwrap_or(BROKEN));
        }
        let body = reply.text().await.map_err(|error| {
            tracing::warn!(%error, key, "outline: OpenStreetMap");
            BROKEN
        })?;
        let results = js_compat::json::parse(&body).map_err(|_| BROKEN)?;
        let picked =
            pick(&geo.patterns, &results, *kind, expected, province).map_err(|_| BROKEN)?;
        let Some(full) = picked else { continue };
        if let Some(outline) = simplify(full).map_err(|_| BROKEN)? {
            let (before, after) = (count_points(full), count_points(&outline));
            tracing::info!(key, question, before, after, "outline found");
            return js_compat::json::stringify(&outline)
                .map(Some)
                .map_err(|_| BROKEN);
        }
    }
    Ok(None)
}

fn failed(source: HeaderValue) -> Response {
    let body = json!({ "boundary": null, "transient": true });
    let status = StatusCode::SERVICE_UNAVAILABLE;
    let mut response = json(status, cached(NO_STORE), &body);
    response.headers_mut().insert(SOURCE, source);
    response
}

fn answer(outline: Option<&str>, source: &'static str) -> Response {
    let body = format!("{{\"boundary\":{}}}", outline.unwrap_or("null"));
    let mut response = text(StatusCode::OK, cached(CACHE), body);
    let source = HeaderValue::from_static(source);
    response.headers_mut().insert(SOURCE, source);
    response
}
