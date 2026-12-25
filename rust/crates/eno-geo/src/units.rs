//! `GET /api/geo`: the provinces, or one province's wards. Nothing is read or asked for.

use std::{collections::HashMap, sync::Arc};

use axum::{
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::Response,
};
use serde::Serialize;

use crate::{
    Geo,
    reply::{Query, cached, text},
};

pub(crate) const CACHE: &str =
    "public, max-age=3600, s-maxage=86400, stale-while-revalidate=604800";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Unit<'a> {
    code: &'a str,
    name: &'a str,
    name_en: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_en: Option<&'a str>,
}

/// Every answer there is, written once.
pub(crate) struct Units {
    provinces: Bytes,
    /// By province code: as stored, and grouped.
    wards: HashMap<String, [Bytes; 2]>,
}

impl Units {
    pub(crate) fn new(geo: &Geo) -> Result<Arc<Self>, String> {
        let written = |key: &str, units: Vec<Unit<'_>>| {
            let units = js_compat::json::stringify(&units).map_err(|error| error.to_string())?;
            Ok::<_, String>(Bytes::from(format!("{{\"{key}\":{units}}}")))
        };
        let provinces = geo.tables.provinces().map(|p| Unit {
            code: &p.code,
            name: &p.name,
            name_en: &p.name_en,
            group: None,
            group_en: None,
        });
        let mut wards = HashMap::new();
        for province in geo.tables.provinces() {
            let answer = |grouped| {
                let units = geo.tables.wards_of(province, grouped).into_iter();
                let units = units.map(|w| Unit {
                    code: &w.ward.0,
                    name: &w.ward.1,
                    name_en: &w.ward.2,
                    group: w.group.map(|g| g.0),
                    group_en: w.group.map(|g| g.1),
                });
                written("wards", units.collect())
            };
            wards.insert(province.code.clone(), [answer(false)?, answer(true)?]);
        }
        Ok(Arc::new(Self {
            provinces: written("provinces", provinces.collect())?,
            wards,
        }))
    }
}

pub(crate) async fn get(State(units): State<Arc<Units>>, uri: Uri) -> Response {
    let query = Query::of(&uri);
    let body = if query.get("type") == Some("wards") {
        let province = query.get("province").and_then(|code| units.wards.get(code));
        let grouped = usize::from(query.get("grouped") == Some("1"));
        province.map_or(Bytes::from_static(b"{\"wards\":[]}"), |both| {
            both[grouped].clone()
        })
    } else {
        units.provinces.clone()
    };
    text(StatusCode::OK, cached(CACHE), body)
}
