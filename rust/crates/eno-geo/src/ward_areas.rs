//! `GET /api/geo/ward-areas`: where the wards of a browse map are, from the stored outlines. Asks nobody: a ward that was never looked
//! up comes back as `cold`, and the page asks `/api/geo/boundary` for it.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use axum::{
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::{trim, utf16_len};
use serde::Serialize;

use crate::{
    Backend, Geo, Unavailable,
    memory::Memory,
    names::{Kind, cache_key, normalize_place},
    outline::Area,
    places::{province_of, ward_of},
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

/// The areas of the wanted wards that have an outline, and those that OpenStreetMap has none of, or one that cannot be drawn.
async fn outlines<'k, B: Backend>(
    db: &B,
    memory: &Memory<String, Area>,
    wanted: &'k IndexMap<String, Wanted<'_>>,
) -> Result<(IndexMap<&'k String, Area>, HashSet<String>), Unavailable> {
    let mut known: IndexMap<&String, Area> = IndexMap::new();
    let mut unread = Vec::new();
    for key in wanted.keys() {
        match memory.get(key) {
            Some(area) => drop(known.insert(key, area)),
            None => unread.push(key.clone()),
        }
    }
    let mut missed = HashSet::new();
    if !unread.is_empty() {
        for row in db.outlines(&unread).await? {
            let area = row.area();
            match (area, wanted.get_key_value(&row.key)) {
                (Some(area), Some((key, _))) => {
                    memory.put(row.key, area);
                    known.insert(key, area);
                }
                _ => drop(missed.insert(row.key)),
            }
        }
    }
    Ok((known, missed))
}

/// `wardAreasFor` for the browse map: where the wards stand that no hand point places. From the stored outlines alone.
pub struct WardCentres<B> {
    db: B,
    known: Memory<String, Area>,
}

impl<B: Backend> WardCentres<B> {
    pub fn new(db: B) -> Self {
        Self {
            db,
            known: Memory::new(4000, None),
        }
    }

    /// The points of `(city, ward)`, under the two names in their folded form with `|` between. A ward without an outline is absent.
    ///
    /// # Errors
    /// The outlines cannot be read; it is logged.
    pub async fn of(
        &self,
        pairs: &[(String, String)],
    ) -> Result<HashMap<String, (f64, f64)>, Unavailable> {
        let mut wanted: IndexMap<String, Wanted<'_>> = IndexMap::new();
        for (city, ward) in pairs {
            let Some(province) = province_of(city).filter(|_| !ward.is_empty()) else {
                continue;
            };
            if let Some(name) = ward_of(ward, province) {
                want(&mut wanted, (city, ward), name, province);
            }
        }
        let (known, _) = outlines(&self.db, &self.known, &wanted).await?;
        let points = known.iter().flat_map(|(key, area)| {
            let asked = wanted.get(*key).into_iter().flat_map(|ward| &ward.asked);
            asked.map(|asked| (asked.clone(), (area.lat, area.lng)))
        });
        Ok(points.collect())
    }
}

/// `asked` are the city and the ward as they were written.
fn want<'a>(
    wanted: &mut IndexMap<String, Wanted<'a>>,
    asked: (&str, &str),
    name: &'a str,
    province: &'a str,
) {
    let asked = format!("{}|{}", normalize_place(asked.0), normalize_place(asked.1));
    let new = || Wanted {
        asked: IndexSet::new(),
        name,
        province,
    };
    let key = cache_key(Kind::Ward, name, province);
    wanted.entry(key).or_insert_with(new).asked.insert(asked);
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
        want(&mut wanted, (city, ward), name, province);
    }

    let Ok((known, missed)) = outlines(&state.db, &state.known, &wanted).await else {
        return json(StatusCode::OK, cached(NO_STORE), &Body::default());
    };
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
