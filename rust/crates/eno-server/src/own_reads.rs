//! What a signed-in person reads about themselves: the bell, the inbox and its number, the account, the dashboard, the saved listings. And the
//! first of what they write: saving a listing or a search, the devices that get notices, the language, the bell, the price alerts, a word to eno, the choice in the cookie card, a chat but
//! not its beginning, a report.
//!
//! A session stays with Next: who asks is said by `eno_session::admin::Caller`, once for each request. Of a person nothing stays in memory
//! but that the session was still on, for half a minute, and every answer names itself private. What a write sets off on a person's devices
//! leaves from Next too, handed over once (`eno_trust::push::BY_NEXT`).
//!
//! Without one of [`NEEDED`] none is mounted, and then `eno-route.sh on` refuses their groups. An address that both reads and writes is here
//! with both; its groups in routes.toml say which of them comes here.

use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, header},
    middleware::map_response,
    response::Response,
    routing::get,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_calls::routes::config::{RELAY_OF_NEXT, RELAYS};
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::{Fetch, storage::Storage};
use eno_trust::{push::BY_NEXT, user_blocks::blocking_on};

use crate::{
    calls, teachers,
    to_next::{is_to_next, to_next},
};

const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

/// Without one of these an answer would be wrong, or everybody a guest.
const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 9] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "ITINERARY_THREADS_ENABLED",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "NODE_ENV",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
    "VISA_THREADS_ENABLED",
];

/// What these routes need beside the database.
pub struct OwnReads {
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
    /// `config` with the settings of models and translators: for what saves a listing.
    saving: Arc<Config>,
    /// The private files of teachers. For their routes alone.
    files: Option<Storage>,
    /// What a call needs. For its routes alone.
    relay: Option<calls::Relay>,
}

/// The error names the setting, never a value.
pub fn own_reads(var: impl Fn(&str) -> Option<String>) -> Result<OwnReads, String> {
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    // `Config` takes an empty list of desks for none, Next for a list of nobody.
    if EditionConfig::from_env(&var)?.hidden_desk_emails.is_empty() {
        return Err("HIDDEN_DESK_OWNER_EMAILS names nobody".to_owned());
    }
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    values.push((BY_NEXT.to_owned(), "true".to_owned()));
    if let Some(relay) = var(RELAY_OF_NEXT).filter(|relay| RELAYS.contains(&relay.as_str())) {
        values.push((RELAY_OF_NEXT.to_owned(), relay));
    }
    let relay = calls::relay_or_none(&var, &values);
    let models = crate::SETTINGS
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), var(name)?)));
    let saving = Config::new(values.iter().cloned().chain(models).collect::<Vec<_>>());
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(OwnReads {
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
        relay,
        saving: Arc::new(saving),
        files: teachers::files_or_none(var),
    })
}

/// [`own_reads`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<OwnReads> {
    own_reads(var)
        .inspect_err(
            |error| tracing::error!(%error, "the reads of signed-in people are not mounted"),
        )
        .ok()
}

impl OwnReads {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_account::routes::{
            account, business_intake, consent, dashboard, feedback, me, notifications,
            notifications_id, notifications_read, profile, profile_digest_prefs, profile_locale,
            profile_reminder_prefs, push_native_subscribe, push_native_unsubscribe, push_subscribe,
            push_subscription, push_unsubscribe, seller,
        };
        use eno_chat::routes::{
            conversations, conversations_id, conversations_id_messages,
            conversations_id_messages_mid, conversations_id_offer, conversations_id_sale_question,
            conversations_id_typing, conversations_unread, disputes, disputes_id,
            disputes_id_messages, disputes_id_withdraw, messages_id_reactions, report,
            report_appeal, reports_id_supplement,
        };
        use eno_listings::routes::{
            availability_skip, handle, handle_check, own_takedown, saved_listings,
            saved_listings_price_alerts, saved_searches, saved_searches_id,
        };

        // Anywhere else it answers 204 and records nothing, and a choice that nobody recorded cannot be made good.
        let live = self.config.get("NODE_ENV") == Some("production");
        let consent = if live {
            consent::routes()
        } else {
            tracing::error!("NODE_ENV is not `production`: /api/consent is not mounted");
            Router::new()
        };
        let calls_on = if self.config.get(RELAY_OF_NEXT).is_some() {
            eno_calls::routes::config::routes()
        } else {
            tracing::error!(
                "{RELAY_OF_NEXT} is not one of {RELAYS:?}: /api/calls/config is not mounted"
            );
            Router::new()
        };
        // As Next was built. Without the gate the answer is that nobody has blocked anybody, and every page would show those shops again.
        let blocks = if blocking_on(&self.config) {
            eno_calls::routes::blocks::ids(to_next)
        } else {
            // `eno-route.sh on` refuses the group then, and one that is on already goes on to Next.
            tracing::error!("no `ugc-safety` in the review gates: /api/blocks is left to Next");
            Router::new().route("/api/blocks", get(async move || to_next()))
        };
        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        };
        let calls = match self.relay {
            Some(relay) => calls::routes(relay, &cx),
            None => Router::new(),
        };
        // The browser agent's tools save listings as the MCP server does.
        let webmcp = eno_agents::routes::webmcp::routes().with_state(Cx {
            config: self.saving,
            ..cx.clone()
        });
        let teachers = teachers::routes(self.files.as_ref()).with_state(Cx {
            storage: self.files,
            ..cx.clone()
        });
        // Next takes the events, so nothing is counted in this one.
        let ads = Arc::new(eno_ads::stats::AdStats::new(cx.db.clone()));
        Router::new()
            .merge(eno_ads::routes::mine::routes(ads))
            .merge(notifications::routes())
            .merge(notifications_id::routes())
            .merge(notifications_read::routes())
            .merge(conversations::routes(to_next))
            .merge(conversations_unread::routes())
            .merge(me::routes())
            .merge(account::routes())
            .merge(dashboard::routes())
            .merge(availability_skip::routes())
            .merge(saved_listings::routes())
            .merge(saved_listings_price_alerts::routes())
            .merge(saved_searches::routes(to_next))
            .merge(saved_searches_id::routes(to_next))
            .merge(profile_digest_prefs::routes(to_next))
            .merge(profile_reminder_prefs::routes(to_next))
            .merge(profile_locale::routes(to_next))
            .merge(profile::routes(to_next))
            .merge(seller::routes(to_next))
            .merge(handle::routes(to_next))
            .merge(handle_check::routes(to_next))
            .merge(own_takedown::routes(to_next))
            .merge(push_subscribe::routes(to_next))
            .merge(push_unsubscribe::routes(to_next))
            .merge(push_subscription::routes(to_next))
            .merge(push_native_subscribe::routes(to_next))
            .merge(push_native_unsubscribe::routes(to_next))
            .merge(feedback::posts())
            // The form of ucp.eno.vn: it asks for no session, only for the table that the line above writes.
            .merge(business_intake::routes())
            .merge(conversations_id::routes(to_next))
            .merge(conversations_id_messages::routes(to_next))
            .merge(conversations_id_messages_mid::routes())
            .merge(messages_id_reactions::routes())
            .merge(conversations_id_offer::routes())
            .merge(conversations_id_typing::routes())
            .merge(conversations_id_sale_question::routes(to_next))
            .merge(eno_concierge::routes::config::answers(to_next))
            .merge(eno_imports::routes::listings_id_goplus_link::for_most(
                to_next,
            ))
            .merge(report::routes())
            .merge(report_appeal::routes())
            .merge(reports_id_supplement::routes())
            .merge(disputes::routes(to_next))
            .merge(disputes_id::routes(to_next))
            .merge(disputes_id_messages::routes(to_next))
            .merge(disputes_id_withdraw::routes(to_next))
            .merge(blocks)
            .merge(consent)
            .merge(calls_on)
            .layer(map_response(kept_by_nobody))
            .with_state(cx)
            .merge(teachers)
            .merge(calls)
            .merge(webmcp)
            .layer(map_response(kept_by_nobody))
    }
}

/// Refusals and failures too. Where Next names nothing this is more than it sends. Not what is handed on: nginx would keep this header beside
/// that of Next.
pub(crate) async fn kept_by_nobody(mut answer: Response) -> Response {
    if is_to_next(&answer) {
        return answer;
    }
    let private = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, private);
    answer
}
