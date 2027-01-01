//! What a partner's API key changes at `/api/v1`: its listings, one by one, many at once or as a whole catalogue, photos, the shop, webhooks.
//!
//! ⛔ Behind a switch of its own, `ENO_RS_PARTNER_WRITES=on`, beside that of the reads: these write the table of listings itself, which the login
//! of this service may not do before its rights are extended, and what follows a change leaves from here: the search index, the shop's webhooks,
//! the posts to our own channels, the models that read a new listing. A setting that Next has and this service lacks would leave a part of that
//! out without a word, so each is named in the log at the start. Without the switch none is mounted, and `eno-route.sh on` refuses their groups.
//!
//! An access token is handed on to Next, as with the reads: it is signed with a key that this service does not have.

use std::{fs, sync::Arc};

use axum::{Router, http::Method, middleware::from_fn};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbTime};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_photos::Photos;
use eno_trust::push::BY_NEXT;

use crate::{
    beside::{Taken, beside},
    to_next::all_but_keys,
    uploads::{RENEW, days_left, photo_process},
};

const SWITCH: &str = "ENO_RS_PARTNER_WRITES";
/// The switch of the reads. Their routes have most of these addresses, and the writes stand beside them.
const READS: &str = "ENO_RS_PARTNER_KEYS";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
/// The storage login of the uploads: photos, and pictures that a catalogue names elsewhere, are stored with it. ⛔ It deletes no photo, and a clip
/// only within two hours of its upload (`scripts/rust-files-role.sql`). A picture that no listing took keeps its tombstone for the sweep, and an
/// older clip that a partner took out waits for `video-gc`; both jobs must run with a login that may delete.
const FILES_KEY: &str = "ENO_RS_FILES_KEY";

const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 36] = [
    // The models that read a listing, and the translators.
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "AZURE_TRANSLATOR_ENDPOINT",
    "AZURE_TRANSLATOR_KEY",
    "AZURE_TRANSLATOR_REGION",
    "GEMINI_API_KEY",
    "GEMINI_CREDENTIALS",
    "GEMINI_LOCATION",
    "GEMINI_PROJECT",
    "MT_CHAT_URL",
    "MT_LOCAL_URL",
    "NEXT_PUBLIC_AI_ASSIST",
    "TYPESAFE_API_KEY",
    // The search index.
    "GOOGLE_VERTEX_CREDENTIALS",
    "GOOGLE_VERTEX_PROJECT",
    "VERTEX_SEARCH_DATASTORE_ID",
    "VERTEX_SEARCH_ENGINE_ID",
    "VERTEX_SEARCH_LOCATION",
    // Our own channels, and what Meta hears of a new listing.
    "FB_PAGE_ID",
    "FB_PAGE_TOKEN",
    "META_CAPI_TOKEN",
    "META_PIXEL_ID",
    "META_TEST_EVENT_CODE",
    "NEXT_PUBLIC_META_PIXEL_ID",
    "TELEGRAM_BOT_TOKEN",
    "TELEGRAM_CHAT_ID",
    // The rules.
    "HIDDEN_DESK_OWNER_EMAILS",
    "IDENTITY_GATE_ENFORCED",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "NODE_ENV",
    "PHOTO_RULES_WRITE",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

/// The reads have these addresses already: `bulk` and `sync` to hand a GET on.
const TAKEN: Taken = &[
    ("/api/v1/listings", Method::POST),
    ("/api/v1/listings/bulk", Method::POST),
    ("/api/v1/listings/sync", Method::POST),
    ("/api/v1/listings/{id}", Method::PATCH),
    ("/api/v1/listings/{id}", Method::DELETE),
    ("/api/v1/shop", Method::PATCH),
    ("/api/v1/webhooks", Method::POST),
];

/// What these routes need beside the database.
pub struct PartnerWrites {
    photos: Photos,
    storage: Storage,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// The name of a setting that is missing or cannot be used, never a value.
pub fn partner_writes(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<PartnerWrites>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
    }
    if var(READS).as_deref() != Some("on") {
        return Err(format!("{READS} is not on"));
    }
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    // An empty list of desks would mean that eno has none, and one of theirs could be posted and shown.
    if EditionConfig::from_env(&var)?.hidden_desk_emails.is_empty() {
        return Err("HIDDEN_DESK_OWNER_EMAILS names nobody".to_owned());
    }
    let public = needed("NEXT_PUBLIC_SUPABASE_URL")?;
    // On a developer's machine the storage is a stand-in at an address the client for the outside refuses.
    let here = var("ENO_RS_FAKE_SERVICES").map(|_| public.as_str());
    let key = needed(FILES_KEY)?;
    let storage = Storage::new(&public, here, &key);
    let storage = storage.map_err(|error| format!("{FILES_KEY}: {error}"))?;
    let left = days_left(FILES_KEY, &key, DbTime::now().millis())?;
    if let Some(days) = left.filter(|days| *days < RENEW) {
        tracing::error!(days, "{FILES_KEY} ends soon");
    }
    let fetch = match here {
        Some(address) => Fetch::inside(HangUp::Fails, &[address])?,
        None => Fetch::public()?,
    };
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    // For the photos sent here. The import and the checks after a change find the same process by themselves, and would only go without one.
    let photos = photo_process(var("ENO_PHOTO_HELPER"), limit.as_deref())?;
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    values.push((BY_NEXT.to_owned(), "true".to_owned()));
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(Some(PartnerWrites {
        photos,
        storage,
        fetch,
        bridge,
        config: Arc::new(config),
    }))
}

/// [`partner_writes`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<PartnerWrites> {
    partner_writes(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the writes of partners are not mounted");
        None
    })
}

impl PartnerWrites {
    /// `ported`, which has the reads, with these beside it.
    pub(crate) fn beside(self, ported: Router, db: &Db) -> Router {
        use eno_partner::routes::{
            v1_listings, v1_listings_bulk, v1_listings_id, v1_listings_id_confirm,
            v1_listings_id_status, v1_listings_sync, v1_media, v1_shop, v1_webhooks,
            v1_webhooks_id,
        };

        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: Some(self.storage),
            config: self.config,
        };
        let own = Router::new()
            .merge(v1_listings_id_confirm::routes())
            .merge(v1_listings_id_status::routes())
            .merge(v1_media::routes(self.photos))
            .merge(v1_webhooks_id::routes())
            .layer(from_fn(all_but_keys))
            .with_state(cx.clone());
        let shared = Router::new()
            .merge(v1_listings::routes())
            .merge(v1_listings_bulk::routes())
            .merge(v1_listings_id::routes())
            .merge(v1_listings_sync::routes())
            .merge(v1_shop::routes())
            .merge(v1_webhooks::routes())
            .layer(from_fn(all_but_keys))
            .with_state(cx);
        beside(ported.merge(own), shared, TAKEN)
    }
}
