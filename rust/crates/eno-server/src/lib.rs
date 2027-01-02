//! The eno.vn axum service. Routes are added one group at a time; nginx decides which paths reach this process.

mod account_steps;
mod ai_helpers;
mod beside;
mod calls;
mod classroom;
mod counters;
mod documents;
mod health;
mod mcp_split;
mod own_reads;
mod partner_reads;
mod partner_writes;
mod public_reads;
mod sandbox;
mod seller_identity;
mod serve;
mod sign_in;
mod sign_in_sessions;
mod teachers;
mod timers;
mod to_next;
mod ucp_checkout;
mod uploads;

use std::{any::Any, sync::Arc};

use axum::{
    Router,
    http::{HeaderValue, StatusCode, header},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::get,
};
use eno_core::cx::Config;
use eno_db::{Db, DbConfig};
use eno_geo::{Geo, GoogleKey, Services};
use eno_guard::{Guard, Secret, Settings, as_next_sends, guard, not_here};
use tower::Layer;
use tower_http::catch_panic::CatchPanicLayer;

pub use account_steps::{AccountSteps, account_steps};
pub use ai_helpers::{AiHelpers, ai_helpers};
pub use classroom::{Classroom, classroom};
pub use counters::{Counters, counters};
pub use health::probe;
pub use own_reads::{OwnReads, own_reads};
pub use partner_reads::{PartnerReads, partner_reads};
pub use partner_writes::{PartnerWrites, partner_writes};
pub use sandbox::{Sandbox, sandbox};
pub use seller_identity::{SellerIdentity, seller_identity};
pub use serve::{DRAIN_LIMIT, Stopped, listen_addr, serve};
pub use sign_in::{SignInHelpers, sign_in_helpers};
pub use sign_in_sessions::{SignInSessions, sign_in_sessions};
pub use timers::{Timers, timers};
pub use ucp_checkout::{UcpCheckout, ucp_checkout};
pub use uploads::{Uploads, uploads};

/// Set by the image build. `dev` on a developer's machine.
pub const BUILD_SHA: &str = match option_env!("ENO_BUILD_SHA") {
    Some(sha) => sha,
    None => "dev",
};

fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

// The panic value is dropped here: it can hold request data. The hook in main.rs logs where it happened.
fn internal_error(_panic: Box<dyn Any + Send>) -> Response {
    no_store((StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response())
}

/// Turns a panic in any of these routes into a 500 for that request; the process and other requests go on.
pub fn guarded(routes: Router) -> Router {
    routes.layer(CatchPanicLayer::custom(internal_error))
}

/// What the guard needs from the environment, given as a lookup so that a test needs none. `EDGE_SECRET` must be set: without
/// it anyone who reaches this port could claim any address. The gates must be named, if only as none: Next has them from its build, so
/// a server that lacks them would not notice.
pub fn settings(var: impl Fn(&str) -> Option<String>) -> Result<Settings, String> {
    let secret = var("EDGE_SECRET").as_deref().and_then(Secret::new);
    Ok(Settings {
        edge_secret: Some(secret.ok_or("EDGE_SECRET is not set")?),
        app_review_gates: var("NEXT_PUBLIC_APP_REVIEW_GATES")
            .ok_or("NEXT_PUBLIC_APP_REVIEW_GATES is not set; empty means no gate")?,
    })
}

/// The database, if the server is told to use one: `ENO_RS_DATABASE_URL`, with the login of scripts/db-gate/role.mjs. Not
/// `DATABASE_URL`, which is the TypeScript app's login. Empty is a mistake, not a choice.
pub fn database(var: impl Fn(&str) -> Option<String>) -> Result<Option<Db>, String> {
    let Some(url) = var("ENO_RS_DATABASE_URL") else {
        return Ok(None);
    };
    let config = DbConfig::new(&url).map_err(|error| format!("ENO_RS_DATABASE_URL: {error}"))?;
    Db::open(&config)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// The settings the ported routes read through [`Config`]; no other variable reaches it. Those of models and translators must say
/// what the Next container has: absent there, absent here.
const SETTINGS: [&str; 13] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "GEMINI_PROJECT",
    "GOOGLE_VERTEX_PROJECT",
    "GEMINI_LOCATION",
    "GEMINI_CREDENTIALS",
    "GOOGLE_VERTEX_CREDENTIALS",
    "AZURE_TRANSLATOR_KEY",
    "AZURE_TRANSLATOR_REGION",
    "AZURE_TRANSLATOR_ENDPOINT",
    "MT_LOCAL_URL",
    "MT_CHAT_URL",
];

/// Each is optional: without a provider a translation is the source text, as in Next. A value is never printed.
fn config(var: impl Fn(&str) -> Option<String>) -> Config {
    Config::new(
        SETTINGS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), var(name)?))),
    )
}

/// What the routes that were Next's need.
pub struct Pilot {
    geo: Arc<Geo>,
    google: Option<GoogleKey>,
    config: Arc<Config>,
    reads: public_reads::Settings,
    counters: Option<Counters>,
    own: Option<OwnReads>,
    partner: Option<PartnerReads>,
    partner_writes: Option<PartnerWrites>,
    uploads: Option<Uploads>,
    helpers: Option<AiHelpers>,
    classroom: Option<Classroom>,
    timers: Option<Timers>,
    sign_in: Option<SignInHelpers>,
    ucp_checkout: Option<UcpCheckout>,
    sessions: Option<SignInSessions>,
    seller_identity: Option<SellerIdentity>,
    account: Option<AccountSteps>,
    sandbox: Option<Sandbox>,
}

/// `PHOTON_URL` and `GOOGLE_MAPS_API_KEY` must be what the Next container has; it runs without either, and so does this.
///
/// `ENO_RS_FAKE_SERVICES` is for the contract runner: one address on this machine in place of every outside service.
pub fn pilot(var: impl Fn(&str) -> Option<String>) -> Result<Pilot, String> {
    let services = match var("ENO_RS_FAKE_SERVICES") {
        Some(base) => {
            tracing::warn!("the outside services are a fake on this machine");
            Services::fake(&base)?
        }
        None => Services::real(var("PHOTON_URL").as_deref()),
    };
    Ok(Pilot {
        geo: Geo::new(services)?,
        google: var("GOOGLE_MAPS_API_KEY").and_then(GoogleKey::new),
        config: Arc::new(config(&var)),
        reads: public_reads::Settings::new(&var),
        counters: counters::or_none(&var),
        own: own_reads::or_none(&var),
        partner: partner_reads::or_none(&var),
        partner_writes: partner_writes::or_none(&var),
        uploads: uploads::or_none(&var),
        helpers: ai_helpers::or_none(&var),
        classroom: classroom::or_none(&var),
        timers: timers::or_none(&var),
        sign_in: sign_in::or_none(&var),
        ucp_checkout: ucp_checkout::or_none(&var),
        sessions: sign_in_sessions::or_none(&var),
        seller_identity: seller_identity::or_none(&var),
        account: account_steps::or_none(&var),
        sandbox: sandbox::or_none(&var),
    })
}

/// Pages and documents that are files of their own in Next: no database and no outside service.
fn documents_of_next() -> Router {
    use eno_account::routes::native_promo_slides;
    use eno_agents::routes::{md_auth, md_llms, md_pricing, md_static, webmcp_js};
    use eno_pages::routes::{ads_txt, app, app_ads_txt, openapi_json, robots_txt, schemamap_xml};
    use eno_partner::routes::{v1_openapi_json, v1_sandbox_openapi_json};

    Router::new()
        .merge(robots_txt::routes())
        .merge(ads_txt::routes())
        .merge(app_ads_txt::routes())
        .merge(openapi_json::routes())
        .merge(v1_openapi_json::routes())
        .merge(v1_sandbox_openapi_json::routes())
        .merge(schemamap_xml::routes())
        .merge(app::routes())
        .merge(md_auth::routes())
        .merge(md_pricing::routes())
        .merge(webmcp_js::routes())
        .merge(md_static::routes())
        .merge(md_llms::section_routes())
        .merge(native_promo_slides::routes())
}

/// Every route a visitor can reach is behind the guard. `/healthz` and `/readyz` are not: only this machine asks them.
///
/// Without a database only the routes that need none are there, so that no address can be sent here that would only fail.
pub fn app(rules: Guard, pilot: Pilot, db: Option<Db>) -> Result<Router, String> {
    let mut ported = documents::routes()?
        .merge(documents_of_next())
        .merge(eno_geo::open_routes(&pilot.geo)?);
    if let Some(db) = &db {
        ported = ported
            .merge(eno_geo::counted_routes(&pilot.geo, db, pilot.google))
            .merge(eno_ai::routes::translate::routes(db.clone(), pilot.config));
        if let Some(reads) = pilot.reads.routes(db, pilot.partner.is_some())? {
            ported = ported.merge(reads);
        }
        if let Some(own) = pilot.own {
            ported = ported.merge(own.routes(db));
        }
        match pilot.partner.map(|partner| partner.routes(db)) {
            Some(Ok(partner)) => ported = ported.merge(partner),
            Some(Err(error)) => tracing::error!(%error, "the reads of partners are not mounted"),
            None => {}
        }
        match pilot.sandbox.map(|sandbox| sandbox.routes(db)) {
            Some(Ok(sandbox)) => ported = ported.merge(sandbox),
            Some(Err(error)) => tracing::error!(%error, "the sandbox is not mounted"),
            None => {}
        }
        if let Some(uploads) = pilot.uploads {
            ported = ported.merge(uploads.routes(db));
        }
        if let Some(helpers) = pilot.helpers {
            ported = ported.merge(helpers.routes(db));
        }
        if let Some(classroom) = pilot.classroom {
            ported = ported.merge(classroom.routes(db));
        }
        if let Some(timers) = pilot.timers {
            ported = ported.merge(timers.routes(db));
        }
        if let Some(identity) = pilot.seller_identity {
            ported = ported.merge(identity.routes(db));
        }
        if let Some(account) = pilot.account {
            ported = ported.merge(account.routes(db));
        }
        match pilot.sign_in.map(|sign_in| sign_in.routes(db)) {
            Some(Ok(sign_in)) => ported = ported.merge(sign_in),
            Some(Err(error)) => {
                tracing::error!(%error, "the steps of a sign-in are not mounted");
            }
            None => {}
        }
        match pilot.ucp_checkout.map(|checkout| checkout.routes(db)) {
            Some(Ok(checkout)) => ported = ported.merge(checkout),
            Some(Err(error)) => tracing::error!(%error, "the checkout of UCP is not mounted"),
            None => {}
        }
        if let Some(sessions) = pilot.sessions {
            ported = ported.merge(sessions.routes(db));
        }
        match pilot.counters.map(|counters| counters.routes(db)) {
            Some(Ok(counters)) => ported = ported.merge(counters),
            Some(Err(error)) => tracing::error!(%error, "the counters are not mounted"),
            None => {}
        }
        // Last: they stand beside the reads.
        if let Some(writes) = pilot.partner_writes {
            ported = writes.beside(ported, db);
        }
    }
    let routes = guarded(
        as_next_sends(ported)
            .route("/api/rs/healthz", get(health::public_healthz))
            .fallback(async || not_here()),
    );
    // Around the router, not `Router::layer`: the guard decides which path the router sees.
    let public = from_fn_with_state(Arc::new(rules), guard).layer(routes);
    Ok(guarded(
        Router::new()
            .route("/healthz", get(health::healthz))
            .route("/readyz", get(health::readyz).with_state(db))
            .fallback_service(public),
    ))
}
