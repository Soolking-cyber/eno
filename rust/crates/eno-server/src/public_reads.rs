//! The first launch wave: public addresses that only read. All of them are in one router with one [`Cx`], so that each cache is there once.
//!
//! Without a database or without the edition of the site none of them is mounted, and then `eno-route.sh on` refuses their groups: an
//! address here would only fail.

use std::sync::Arc;

use axum::Router;
use eno_agents::mcp_docs_tools::share_site_facts;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_listings::site_facts::SiteFactsCache;

/// What these routes read through [`Config`], with the values of the Next container: absent there, absent here. The settings of the desks
/// are not in the list: the routes read them from the environment, because an empty one means something else than none.
const SETTINGS: [&str; 8] = [
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_SUPABASE_URL",
    "NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN",
    "FEED_USER",
    "FEED_PASSWORD",
    "CATALOG_EXCLUDE_MOCK",
    "APPLE_TEAM_ID",
    "APPLE_BUNDLE_ID",
];

pub struct Settings {
    config: Arc<Config>,
    edition: Result<EditionConfig, String>,
    bridge: Result<Bridge, String>,
}

impl Settings {
    /// A setting that cannot be used is no reason to stop what else the server answers: [`Settings::routes`] then mounts nothing.
    pub fn new(var: impl Fn(&str) -> Option<String>) -> Self {
        let values = SETTINGS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), var(name)?)));
        let config = Config::new(values);
        if config.get("FEED_USER").is_none() || config.get("FEED_PASSWORD").is_none() {
            tracing::warn!("no FEED_USER or FEED_PASSWORD: the catalogues ask for no password");
        }
        Self {
            config: Arc::new(config),
            edition: EditionConfig::from_env(&var),
            bridge: bridge(var),
        }
    }

    /// `None` without the edition, or with a bridge to Next that cannot be used.
    ///
    /// # Errors
    /// The client for outside services cannot be made.
    pub fn routes(self, db: &Db) -> Result<Option<Router>, String> {
        let (edition, bridge) = match self.edition.and_then(|e| Ok((e, self.bridge?))) {
            Ok(both) => both,
            Err(error) => {
                tracing::error!(%error, "the public reads are not mounted");
                return Ok(None);
            }
        };
        let facts = SiteFactsCache::new(db.clone(), EditionScope::new(db.clone(), &edition));
        // The documentation tools read the same counts as /llms.txt.
        share_site_facts(facts.clone());
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            bridge,
            storage: None,
            config: self.config,
        };
        Ok(Some(routes(facts).with_state(cx)))
    }
}

/// None of these routes changes anything, so none asks Next to refresh a page. Until the two settings are there a wave that does gets a
/// refusal from Next, which the bridge logs.
fn bridge(var: impl Fn(&str) -> Option<String>) -> Result<Bridge, String> {
    match (var("ENO_NEXT_URL"), var("ENO_INTERNAL_SECRET")) {
        (Some(next), Some(secret)) => Bridge::new(&next, &secret),
        (None, None) => Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5)),
        _ => Err("ENO_NEXT_URL and ENO_INTERNAL_SECRET are set together or not at all".to_owned()),
    }
}

fn routes(facts: SiteFactsCache) -> Router<Cx> {
    use eno_account::routes::native_widget;
    use eno_agents::routes::llms_txt;
    use eno_listings::routes::price_guidance;
    use eno_pages::routes::{
        feed_xml, feeds_chatgpt, feeds_chatgpt_jsonl_gz, feeds_facebook_catalog,
        feeds_facebook_rentals, feeds_google_shopping, schema_feed_jsonl, teacher_cost_csv,
    };

    Router::new()
        .merge(llms_txt::routes(facts))
        .merge(feed_xml::routes())
        .merge(schema_feed_jsonl::routes())
        .merge(teacher_cost_csv::routes())
        .merge(feeds_chatgpt::routes())
        .merge(feeds_chatgpt_jsonl_gz::routes())
        .merge(feeds_facebook_catalog::routes())
        .merge(feeds_facebook_rentals::routes())
        .merge(feeds_google_shopping::routes())
        .merge(price_guidance::routes())
        .merge(native_widget::routes())
        .merge(well_known())
}

/// The guard gives each public spelling its route here. `openai-apps-challenge` is in [`crate::documents`]; `agent-card`, `ai-catalog` and
/// `ucp` are not written yet and stay with Next.
fn well_known() -> Router<Cx> {
    use eno_agents::routes::{
        well_known_aasa, well_known_api_catalog, well_known_http_message_signatures_directory,
        well_known_mcp_server_card, well_known_muse_challenge,
        well_known_oauth_authorization_server, well_known_oauth_protected_resource,
        well_known_oauth_protected_resource_mcp, well_known_oauth_protected_resource_mcp_ads,
        well_known_oauth_protected_resource_mcp_chatgpt,
        well_known_oauth_protected_resource_mcp_pilot, well_known_oauth_protected_resource_origin,
        well_known_poppy,
    };

    Router::new()
        .merge(well_known_aasa::routes())
        .merge(well_known_api_catalog::routes())
        .merge(well_known_http_message_signatures_directory::routes())
        .merge(well_known_mcp_server_card::routes())
        .merge(well_known_muse_challenge::routes())
        .merge(well_known_oauth_authorization_server::routes())
        .merge(well_known_oauth_protected_resource::routes())
        .merge(well_known_oauth_protected_resource_mcp::routes())
        .merge(well_known_oauth_protected_resource_mcp_ads::routes())
        .merge(well_known_oauth_protected_resource_mcp_chatgpt::routes())
        .merge(well_known_oauth_protected_resource_mcp_pilot::routes())
        .merge(well_known_oauth_protected_resource_origin::routes())
        .merge(well_known_poppy::routes())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::{DbConfig, RoleCheck};

    use super::*;

    #[tokio::test]
    async fn the_documentation_tools_get_the_site_facts() {
        assert!(!eno_agents::mcp_docs_tools::site_facts_shared());
        let nobody = "postgres://nobody@127.0.0.1:9/none";
        let nobody = DbConfig::new(nobody).unwrap().role_check(RoleCheck::Off);
        let db = Db::open(&nobody).unwrap();
        let settings = Settings::new(|name| {
            (name == "NEXT_PUBLIC_ENO_EDITION").then(|| "marketplace".to_owned())
        });
        assert!(settings.routes(&db).unwrap().is_some());
        assert!(eno_agents::mcp_docs_tools::site_facts_shared());
    }
}
