//! The counters: what a page sends without reading an answer, the footer's four numbers, and the views of a listing.
//!
//! They are here only where [`LIVE`] is `true` and everything they need is set. A counter that lacks a setting would still answer 204 and
//! count nothing, so then none of them is mounted, `eno-route.sh on` refuses their groups, and the log names the setting. What else the
//! server answers goes on.

use std::{net::IpAddr, sync::Arc};

use axum::{Router, http::HeaderMap};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
    rum_store::RumStore,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_imports::routes::buy_id;
use eno_listings::routes::id_view;
use eno_metrics::{
    page_visits_store::PageVisits,
    routes::{
        csp_report, page_speed, page_visits, signup_prompt, site_stats, track_outcome,
        track_rental_journey, track_view, webmcp_used,
    },
};
use eno_session::admin::Caller;

use crate::to_next::to_next;

/// Said by the live container alone: a service on a developer's machine may be wired to the live database.
pub(crate) const LIVE: &str = "ENO_RS_COUNT_BEACONS";
/// Where Next answers inside the server's network, such as `http://eno-vn-app:8080`.
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

/// Without one of these a counter would count wrongly: eno's own staff, or nobody.
const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. The start names the absent ones, because a flag that only Next has makes
/// a counter here count nothing.
const AS_NEXT: [&str; 12] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "META_CAPI_TOKEN",
    "META_PIXEL_ID",
    "META_TEST_EVENT_CODE",
    "NEXT_PUBLIC_META_PIXEL_ID",
    "NODE_ENV",
    "OUTCOME_SESSIONS",
    "RENTAL_JOURNEY_EVENTS",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

/// What the counters need beside the database.
pub struct Counters {
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
    edition: EditionConfig,
    sessions: Sessions,
}

/// None where [`LIVE`] is not `true`. The error names the setting, never a value.
pub fn counters(var: impl Fn(&str) -> Option<String>) -> Result<Option<Counters>, String> {
    if var(LIVE).as_deref() != Some("true") {
        return Ok(None);
    }
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set, and {LIVE} is `true`"))
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = vec![(LIVE.to_owned(), "true".to_owned())];
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    let mut absent = Vec::new();
    for name in AS_NEXT {
        match var(name) {
            Some(value) if !value.is_empty() => values.push((name.to_owned(), value)),
            Some(_) | None => absent.push(name),
        }
    }
    if !absent.is_empty() {
        tracing::warn!(
            ?absent,
            "the counters are here without these settings: right only where Next lacks them too"
        );
    }
    let config = Config::new(values);
    // Read past `Config`, which takes an empty list of desks for none.
    let edition = EditionConfig::from_env(&var)?;
    let http = SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(Some(Counters {
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
        edition,
        sessions: Sessions(http),
    }))
}

/// [`counters`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Counters> {
    counters(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the counters are not mounted");
        None
    })
}

impl Counters {
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        let visits = PageVisits::new(db.clone()).map_err(|error| error.to_string())?;
        // One of each for the process: what waits in memory is written once.
        let rum = RumStore::new(db.clone());
        let scope = EditionScope::new(db.clone(), &self.edition);
        let (who, config) = (&self.sessions, &self.config);
        let in_memory = Router::new()
            .merge(page_speed::routes(who.clone(), rum.clone(), config))
            .merge(page_visits::routes(
                who.clone(),
                visits,
                rum.clone(),
                config,
            ))
            .merge(webmcp_used::routes(rum.clone(), config))
            .merge(buy_id::routes(
                who.clone(),
                scope.clone(),
                rum,
                config,
                to_next,
            ));
        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        };
        Ok(in_memory
            .merge(id_view::routes(to_next))
            .merge(csp_report::routes())
            .merge(signup_prompt::routes())
            .merge(site_stats::routes(scope))
            .merge(track_view::routes())
            .merge(track_outcome::routes(self.sessions.clone()))
            .merge(track_rental_journey::routes(self.sessions))
            .with_state(cx))
    }
}

/// Who sends a beacon, by the token of its cookies. It only ever leaves a count out, or takes the sender's own rows away.
///
/// The session is not written into the sign-in record here: Next does that when the same person's page asks it for the account.
#[derive(Clone)]
struct Sessions(SupabaseHttp);

impl Sessions {
    fn caller(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Caller {
        Caller::new(cx, &self.0, headers, ip.parse::<IpAddr>().ok())
    }
}

impl page_speed::Who for Sessions {
    async fn admin_by_claims(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> page_speed::Told {
        let caller = self.caller(cx, headers, ip);
        page_speed::Told {
            admin: caller.admin_by_claims().await,
            cookies: caller.take_set_cookies(),
        }
    }
}

impl page_visits::Who for Sessions {
    async fn admin_by_claims(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> page_visits::Told {
        let caller = self.caller(cx, headers, ip);
        page_visits::Told {
            admin: caller.admin_by_claims().await,
            cookies: caller.take_set_cookies(),
        }
    }
}

impl buy_id::Who for Sessions {
    async fn admin_by_claims(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> buy_id::Told {
        let caller = self.caller(cx, headers, ip);
        buy_id::Told {
            admin: caller.admin_by_claims().await,
            cookies: caller.take_set_cookies(),
        }
    }
}

impl track_outcome::Who for Sessions {
    async fn person(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> track_outcome::Told {
        let caller = self.caller(cx, headers, ip);
        let person = track_outcome::Person {
            id: caller.profile_id().await.and_then(|id| id.parse().ok()),
            admin: caller.admin_by_claims().await,
        };
        track_outcome::Told {
            person,
            cookies: caller.take_set_cookies(),
        }
    }
}
