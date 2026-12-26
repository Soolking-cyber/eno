//! `GET /api/reverse-geocode`: the address of a point. Google if there is a key, while the day's budget lasts; else OpenStreetMap.

use std::{sync::Arc, time::Duration};

use axum::{
    Extension,
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use eno_fetch::Bounds;
use eno_guard::{ClientIp, Limit, rate_key_for_ip};
use indexmap::IndexMap;
use js_compat::{
    number::{from_text, to_fixed},
    text::{to_lower_case, trim},
    url::encode_component,
    value::{join, to_text, truthy},
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    AGENT, Backend, Geo, GoogleKey,
    memory::Memory,
    names::replaced,
    outline::{WrongShape, field},
    reply::{Query, in_time, json, refused},
    search::ALL,
};

pub(crate) const MINE: Limit = Limit {
    bucket: "geocode",
    max: 30,
    window_sec: 60,
    strict: true,
};
/// Google is paid for each question.
pub(crate) const PAID: Limit = Limit {
    bucket: "geocode-google-global",
    max: 3000,
    window_sec: 86_400,
    strict: true,
};
/// The two services are asked one after the other while somebody waits.
const BOUNDS: Bounds = Bounds {
    time: Duration::from_secs(4),
    bytes: 2 << 20,
};
pub(crate) const REMEMBERED: (usize, Duration) = (2000, Duration::from_secs(24 * 3600));

/// `Value`, because a field is handed on as the service sent it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Address {
    address: Value,
    district: Option<String>,
    province: Value,
    ward: Value,
    ward_candidates: Vec<Value>,
}

pub(crate) struct Reverse<B> {
    geo: Arc<Geo>,
    db: B,
    google: Option<GoogleKey>,
    known: Memory<String, Arc<Address>>,
}

impl<B> Reverse<B> {
    pub(crate) fn new(geo: &Arc<Geo>, db: &B, google: Option<GoogleKey>) -> Arc<Self>
    where
        B: Clone,
    {
        Arc::new(Self {
            geo: geo.clone(),
            db: db.clone(),
            google,
            known: Memory::new(REMEMBERED.0, Some(REMEMBERED.1)),
        })
    }
}

pub(crate) async fn get<B: Backend>(
    State(state): State<Arc<Reverse<B>>>,
    Extension(ip): Extension<ClientIp>,
    uri: Uri,
) -> Response {
    let query = Query::of(&uri);
    let number = |name| {
        let text = query.get(name).filter(|text| !text.is_empty())?;
        Some(from_text(text)).filter(|n| !n.is_nan())
    };
    let Some((lat, lng)) = number("lat").zip(number("lng")) else {
        return refused(StatusCode::BAD_REQUEST, "missing_coords");
    };
    let lang = query.lang();
    let db = state.db.clone();
    let work = db.to_end(async move { state.answer(&ip, lat, lng, lang).await });
    in_time(work, failed).await
}

fn failed() -> Response {
    refused(StatusCode::BAD_GATEWAY, "geocode_failed")
}

impl<B: Backend> Reverse<B> {
    async fn answer(&self, ip: &ClientIp, lat: f64, lng: f64, lang: &str) -> Response {
        let limited = || refused(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        let mine = self.db.check(&MINE, &rate_key_for_ip(&ip.0)).await;
        if !mine.allowed {
            return limited();
        }
        // About eleven metres: finer than an address needs, and a nudged pin is answered from memory.
        let (lat, lng) = (to_fixed(lat, 4), to_fixed(lng, 4));
        let place = format!("{lat},{lng},{lang}");
        if let Some(address) = self.known.get(&place) {
            return json(StatusCode::OK, Vec::new(), &*address);
        }
        let mut found = None;
        if let Some(key) = &self.google
            && self.db.check(&PAID, "global").await.allowed
        {
            found = self.google(key, &lat, &lng, lang).await;
        }
        if found.is_none() {
            if !self.db.check(&ALL, "global").await.allowed {
                return limited();
            }
            found = self.nominatim(&lat, &lng, lang).await;
        }
        let Some(address) = found.map(Arc::new) else {
            return failed();
        };
        self.known.put(place, address.clone());
        json(StatusCode::OK, Vec::new(), &*address)
    }

    async fn google(&self, key: &GoogleKey, lat: &str, lng: &str, lang: &str) -> Option<Address> {
        let url = format!(
            "{}/maps/api/geocode/json?latlng={}&language={lang}&key={}",
            self.geo.services.google,
            encode_component(&format!("{lat},{lng}")),
            key.0
        );
        let body = self.ask("Google", &url, None).await?;
        from_google(&self.geo, &body).ok().flatten()
    }

    async fn nominatim(&self, lat: &str, lng: &str, lang: &str) -> Option<Address> {
        let url = format!(
            "{}/reverse?format=jsonv2&lat={}&lon={}&accept-language={lang}&zoom=16",
            self.geo.services.nominatim,
            encode_component(lat),
            encode_component(lng)
        );
        let body = self.ask("OpenStreetMap", &url, AGENT).await?;
        from_nominatim(&self.geo, &body).ok()
    }

    async fn ask(&self, service: &str, url: &str, agent: Option<&'static str>) -> Option<Value> {
        let failed = |error| tracing::warn!(%error, service, "the address of a point");
        let reply = self.geo.out.get(url, agent, BOUNDS).await;
        let reply = reply.map_err(failed).ok()?;
        if !reply.ok() {
            tracing::warn!(status = reply.status(), service, "the address of a point");
            return None;
        }
        let body = reply.text().await.map_err(failed).ok()?;
        js_compat::json::parse(&body).ok()
    }
}

/// `value || fallback`
fn or<'a>(value: Option<&'a Value>, fallback: Option<&'a Value>) -> Option<&'a Value> {
    if truthy(value) { value } else { fallback }
}

/// `value || ''`
fn or_empty(value: Option<&Value>) -> Value {
    let value = value.filter(|value| truthy(Some(value)));
    value.cloned().unwrap_or_else(|| Value::from(""))
}

/// `Array.from(new Set(values.filter(Boolean)))`: two objects are never the same one.
fn unique<'a>(values: impl IntoIterator<Item = Option<&'a Value>>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for value in values.into_iter().flatten().filter(|v| truthy(Some(v))) {
        let same = |known: &Value| match (known, value) {
            (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
            _ => known == value,
        };
        if value.is_array() || value.is_object() || !out.iter().any(same) {
            out.push(value.clone());
        }
    }
    out
}

/// The district chip whose names occur in the address, first one first.
fn district(keys: &IndexMap<String, Vec<String>>, address: &str) -> Option<String> {
    let address = to_lower_case(address);
    let hit = |names: &Vec<String>| names.iter().any(|name| address.contains(name.as_str()));
    let found = keys.iter().find(|(_, names)| hit(names));
    found.map(|(slug, _)| slug.clone())
}

fn from_google(geo: &Geo, body: &Value) -> Result<Option<Address>, WrongShape> {
    if body.is_null() {
        return Err(WrongShape);
    }
    let results = field(body, "results").and_then(Value::as_array);
    let ok = field(body, "status").and_then(Value::as_str) == Some("OK");
    let Some((top, results)) = results
        .filter(|_| ok)
        .and_then(|all| Some((all.first()?, all)))
    else {
        return Ok(None);
    };
    // The first result often leaves out the ward, so the parts of all of them are looked through.
    let mut all = Vec::new();
    for result in results {
        if result.is_null() {
            return Err(WrongShape);
        }
        match field(result, "address_components").filter(|parts| truthy(Some(parts))) {
            Some(Value::Array(parts)) => all.extend(parts),
            Some(other) => all.push(other),
            None => {}
        }
    }
    let of_type = |part: &Value, kind: &str| match field(part, "types") {
        Some(Value::Array(types)) => Ok(types.iter().any(|t| t.as_str() == Some(kind))),
        Some(Value::String(types)) => Ok(types.contains(kind)),
        _ => Err(WrongShape),
    };
    for part in &all {
        of_type(part, "")?;
    }
    let is = |part: &Value, kind: &str| of_type(part, kind) == Ok(true);
    let own = match field(top, "address_components").filter(|parts| truthy(Some(parts))) {
        Some(Value::Array(parts)) => parts.as_slice(),
        Some(_) => return Err(WrongShape),
        None => &[],
    };
    let pick = |kind: &str| field(own.iter().find(|part| is(part, kind))?, "long_name");
    let formatted = to_text(Some(&or_empty(field(top, "formatted_address"))));
    let named = or(
        pick("administrative_area_level_2"),
        pick("administrative_area_level_3"),
    );
    let named = to_text(Some(&or_empty(named)));
    let kinds = [
        "administrative_area_level_3",
        "sublocality_level_1",
        "sublocality_level_2",
        "sublocality",
        "administrative_area_level_2",
        "locality",
        "neighborhood",
    ];
    let candidates = kinds.iter().flat_map(|kind| {
        let parts = all.iter().filter(|part| is(part, kind));
        parts.map(|part| field(part, "long_name"))
    });
    let ward_candidates = unique(candidates);
    let address = replaced(&geo.patterns.country_of_google, &formatted, "");
    Ok(Some(Address {
        address: Value::from(trim(&address)),
        district: district(
            &geo.tables.file.district_keys,
            &format!("{named} {formatted}"),
        ),
        province: or_empty(pick("administrative_area_level_1")),
        ward: or_empty(ward_candidates.first()),
        ward_candidates,
    }))
}

fn from_nominatim(geo: &Geo, body: &Value) -> Result<Address, WrongShape> {
    if body.is_null() {
        return Err(WrongShape);
    }
    let parts = field(body, "address").filter(|parts| truthy(Some(parts)));
    let part = |key: &str| field(parts?, key);
    let first = |keys: &[&str]| keys.iter().fold(None, |found, key| or(found, part(key)));
    let display = field(body, "display_name");
    let all = match parts {
        Some(Value::Object(parts)) => join(parts.values(), " "),
        Some(Value::Array(parts)) => join(parts, " "),
        Some(Value::String(text)) => text.chars().map(String::from).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    };
    let ward_candidates = unique(
        [
            "quarter",
            "suburb",
            "ward",
            "neighbourhood",
            "village",
            "hamlet",
            "city_district",
            "municipality",
        ]
        .map(part),
    );
    let present = |value: &Option<&Value>| truthy(*value);
    let house = [part("house_number"), part("road")];
    let house = Value::from(join(house.into_iter().filter(present).flatten(), " "));
    let lines = [
        Some(&house),
        first(&["quarter", "suburb", "neighbourhood"]),
        first(&["city_district", "district", "county"]),
        first(&["city", "town"]),
    ];
    let written = Value::from(join(lines.into_iter().filter(present).flatten(), ", "));
    let searched = format!("{all} {}", to_text(Some(&or_empty(display))));
    Ok(Address {
        address: or_empty(or(Some(&written), display)),
        district: district(&geo.tables.file.district_keys, &searched),
        province: or_empty(first(&["state", "city", "region"])),
        ward: or_empty(ward_candidates.first()),
        ward_candidates,
    })
}
