//! What a partner's API key reads: the shop, its listings, their numbers, its webhooks, at `/api/v1` and as tools of `/api/mcp`.
//!
//! Behind a switch of its own, `ENO_RS_PARTNER_KEYS=on`, because a call saves more than a counter: `ApiKey.lastUsedAt`, which the owner sees
//! in the dashboard. Without it none of `/api/v1` is mounted, `eno-route.sh on` refuses its groups, and `/api/mcp` hands every caller with a
//! credential on to Next. Of what a key writes its webhooks are here, and, where
//! `ENO_NEXT_URL` and `ENO_INTERNAL_SECRET` say how to reach Next, the removal of a listing: Next does what follows from one. The rest is Next's.

use std::sync::Arc;

use axum::{
    Router,
    middleware::{from_fn, from_fn_with_state},
    routing::MethodRouter,
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_guard::exports;

use crate::{
    down_split::{removals, takedowns},
    to_next::{all_but_keys, to_next},
};

const SWITCH: &str = "ENO_RS_PARTNER_KEYS";
const NEEDED: &str = "NEXT_PUBLIC_APP_URL";

const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

pub struct PartnerReads {
    config: Arc<Config>,
    next: Option<Bridge>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing, or the switch says neither `on` nor `off`.
pub fn partner_reads(var: impl Fn(&str) -> Option<String>) -> Result<Option<PartnerReads>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
    }
    let site = var(NEEDED).filter(|site| !site.is_empty());
    let site = site.ok_or_else(|| format!("{NEEDED} is not set"))?;
    let config = Arc::new(Config::new([(NEEDED.to_owned(), site)]));
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let next = match (set(NEXT), set(NEXT_SECRET)) {
        (Some(next), Some(secret)) => Bridge::new(&next, &secret).map(Some),
        (None, None) => Ok(None),
        _ => Err(format!("{NEXT} and {NEXT_SECRET} are set together")),
    };
    // The reads need no Next.
    let next = next.unwrap_or_else(|error| {
        tracing::error!(%error, "a key cannot take a listing down here");
        None
    });
    Ok(Some(PartnerReads { config, next }))
}

/// [`partner_reads`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<PartnerReads> {
    partner_reads(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the reads of partners are not mounted");
        None
    })
}

/// A GET that Next answers for everybody.
fn handed() -> MethodRouter<Cx> {
    exports().get(async || to_next()).done()
}

impl PartnerReads {
    /// # Errors
    /// The client for outside services cannot be made. None of these routes uses it.
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        use eno_partner::routes::{
            v1_analytics_listings, v1_analytics_summary, v1_listings, v1_listings_id,
            v1_listings_id_status, v1_shop, v1_webhooks, v1_webhooks_id,
        };

        let listing = if self.next.is_some() {
            let removals = from_fn_with_state(db.clone(), removals);
            let takedowns = from_fn_with_state(db.clone(), takedowns);
            v1_listings_id::without_edits()
                .route_layer(removals)
                .merge(v1_listings_id_status::takedowns().route_layer(takedowns))
        } else {
            v1_listings_id::reads()
        };
        // Without its settings nothing above asks Next for anything.
        let nobody = || Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5));

        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            bridge: self.next.map_or_else(nobody, Ok)?,
            storage: None,
            config: self.config,
        };
        Ok(Router::new()
            .merge(v1_shop::reads())
            .merge(v1_webhooks::routes())
            .merge(v1_webhooks_id::routes())
            .merge(v1_listings::reads())
            .merge(listing)
            // Next's own routes beside `{id}`, which only write.
            .route("/api/v1/listings/bulk", handed())
            .route("/api/v1/listings/sync", handed())
            .merge(v1_analytics_summary::routes())
            .merge(v1_analytics_listings::routes())
            .layer(from_fn(all_but_keys))
            .with_state(cx))
    }
}
