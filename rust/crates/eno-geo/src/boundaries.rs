//! `GET /api/geo/boundaries`: every curated district's outline that is stored. Asks nobody.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, Uri},
    response::Response,
};
use js_compat::text::{trim, utf16_len};
use serde_json::json;

use crate::{
    Backend, Geo, Stored,
    names::{Kind, cache_key},
    reply::{NO_STORE, Query, cached, json, text},
    tables::District,
};

pub(crate) async fn get<B: Backend>(State((geo, db)): State<(Arc<Geo>, B)>, uri: Uri) -> Response {
    let query = Query::of(&uri);
    let asked = trim(query.get("province").unwrap_or_default());
    let province = geo.tables.province(asked);
    let Some(province) = province.filter(|_| utf16_len(asked) <= 80) else {
        return json(
            StatusCode::BAD_REQUEST,
            Vec::new(),
            &json!({ "boundaries": [] }),
        );
    };
    let districts = &geo.tables.file.districts;
    let key = |name: &str| cache_key(Kind::District, name, province);
    let keys: Vec<String> = districts.iter().map(|d| key(&d.1)).collect();
    let Ok(rows) = db.outlines(&keys).await else {
        return json(
            StatusCode::OK,
            cached(NO_STORE),
            &json!({ "boundaries": [] }),
        );
    };
    // Looked up at all: a district known to have no outline is as settled as one that has.
    let complete = keys
        .iter()
        .all(|key| rows.iter().any(|row| row.key == *key));
    let found: HashMap<&str, &Stored> = rows
        .iter()
        .filter(|row| row.found)
        .map(|row| (row.key.as_str(), row))
        .collect();
    let mut boundaries = Vec::new();
    for (District(slug, name, name_en), key) in districts.iter().zip(&keys) {
        if let Some(row) = found.get(key.as_str()) {
            let words = [slug, name, name_en].map(js_compat::json::stringify);
            let [Ok(slug), Ok(name), Ok(name_en)] = words else {
                continue;
            };
            boundaries.push(format!(
                "{{\"slug\":{slug},\"name\":{name},\"nameEn\":{name_en},\"geojson\":{}}}",
                row.json()
            ));
        }
    }
    let (cache, settled) = if complete {
        let day = "public, max-age=600, s-maxage=86400, stale-while-revalidate=604800";
        (day, "1")
    } else {
        ("public, max-age=60, s-maxage=300", "0")
    };
    let count = HeaderValue::from(boundaries.len());
    let body = format!(
        "{{\"boundaries\":[{}],\"complete\":{complete}}}",
        boundaries.join(",")
    );
    let mut response = text(StatusCode::OK, cached(cache), body);
    let headers = response.headers_mut();
    headers.insert(HeaderName::from_static("x-boundary-count"), count);
    let settled = HeaderValue::from_static(settled);
    headers.insert(HeaderName::from_static("x-boundary-complete"), settled);
    response
}
