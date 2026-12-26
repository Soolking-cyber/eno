//! `GET /api/geocode/search`: an address somebody typed and sent off, as places on the map. OpenStreetMap's Nominatim.

use std::{sync::Arc, time::Duration};

use axum::{
    Extension,
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use eno_fetch::Bounds;
use eno_guard::{ClientIp, Limit, rate_key_for_ip};
use js_compat::{
    text::{to_lower_case, trim, utf16_len, utf16_truncate},
    url::stringify_query,
    value::{to_number, to_text},
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    AGENT, Backend, Geo,
    memory::Memory,
    names::{one_spaced, replaced},
    outline::{WrongShape, field, given},
    reply::{NO_STORE, Query, cached, in_time, json, refused},
};

pub(crate) const MINE: Limit = Limit {
    bucket: "geocode-search",
    max: 20,
    window_sec: 60,
    strict: true,
};
/// The minute's budget for Nominatim, shared with `/api/reverse-geocode`.
pub(crate) const ALL: Limit = Limit {
    bucket: "geocode-fallback-global",
    max: 50,
    window_sec: 60,
    strict: true,
};
pub(crate) const SECOND: Limit = Limit {
    bucket: "geocode-search-second",
    max: 1,
    window_sec: 1,
    strict: true,
};
const BOUNDS: Bounds = Bounds {
    time: Duration::from_secs(5),
    bytes: 2 << 20,
};
pub(crate) const REMEMBERED: (usize, Duration) = (1000, Duration::from_secs(24 * 3600));
/// Latitude, longitude.
pub(crate) const VIETNAM: ([f64; 2], [f64; 2]) = ([8.0, 23.6], [102.0, 110.0]);
const VIEWBOX: &str = "102,23.6,110,8";

#[derive(Clone, Serialize)]
struct Place {
    label: String,
    lat: f64,
    lng: f64,
}

pub(crate) struct Search<B> {
    geo: Arc<Geo>,
    db: B,
    known: Memory<String, Arc<Vec<Place>>>,
}

impl<B> Search<B> {
    pub(crate) fn new(geo: &Arc<Geo>, db: &B) -> Arc<Self>
    where
        B: Clone,
    {
        Arc::new(Self {
            geo: geo.clone(),
            db: db.clone(),
            known: Memory::new(REMEMBERED.0, Some(REMEMBERED.1)),
        })
    }
}

/// What was typed: white space as one space, at most `most` UTF-16 units.
pub(crate) fn typed(query: &Query, most: usize) -> String {
    let text = one_spaced(query.get("q").unwrap_or_default());
    utf16_truncate(trim(&text), most)
}

fn answer(results: &[Place]) -> Response {
    #[derive(Serialize)]
    struct Body<'a> {
        results: &'a [Place],
    }
    json(StatusCode::OK, cached(NO_STORE), &Body { results })
}

pub(crate) async fn get<B: Backend>(
    State(state): State<Arc<Search<B>>>,
    Extension(ip): Extension<ClientIp>,
    uri: Uri,
) -> Response {
    let query = Query::of(&uri);
    let (text, lang) = (typed(&query, 160), query.lang());
    if utf16_len(&text) < 3 {
        return answer(&[]);
    }
    let key = format!("{lang}:{}", to_lower_case(&text));
    if let Some(places) = state.known.get(&key) {
        return answer(&places);
    }
    let db = state.db.clone();
    let failed = || refused(StatusCode::BAD_GATEWAY, "geocode_failed");
    let work = db.to_end(async move {
        let limited = || refused(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        // The visitor's own limit first, so that one visitor cannot spend everybody's.
        let mine = state.db.check(&MINE, &rate_key_for_ip(&ip.0)).await;
        if !mine.allowed {
            return limited();
        }
        let (all, second) = tokio::join!(
            state.db.check(&ALL, "global"),
            state.db.check(&SECOND, "global")
        );
        if !all.allowed || !second.allowed {
            return limited();
        }
        match ask(&state.geo, &text, lang).await {
            Some(places) => {
                let places = Arc::new(places);
                state.known.put(key, places.clone());
                answer(&places)
            }
            None => failed(),
        }
    });
    in_time(work, failed).await
}

async fn ask(geo: &Geo, text: &str, lang: &str) -> Option<Vec<Place>> {
    let query = stringify_query(&[
        ("format", "jsonv2"),
        ("q", text),
        ("countrycodes", "vn"),
        ("limit", "5"),
        ("accept-language", lang),
        ("viewbox", VIEWBOX),
        ("bounded", "1"),
    ]);
    let url = format!("{}/search?{query}", geo.services.nominatim);
    let failed = |error| tracing::warn!(%error, "address search: OpenStreetMap");
    let reply = geo
        .out
        .get(&url, AGENT, BOUNDS)
        .await
        .map_err(failed)
        .ok()?;
    if !reply.ok() {
        tracing::warn!(status = reply.status(), "address search: OpenStreetMap");
        return None;
    }
    // A body that breaks off or is not JSON counts as "nothing found", as in TypeScript.
    let body = reply.text().await.map_err(failed).unwrap_or_default();
    let body = js_compat::json::parse(&body).unwrap_or_default();
    places(geo, &body).ok()
}

fn places(geo: &Geo, rows: &Value) -> Result<Vec<Place>, WrongShape> {
    let mut out = Vec::new();
    for row in rows.as_array().into_iter().flatten() {
        if row.is_null() {
            return Err(WrongShape);
        }
        let name = given(field(row, "display_name")).map_or(String::new(), |v| to_text(Some(v)));
        let name = replaced(&geo.patterns.country_of_search, &name, "");
        let place = Place {
            label: utf16_truncate(&name, 200),
            lat: to_number(field(row, "lat")),
            lng: to_number(field(row, "lon")),
        };
        if !place.label.is_empty() && within(VIETNAM, place.lat, place.lng) {
            out.push(place);
        }
    }
    Ok(out)
}

/// NaN is nowhere.
pub(crate) fn within(area: ([f64; 2], [f64; 2]), lat: f64, lng: f64) -> bool {
    let (lats, lngs) = area;
    (lats[0]..=lats[1]).contains(&lat) && (lngs[0]..=lngs[1]).contains(&lng)
}
