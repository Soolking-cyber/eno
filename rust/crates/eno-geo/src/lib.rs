//! The pilot: `/api/geo`, its outlines, the address searches and the exchange rates, byte for byte as the Next routes answer.
//!
//! Each route is on its own: nothing one of them remembers or asks for is shared, so that each can be sent back to Next alone.

mod boundaries;
mod boundary;
mod fx;
mod memory;
mod names;
mod outline;
#[cfg(test)]
mod parity;
mod places;
mod reply;
mod reverse;
mod search;
mod store;
mod stored;
mod suggest;
mod tables;
mod units;
mod ward_areas;

use std::sync::Arc;

use axum::Router;
use eno_fetch::{Fetch, HangUp};
use eno_guard::only_get;

pub use names::normalize_place;
pub use outline::Area;
pub use places::{is_known_province, province_of, ward_of};
pub use store::{Backend, Unavailable};
pub use stored::Stored;
pub use ward_areas::WardCentres;

use crate::{names::Patterns, tables::Tables};

/// The name the TypeScript code gives itself where it names an agent; OpenStreetMap's policy asks for a real one.
const AGENT: Option<&str> = Some("eno.vn Marketplace/1.0 (https://eno.vn)");

/// Where each outside service is, without a slash at the end.
#[derive(Clone, Debug)]
pub struct Services {
    pub fx: String,
    pub nominatim: String,
    pub google: String,
    /// The `eno-photon` container.
    pub photon: String,
    /// All of them are one fake on this machine.
    fake: bool,
}

impl Services {
    /// `PHOTON_URL`, as the TypeScript app reads it, else the container's name.
    #[must_use]
    pub fn real(photon: Option<&str>) -> Self {
        let photon = photon.filter(|url| !url.is_empty());
        Self {
            fx: "https://open.er-api.com".to_owned(),
            nominatim: "https://nominatim.openstreetmap.org".to_owned(),
            google: "https://maps.googleapis.com".to_owned(),
            photon: photon
                .unwrap_or("http://eno-photon:2322")
                .trim_end_matches('/')
                .to_owned(),
            fake: false,
        }
    }

    /// `scripts/contract/lib/upstream.ts` at `http://127.0.0.1:<port>`; nowhere else, so that a wrong setting cannot send visitors'
    /// searches to a stranger.
    pub fn fake(base: &str) -> Result<Self, String> {
        let port = base.strip_prefix("http://127.0.0.1:");
        if port.and_then(|port| port.parse::<u16>().ok()).is_none() {
            return Err("the fake services must be at http://127.0.0.1:<port>".to_owned());
        }
        Ok(Self {
            fx: format!("{base}/fx"),
            nominatim: format!("{base}/nominatim"),
            google: format!("{base}/google"),
            photon: format!("{base}/photon"),
            fake: true,
        })
    }
}

/// The value of `GOOGLE_MAPS_API_KEY`. Without one the app asks OpenStreetMap only.
#[derive(Clone)]
pub struct GoogleKey(String);

impl GoogleKey {
    /// None if there is no text in it, as TypeScript reads it.
    #[must_use]
    pub fn new(key: String) -> Option<Self> {
        (!key.is_empty()).then_some(Self(key))
    }
}

/// What every route may use, whether it needs a database or not.
pub struct Geo {
    tables: Tables,
    patterns: Patterns,
    services: Services,
    /// For the internet; to the fake while testing.
    out: Fetch,
    /// For photon, our own container.
    inside: Fetch,
}

impl Geo {
    pub fn new(services: Services) -> Result<Arc<Self>, String> {
        // Before `services` moves into the value.
        let photon = services.photon.clone();
        Ok(Arc::new(Self {
            tables: Tables::new()?,
            patterns: Patterns::new()?,
            out: if services.fake {
                Fetch::inside(HangUp::Fails, &[&services.fx])?
            } else {
                Fetch::public()?
            },
            services,
            inside: Fetch::inside(HangUp::AsksAgain, &[&photon])?,
        }))
    }
}

/// `/api/geo` and `/api/fx`: no database, no limit.
pub fn open_routes(geo: &Arc<Geo>) -> Result<Router, String> {
    Ok(Router::new()
        .route(
            "/api/geo",
            only_get(units::get).with_state(units::Units::new(geo)?),
        )
        .route("/api/fx", only_get(fx::get).with_state(fx::Fx::new(geo))))
}

/// The routes that count or store.
pub fn counted_routes<B: Backend>(geo: &Arc<Geo>, db: &B, google: Option<GoogleKey>) -> Router {
    Router::new()
        .route(
            "/api/geo/boundary",
            only_get(boundary::get).with_state(boundary::Boundary::new(geo, db)),
        )
        .route(
            "/api/geo/boundaries",
            only_get(boundaries::get).with_state((geo.clone(), db.clone())),
        )
        .route(
            "/api/geo/ward-areas",
            only_get(ward_areas::get).with_state(ward_areas::Areas::new(geo, db)),
        )
        .route(
            "/api/geocode/search",
            only_get(search::get).with_state(search::Search::new(geo, db)),
        )
        .route(
            "/api/geocode/suggest",
            only_get(suggest::get).with_state(suggest::Suggest::new(geo, db)),
        )
        .route(
            "/api/reverse-geocode",
            only_get(reverse::get).with_state(reverse::Reverse::new(geo, db, google)),
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Duration;

    use eno_guard::Limit;
    use serde_json::{Value, json};

    use crate::{boundary, reverse, search, store, suggest, tables, units, ward_areas};

    #[test]
    fn the_numbers_are_those_of_the_typescript_code() {
        let area = |(lats, lngs): ([f64; 2], [f64; 2])| json!({ "minLat": lats[0], "maxLat": lats[1], "minLng": lngs[0], "maxLng": lngs[1] });
        let ms = |time: Duration| u64::try_from(time.as_millis()).unwrap();
        let ours = json!({
            "geoCacheControl": units::CACHE,
            "boundaryMissDays": store::MISS_DAYS,
            "wardAreasMaxPairs": ward_areas::MAX_PAIRS,
            "searchBox": area(search::VIETNAM),
            "searchCacheMs": ms(search::REMEMBERED.1),
            "searchCacheMax": search::REMEMBERED.0,
            "suggestBox": area(suggest::VIETNAM),
            "suggestTimeoutMs": ms(suggest::BOUNDS.time),
            "suggestDownMs": ms(suggest::PAUSE),
            "suggestCacheMs": ms(suggest::REMEMBERED.1),
            "suggestCacheMax": suggest::REMEMBERED.0,
            "reverseCacheMs": ms(reverse::REMEMBERED.1),
            "reverseCacheMax": reverse::REMEMBERED.0,
        });
        let theirs = tables::file().unwrap().constants;
        // By value: one side writes 8 where the other writes 8.0.
        let text = |value: &Value| js_compat::json::stringify(value).unwrap();
        for (name, value) in theirs.as_object().unwrap() {
            assert_eq!(text(value), text(&ours[name]), "{name}");
        }
        assert_eq!(
            theirs.as_object().unwrap().len(),
            ours.as_object().unwrap().len()
        );
    }

    #[test]
    fn the_limits_are_those_of_the_typescript_code() {
        let file = include_str!("../../../contract/rate-limits.json");
        let file: Value = serde_json::from_str(file).unwrap();
        let sites = file["sites"].as_array().unwrap();
        let routes: [(&str, &[Limit]); 4] = [
            ("geo/boundary", &[boundary::MINE, boundary::ALL]),
            (
                "geocode/search",
                &[search::MINE, search::ALL, search::SECOND],
            ),
            ("geocode/suggest", &[suggest::MINE]),
            (
                "reverse-geocode",
                &[reverse::MINE, reverse::PAID, search::ALL],
            ),
        ];
        for (route, limits) in routes {
            let path = format!("src/app/api/{route}/route.ts");
            let theirs: Vec<_> = sites.iter().filter(|s| s["file"] == *path).collect();
            assert_eq!(theirs.len(), limits.len(), "{route}");
            for limit in limits {
                let window = match limit.window_sec {
                    1 => "1 s",
                    60 => "1 m",
                    _ => "1 d",
                };
                let same = |site: &&&Value| {
                    site["bucket"] == limit.bucket
                        && site["limit"] == limit.max
                        && site["window"] == window
                        && site["strict"] == limit.strict
                };
                assert!(theirs.iter().any(|s| same(&s)), "{limit:?} in {theirs:?}");
            }
        }
    }
}
