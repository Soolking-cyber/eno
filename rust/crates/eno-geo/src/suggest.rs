//! `GET /api/geocode/suggest`: places while somebody types, from the `eno-photon` container on our own network.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::{
    Extension,
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use eno_fetch::Bounds;
use eno_guard::{ClientIp, Limit, rate_key_for_ip};
use js_compat::{
    number::{from_text, to_fixed},
    text::{to_lower_case, trim, utf16_len, utf16_truncate},
    url::stringify_query,
    value::to_number,
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    Backend, Geo,
    memory::Memory,
    names::{Patterns, bare, one_spaced, replaced},
    outline::{WrongShape, field},
    reply::{NO_STORE, Query, cached, in_time, json, refused},
    search::{typed, within},
};

/// Not strict: a broken limiter must not stop somebody typing, and the service is our own.
pub(crate) const MINE: Limit = Limit {
    bucket: "geocode-suggest",
    max: 300,
    window_sec: 60,
    strict: false,
};
pub(crate) const BOUNDS: Bounds = Bounds {
    time: Duration::from_secs(2),
    bytes: 2 << 20,
};
pub(crate) const REMEMBERED: (usize, Duration) = (2000, Duration::from_secs(24 * 3600));
/// After two failures in a row nobody is made to wait for a dead service at every letter.
pub(crate) const PAUSE: Duration = Duration::from_secs(30);
/// With the islands. Latitude, longitude.
pub(crate) const VIETNAM: ([f64; 2], [f64; 2]) = ([6.0, 23.6], [102.0, 117.5]);
const BBOX: &str = "102,6,117.5,23.6";
/// The middle of Ho Chi Minh City, for a visitor without a pin.
const CENTRE: (f64, f64) = (10.7769, 106.7009);

#[derive(Clone, Serialize)]
struct Place {
    title: String,
    detail: String,
    lat: f64,
    lng: f64,
}

#[derive(Default)]
struct Health {
    failures: u8,
    down_until: Option<Instant>,
}

pub(crate) struct Suggest<B> {
    geo: Arc<Geo>,
    db: B,
    known: Memory<String, Arc<Vec<Place>>>,
    health: Mutex<Health>,
}

impl<B> Suggest<B> {
    pub(crate) fn new(geo: &Arc<Geo>, db: &B) -> Arc<Self>
    where
        B: Clone,
    {
        Arc::new(Self {
            geo: geo.clone(),
            db: db.clone(),
            known: Memory::new(REMEMBERED.0, Some(REMEMBERED.1)),
            health: Mutex::default(),
        })
    }

    fn is_down(&self) -> bool {
        let health = self.health.lock().unwrap_or_else(PoisonError::into_inner);
        health
            .down_until
            .is_some_and(|until| Instant::now() < until)
    }

    fn answered(&self, well: bool) {
        let mut health = self.health.lock().unwrap_or_else(PoisonError::into_inner);
        health.failures = if well { 0 } else { health.failures + 1 };
        if health.failures >= 2 {
            *health = Health {
                failures: 0,
                down_until: Some(Instant::now() + PAUSE),
            };
        }
    }
}

/// `available: false` is "this service is not there", and not "no such place".
fn answer(results: &[Place], available: bool) -> Response {
    #[derive(Serialize)]
    struct Body<'a> {
        results: &'a [Place],
        available: bool,
    }
    let body = Body { results, available };
    json(StatusCode::OK, cached(NO_STORE), &body)
}

pub(crate) async fn get<B: Backend>(
    State(state): State<Arc<Suggest<B>>>,
    Extension(ip): Extension<ClientIp>,
    uri: Uri,
) -> Response {
    let query = Query::of(&uri);
    let (text, lang) = (typed(&query, 120), query.lang());
    let near = query.get("lat").zip(query.get("lng"));
    let near = near
        .map(|(lat, lng)| (from_text(lat), from_text(lng)))
        .filter(|(lat, lng)| lat.abs() <= 90.0 && lng.abs() <= 180.0);
    if utf16_len(&text) < 3 {
        return answer(&[], true);
    }
    // About a kilometre, so that a nudged pin is answered from memory.
    let around = near.map_or("-".to_owned(), |(lat, lng)| {
        format!("{},{}", to_fixed(lat, 2), to_fixed(lng, 2))
    });
    let key = format!("{lang}:{around}:{}", to_lower_case(&text));
    if let Some(places) = state.known.get(&key) {
        return answer(&places, true);
    }
    if state.is_down() {
        return answer(&[], false);
    }
    let db = state.db.clone();
    let work = db.to_end(async move {
        let mine = state.db.check(&MINE, &rate_key_for_ip(&ip.0)).await;
        if !mine.allowed {
            return refused(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        }
        let places = ask(&state.geo, &text, lang, near.unwrap_or(CENTRE)).await;
        state.answered(places.is_some());
        let Some(places) = places else {
            return answer(&[], false);
        };
        let places = Arc::new(places);
        // An empty answer may be a server that is still warming up.
        if !places.is_empty() {
            state.known.put(key, places.clone());
        }
        answer(&places, true)
    });
    in_time(work, || answer(&[], false)).await
}

async fn ask(geo: &Geo, text: &str, lang: &str, (lat, lng): (f64, f64)) -> Option<Vec<Place>> {
    let (lat, lng) = (to_fixed(lat, 4), to_fixed(lng, 4));
    let mut query = vec![("q", text), ("limit", "8"), ("bbox", BBOX)];
    if lang == "en" {
        query.push(("lang", "en"));
    }
    query.extend([
        ("lat", lat.as_str()),
        ("lon", lng.as_str()),
        ("zoom", "12"),
        ("location_bias_scale", "0.3"),
        ("osm_tag", "!highway:bus_stop"),
        ("osm_tag", "!public_transport"),
    ]);
    let url = format!("{}/api?{}", geo.services.photon, stringify_query(&query));
    let failed = |error| tracing::warn!(%error, "suggestions: photon");
    let reply = geo
        .inside
        .get(&url, None, BOUNDS)
        .await
        .map_err(failed)
        .ok()?;
    // A question it refuses is answered; any other status is a server that is not well.
    if reply.status() == 400 {
        return Some(Vec::new());
    }
    if !reply.ok() {
        tracing::warn!(status = reply.status(), "suggestions: photon");
        return None;
    }
    let body = reply.text().await.map_err(failed).ok()?;
    let body = js_compat::json::parse(&body).ok()?;
    places(&geo.patterns, &body).ok()
}

/// In the order given, each once: a shop is often two objects a few metres apart.
fn places(patterns: &Patterns, body: &Value) -> Result<Vec<Place>, WrongShape> {
    let mut out: Vec<(String, Place)> = Vec::new();
    let features = field(body, "features").and_then(Value::as_array);
    for feature in features.into_iter().flatten() {
        if feature.is_null() {
            return Err(WrongShape);
        }
        let Some(place) = place(patterns, feature) else {
            continue;
        };
        let key = bare(&format!("{}|{}", place.title, place.detail));
        let twin = |(known, other): &(String, Place)| {
            *known == key
                && (other.lat - place.lat).abs() < 0.0005
                && (other.lng - place.lng).abs() < 0.0005
        };
        if !out.iter().any(twin) {
            out.push((key, place));
        }
    }
    Ok(out.into_iter().map(|(_, place)| place).collect())
}

/// The name, or the house number and street; then street, ward, city and province, each once.
fn place(patterns: &Patterns, feature: &Value) -> Option<Place> {
    let at = field(feature, "geometry").and_then(|geometry| field(geometry, "coordinates"));
    let at = at.and_then(Value::as_array);
    let coordinate = |i: usize| to_number(at.and_then(|at| at.get(i)));
    let (lng, lat) = (coordinate(0), coordinate(1));
    if !within(VIETNAM, lat, lng) {
        return None;
    }
    let properties = field(feature, "properties");
    let property = |key: &str| {
        let text = properties.and_then(|p| field(p, key)?.as_str());
        trim(&one_spaced(text.unwrap_or_default())).to_owned()
    };
    let street = [property("housenumber"), property("street")];
    let street = street.iter().filter(|s| !s.is_empty()).cloned();
    let street = street.collect::<Vec<_>>().join(" ");
    let [name, ward, city, county, state] =
        ["name", "district", "city", "county", "state"].map(property);
    let title = [&name, &street, &ward, &city, &state]
        .into_iter()
        .find(|text| !text.is_empty())?;

    let mut seen = HashSet::from([bare(title)]);
    // Only a result that is a place itself counts as its own city, whatever the language; a shop called "Huế City" does not.
    let kind = property_text(properties, "osm_key");
    let is_place = matches!(kind, Some("place" | "boundary"));
    let own = city_key(patterns, title);
    let mut cities = HashSet::new();
    if is_place
        && [&city, &county, &state]
            .iter()
            .any(|text| !text.is_empty() && city_key(patterns, text) == own)
    {
        cities.insert(own);
    }
    let street = if name.is_empty() { "" } else { &street };
    let mut detail = Vec::new();
    for (part, is_city) in [
        (street, false),
        (&ward, false),
        (&city, true),
        (&county, true),
        (&state, true),
    ] {
        if part.is_empty()
            || seen.contains(&bare(part))
            || (is_city && cities.contains(&city_key(patterns, part)))
        {
            continue;
        }
        seen.insert(bare(part));
        if is_city {
            cities.insert(city_key(patterns, part));
        }
        detail.push(part);
    }
    Some(Place {
        title: utf16_truncate(title, 120),
        detail: utf16_truncate(&detail.join(", "), 200),
        lat,
        lng,
    })
}

fn property_text<'a>(properties: Option<&'a Value>, key: &str) -> Option<&'a str> {
    field(properties?, key)?.as_str()
}

/// One key for "Ho Chi Minh City", "Thành phố Hồ Chí Minh" and "TP. Hồ Chí Minh".
fn city_key(patterns: &Patterns, name: &str) -> String {
    let name = replaced(&patterns.city_before, &bare(name), "");
    let name = replaced(&patterns.city_after, &name, "");
    one_spaced(&name).replace(' ', "")
}
