//! What a partner's API key reads: the shop, its listings, their numbers, its webhooks, at `/api/v1` and as tools of `/api/mcp`.
//!
//! Behind a switch of its own, `ENO_RS_PARTNER_KEYS=on`, because a call saves more than a counter: `ApiKey.lastUsedAt`, which the owner sees
//! in the dashboard. Without it none of `/api/v1` is mounted, `eno-route.sh on` refuses its groups, and `/api/mcp` hands every caller with a
//! credential on to Next. Of what a key writes only its webhooks are here; the rest stays with Next.

use std::sync::Arc;

use axum::{Router, middleware::from_fn, routing::MethodRouter};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_guard::exports;

use crate::to_next::{all_but_keys, to_next};

const SWITCH: &str = "ENO_RS_PARTNER_KEYS";
const NEEDED: &str = "NEXT_PUBLIC_APP_URL";

pub struct PartnerReads {
    config: Arc<Config>,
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
    Ok(Some(PartnerReads { config }))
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
            v1_analytics_listings, v1_analytics_summary, v1_listings, v1_listings_id, v1_shop,
            v1_webhooks, v1_webhooks_id,
        };

        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            // Nothing here changes a page, so Next is never asked for anything.
            bridge: Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5))?,
            storage: None,
            config: self.config,
        };
        Ok(Router::new()
            .merge(v1_shop::reads())
            .merge(v1_webhooks::routes())
            .merge(v1_webhooks_id::routes())
            .merge(v1_listings::reads())
            .merge(v1_listings_id::reads())
            // Next's own routes beside `{id}`, which only write.
            .route("/api/v1/listings/bulk", handed())
            .route("/api/v1/listings/sync", handed())
            .merge(v1_analytics_summary::routes())
            .merge(v1_analytics_listings::routes())
            .layer(from_fn(all_but_keys))
            .with_state(cx))
    }
}
