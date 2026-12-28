//! What a signed-in person reads about themselves: the bell, the inbox and its number, the account, the dashboard, the saved listings.
//!
//! They only read. What the same addresses write stays with Next, and so does a session: who asks is said by `eno_session::admin::Caller`,
//! once for each request. Of a person nothing stays in memory but that the
//! session was still on, for half a minute, and every answer names itself private.
//!
//! Without one of [`NEEDED`] none is mounted, and then `eno-route.sh on` refuses their groups.

use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, header},
    middleware::map_response,
    response::Response,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;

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
const AS_NEXT: [&str; 8] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "ITINERARY_THREADS_ENABLED",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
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
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(OwnReads {
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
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
        use eno_account::routes::{dashboard, me, notifications};
        use eno_chat::routes::{conversations, conversations_unread};
        use eno_listings::routes::saved_listings;

        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        };
        Router::new()
            .merge(notifications::reads())
            .merge(conversations::reads())
            .merge(conversations_unread::routes())
            .merge(me::routes())
            .merge(dashboard::routes())
            .merge(saved_listings::reads())
            .layer(map_response(kept_by_nobody))
            .with_state(cx)
    }
}

/// Refusals and failures too. Where Next names nothing this is more than it sends.
async fn kept_by_nobody(mut answer: Response) -> Response {
    let private = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, private);
    answer
}
