//! `GET /api/geo/ward-areas`: where the wards of a browse map are, from the stored outlines. Asks nobody: a ward that was never looked
//! up comes back as `cold`, and the page asks `/api/geo/boundary` for it.

use std::{collections::HashSet, sync::Arc};

use axum::{
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::{trim, utf16_len};
use serde::Serialize;

use crate::{
    Backend, Geo,
    memory::Memory,
    names::{Kind, cache_key, normalize_place},
    outline::Area,
    reply::{NO_STORE, Query, cached, json},
};

pub(crate) const MAX_PAIRS: usize = 40;

pub(crate) struct Areas<B> {
    geo: Arc<Geo>,
    db: B,
    /// An outline does not change, so its circle is worked out once. A miss is read again each time.
    known: Memory<String, Area>,
}

impl<B> Areas<B> {
    pub(crate) fn new(geo: &Arc<Geo>, db: &B) -> Arc<Self>
    where
        B: Clone,
    {
        Arc::new(Self {
            geo: geo.clone(),
            db: db.clone(),
            known: Memory::new(4000, None),
        })
    }
}

/// One ward, under every pair of names it was asked by.
struct Wanted<'a> {
    asked: IndexSet<String>,
    name: &'a str,
    province: &'a str,
}

#[derive(Serialize)]
struct Cold<'a> {
    keys: IndexSet<String>,
    name: &'a str,
    province: &'a str,
}

#[derive(Default, Serialize)]
struct Body<'a> {
    areas: IndexMap<String, Area>,
    cold: Vec<Cold<'a>>,
}

pub(crate) async fn get<B: Backend>(State(state): State<Arc<Areas<B>>>, uri: Uri) -> Response {
    let query = Query::of(&uri);
    let mut wanted: IndexMap<String, Wanted<'_>> = IndexMap::new();
    for pair in query.all("w").take(MAX_PAIRS) {
        let Some((city, ward)) = pair.split_once('|') else {
            continue;
        };
        if city.is_empty() || utf16_len(pair) > 160 {
            continue;
        }
        let (city, ward) = (trim(city), trim(ward));
        let tables = &state.geo.tables;
        let Some(province) = tables.province_of(city) else {
            continue;
        };
        let Some(name) = tables.ward(ward, province) else {
            continue;
        };
        let asked = format!("{}|{}", normalize_place(city), normalize_place(ward));
        let key = cache_key(Kind::Ward, name, province);
        let new = || Wanted {
            asked: IndexSet::new(),
            name,
            province,
        };
        wanted.entry(key).or_insert_with(new).asked.insert(asked);
    }

    let mut known: IndexMap<&String, Area> = IndexMap::new();
    let mut unread = Vec::new();
    for key in wanted.keys() {
        match state.known.get(key) {
            Some(area) => drop(known.insert(key, area)),
            None => unread.push(key.clone()),
        }
    }
    // Looked up, and OpenStreetMap has no outline or one that cannot be drawn: the page keeps the city's centre.
    let mut missed = HashSet::new();
    if !unread.is_empty() {
        let Ok(rows) = state.db.outlines(&unread).await else {
            return json(StatusCode::OK, cached(NO_STORE), &Body::default());
        };
        for row in rows {
            let area = row.area();
            match (area, wanted.get_key_value(&row.key)) {
                (Some(area), Some((key, _))) => {
                    state.known.put(row.key, area);
                    known.insert(key, area);
                }
                _ => drop(missed.insert(row.key)),
            }
        }
    }
    let mut body = Body::default();
    for (key, ward) in &wanted {
        if let Some(area) = known.get(key) {
            let asked = ward.asked.iter().map(|asked| (asked.clone(), *area));
            body.areas.extend(asked);
        } else if !missed.contains(key) {
            body.cold.push(Cold {
                keys: ward.asked.clone(),
                name: ward.name,
                province: ward.province,
            });
        }
    }
    // A cold ward is warm within minutes of the page asking for it.
    let cache = if body.cold.is_empty() {
        "public, max-age=3600, s-maxage=3600, stale-while-revalidate=86400"
    } else {
        "public, max-age=60, s-maxage=300"
    };
    json(StatusCode::OK, cached(cache), &body)
}
