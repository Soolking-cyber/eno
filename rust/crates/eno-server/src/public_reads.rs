//! Public addresses that only read: the first launch wave, and groups 1, 2 and 2b of those that follow.
//! All of them are in one router with one [`Cx`], so that each cache is there once.
//!
//! Without a database or without the edition of the site none of them is mounted, and then `eno-route.sh on` refuses their groups: an
//! address here would only fail.

use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{Next, from_fn, from_fn_with_state},
    response::Response,
};
use eno_ads::serve::AdServe;
use eno_agents::mcp_docs_tools::share_site_facts;
use eno_agents::mcp_search_tools::SearchDeps;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_browse::{
    listings_feed_answer::FeedAnswers, listings_feed_payload::FeedPayloads, routes::listings,
};
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
};
use eno_db::{Db, Halt, watch};
use eno_fetch::Fetch;
use eno_guard::{Turns, busy, come_again, in_turn};
use eno_listings::{
    feed_query::Feeds,
    routes::{brands, brands_slug_logo, brands_slug_models, buildings},
    site_facts::SiteFactsCache,
};
use eno_pages::routes::sitemaps_file;
use eno_photos::Photos;
use eno_schools::routes::listings_map;
use tokio::time::timeout;

use crate::{counters::LIVE, mcp_split::all_but_reads, to_next::to_next};

/// What these routes read through [`Config`], with the values of the Next container: absent there, absent here.
const SETTINGS: [&str; 17] = [
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_SUPABASE_URL",
    "NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN",
    "FEED_USER",
    "FEED_PASSWORD",
    "CATALOG_EXCLUDE_MOCK",
    "APPLE_TEAM_ID",
    "APPLE_BUNDLE_ID",
    // Which listings the site may show. The documents of the first wave read these from the environment.
    "NEXT_PUBLIC_ENO_EDITION",
    "HIDDEN_DESK_OWNER_EMAILS",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
    // The typeahead's count of a product line is the feed's own.
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    // Which ads the feed may show.
    "ADS_CREATIVE_OPEN",
    "AD_REVIEW_ALLOW_PROVISIONAL",
    // Which ways to sign in are on is asked of the auth server.
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
];

pub struct Settings {
    config: Arc<Config>,
    edition: Result<EditionConfig, String>,
    bridge: Result<Bridge, String>,
    photos: Option<Photos>,
    /// Whether searches are counted here, as [`crate::counters`] are.
    counts: bool,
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
            counts: var(LIVE).as_deref() == Some("true"),
            photos: match var("ENO_PHOTO_HELPER").map(PathBuf::from) {
                Some(program) => program.is_file().then(|| Photos::at(program)),
                None => Photos::installed(),
            },
            bridge: bridge(var),
        }
    }

    /// `None` without the edition, or with a bridge to Next that cannot be used. `keys`: whether the MCP server answers an API key here.
    ///
    /// # Errors
    /// The client for outside services cannot be made.
    pub fn routes(self, db: &Db, keys: bool) -> Result<Option<Router>, String> {
        let (edition, bridge) = match self.edition.and_then(|e| Ok((e, self.bridge?))) {
            Ok(both) => both,
            Err(error) => {
                tracing::error!(%error, "the public reads are not mounted");
                return Ok(None);
            }
        };
        // [`Config`] takes an empty list of desks for none, Next for a reason to refuse every listing.
        let desks = !edition.hidden_desk_emails.is_empty();
        if !desks {
            tracing::error!("HIDDEN_DESK_OWNER_EMAILS is empty: the listing reads are not mounted");
        }
        // Without these the answer would be that no provider is on, with a 200.
        let sign_in = [
            "NEXT_PUBLIC_SUPABASE_URL",
            "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
        ];
        let sign_in = sign_in.iter().all(|name| self.config.get(name).is_some());
        if !sign_in {
            tracing::error!("the auth server is not set: the list of providers is not mounted");
        }
        let scope = EditionScope::new(db.clone(), &edition);
        let facts = SiteFactsCache::new(db.clone(), scope.clone());
        // The documentation tools read the same counts as /llms.txt.
        share_site_facts(facts.clone());
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            bridge,
            storage: None,
            config: self.config,
        };
        let mut all = routes(facts).merge(status_reads());
        if desks {
            let dear = Cx {
                db: db.with_share(LISTING_PLACES).with_limit(STATEMENT),
                ..cx.clone()
            };
            // What they ask about sellers counts in their share too.
            let scope = EditionScope::new(dear.db.clone(), &edition);
            let search = search(&dear, &edition);
            all = all.merge(eno_agents::routes::ask::routes(search.clone(), to_next));
            let mcp = mcp(search, keys);
            let turns = Turns::new(EACH, WAIT);
            let counted = listing_reads(self.counts).with_state(dear.clone());
            let reads = shelf_reads(dear.clone(), scope.clone())
                .merge(feed(dear, scope))
                .layer(from_fn_with_state(turns.clone(), or_next))
                .merge(counted.layer(from_fn(or_busy)));
            all = all.merge(reads.layer(from_fn_with_state(turns, in_turn)));
            all = all.merge(sitemaps_file::listing_files());
            all = all.merge(mcp);
        }
        // Without the process that draws there is no logo to answer with, only errors.
        match self.photos {
            Some(photos) => all = all.merge(brands_slug_logo::routes(Arc::new(photos))),
            None => tracing::error!("no photo process: the brand logos are not mounted"),
        }
        if sign_in {
            all = all.merge(eno_auth::routes::providers::routes());
        }
        Ok(Some(all.with_state(cx)))
    }
}

/// The feed, the building pins, which count what it finds, and the brands.
fn feed(cx: Cx, scope: EditionScope) -> Router<Cx> {
    let feeds = Feeds::new(&cx, scope.clone());
    let ads = Arc::new(AdServe::new(&cx));
    let answers = FeedAnswers::new(FeedPayloads::public(&cx, feeds.clone(), ads));
    Router::new()
        .merge(listings::reads(Arc::new(answers)))
        .merge(buildings::routes(feeds))
        .merge(brands::routes(scope))
        .with_state(cx)
}

/// What the searches of assistants may hold of [`LISTING_PLACES`]: one alone asks up to four questions at the same time.
const SEARCH_PLACES: usize = 2;

/// The search of the MCP servers and of `/ask`: it never leaves the database, and shows neither ads nor teachers. ⛔ One for all of them, or
/// each would have [`SEARCH_PLACES`] and turns of its own.
fn search(cx: &Cx, edition: &EditionConfig) -> SearchDeps {
    let cx = &Cx {
        db: cx.db.with_share(SEARCH_PLACES),
        ..cx.clone()
    };
    // What they ask about sellers counts in the two as well.
    let scope = EditionScope::new(cx.db.clone(), edition);
    let feeds = Feeds::without_teachers(cx, scope.clone());
    SearchDeps::new(cx, scope, FeedPayloads::without_ads(cx, feeds))
}

fn mcp(search: SearchDeps, keys: bool) -> Router<Cx> {
    use eno_agents::routes::{mcp, mcp_search};

    let split = from_fn_with_state(keys, all_but_reads);
    let signed_in = mcp::reads(search.clone()).layer(split);
    signed_in.merge(mcp_search::reads(search))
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

/// What the partner API says about itself.
fn status_reads() -> Router<Cx> {
    use eno_partner::routes::{v1, v1_status};

    Router::new().merge(v1::routes()).merge(v1_status::routes())
}

/// What all public reads of listings and the searches of assistants hold of the pool together. One place is only for counters, so three
/// are left for the reads of everybody who is signed in.
const LISTING_PLACES: usize = 8;
/// For one of their statements, the wait for a place included. The usual ones take a tenth of a second.
const STATEMENT: Duration = Duration::from_secs(8);
/// For the whole answer after the wait for a turn: with [`WAIT`] below the 15 s after which nginx would ask Next the same dear question.
/// Counts that were not finished are left out of a feed before that.
const ANSWER: Duration = Duration::from_millis(9_500);
/// Of one visitor at once, over all the reads of listings. A page opens up to six: with two at once its last part waited for the others, with
/// three hardly any. An office or a mobile network is one address: they wait for each other for milliseconds.
const EACH: usize = 3;
/// Then Next answers.
const WAIT: Duration = Duration::from_secs(5);

/// A read that got no place in the pool is Next's to answer. One whose statement took too long is not: Next would ask the same.
async fn or_next(State(turns): State<Turns>, request: Request, next: Next) -> Response {
    // Of a HEAD the server would send the head alone, so it cannot hang up.
    let turns = (request.method() == Method::GET).then_some(turns);
    in_time(request, next, turns).await
}

/// The same for what counts its visitors first, and Next would count them once more: they hear that the service is busy.
async fn or_busy(request: Request, next: Next) -> Response {
    in_time(request, next, None).await
}

async fn in_time(request: Request, next: Next, may_pass_on: Option<Turns>) -> Response {
    let path = request.uri().path().to_owned();
    let (answer, halt) = watch(timeout(ANSWER, next.run(request))).await;
    let Ok(mut answer) = answer else {
        tracing::warn!(path, "a read of listings took too long");
        return busy();
    };
    let Some(halt) = halt else {
        return answer;
    };
    if !answer.status().is_server_error() {
        // A part may be missing, which nobody should keep.
        let headers = answer.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return answer;
    }
    tracing::warn!(path, ?halt, "a read of listings was stopped");
    if let (Halt::NoPlace, Some(turns)) = (halt, may_pass_on) {
        return turns.pass_on();
    }
    *answer.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    come_again(&mut answer);
    answer
}

/// The map, the shelves of the home page and the models of a brand.
fn shelf_reads(cx: Cx, scope: EditionScope) -> Router<Cx> {
    use eno_listings::routes::category_rails;

    Router::new()
        .merge(category_rails::routes())
        .merge(brands_slug_models::routes(scope.clone()))
        .merge(listings_map::routes(Feeds::new(&cx, scope)))
        .with_state(cx)
}

/// The other cards of the home page, the typeahead and what stands under an empty search. Each leaves out eno's own desks, and refuses when they cannot be found.
fn listing_reads(counts: bool) -> Router<Cx> {
    use eno_listings::routes::{
        home_cards, recommendations, search_resolve, search_suggest, search_trending,
    };

    Router::new()
        .merge(home_cards::routes())
        .merge(recommendations::routes())
        .merge(search_suggest::routes())
        .merge(search_resolve::routes())
        .merge(search_trending::routes(counts))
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
        assert!(settings.routes(&db, false).unwrap().is_some());
        assert!(eno_agents::mcp_docs_tools::site_facts_shared());
    }
}
