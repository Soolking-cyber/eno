//! What a model does for a person: the shopping chat, a description made better, a photo to a listing's fields, a photo to a search.
//!
//! Each pays for a model, so its limits are strict: they are in the database and one with those of Next. A session stays with Next, as for
//! [`crate::own_reads`].
//!
//! Without one of [`NEEDED`] or without a model none is mounted, and without the photo process none that takes a photo; `eno-route.sh on`
//! then refuses their groups.

use std::{fs, sync::Arc};

use axum::Router;
use eno_ai::{claude_first::AiEnv, gemini::GeminiClients, translate::Translator};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_photos::Photos;

use crate::uploads::{MODELS, photo_process};

const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

/// Without one of these everybody would be a guest, or the chat would show listings that this site does not have.
const NEEDED: [&str; 3] = [
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. The models, the translators of the chat's own sentences, and the search index
/// it asks first.
const AS_NEXT: [&str; 18] = [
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
    "GOOGLE_VERTEX_CREDENTIALS",
    "GOOGLE_VERTEX_PROJECT",
    "MT_CHAT_URL",
    "MT_LOCAL_URL",
    "SUPABASE_INTERNAL_FETCH",
    "VERTEX_SEARCH_DATASTORE_ID",
    "VERTEX_SEARCH_ENGINE_ID",
    "VERTEX_SEARCH_LOCATION",
];

/// What these routes need beside the database.
pub struct AiHelpers {
    photos: Option<Photos>,
    edition: EditionConfig,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// The error names the setting, never a value.
pub fn ai_helpers(var: impl Fn(&str) -> Option<String>) -> Result<AiHelpers, String> {
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    // From the environment itself: `Config` takes an empty list of desks for none, Next for a reason to refuse every listing.
    let edition = EditionConfig::from_env(&var)?;
    if edition.hidden_desk_emails.is_empty() {
        return Err("HIDDEN_DESK_OWNER_EMAILS names nobody".to_owned());
    }
    // Next says so to everybody who asks. Here it is a mistake in the settings, and Next goes on answering.
    if !MODELS.iter().any(|name| needed(name).is_ok()) {
        return Err(format!("no model: none of {} is set", MODELS.join(", ")));
    }
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    let photos = photo_process(var("ENO_PHOTO_HELPER"), limit.as_deref()).inspect_err(
        |error| tracing::error!(%error, "the helpers that take a photo are not mounted"),
    );
    Ok(AiHelpers {
        photos: photos.ok(),
        edition,
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
    })
}

/// [`ai_helpers`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<AiHelpers> {
    ai_helpers(var)
        .inspect_err(|error| tracing::error!(%error, "the AI helpers are not mounted"))
        .ok()
}

impl AiHelpers {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_concierge::routes::{ai_classify, ai_concierge, ai_rephrase, ai_visual_search};

        let clients = Arc::new(GeminiClients::new(AiEnv::new(self.config.clone())));
        // A provider that another route has benched is asked by none.
        let translator = Translator::shared(db.clone(), &self.config);
        let scope = EditionScope::new(db.clone(), &self.edition);
        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        };
        let mut all = ai_concierge::routes(scope, clients.clone(), translator)
            .merge(ai_rephrase::routes(clients.clone()));
        if let Some(photos) = self.photos {
            let for_guests = photos.clone().for_guests();
            all = all
                .merge(ai_visual_search::routes(photos.clone(), clients.clone()))
                .merge(ai_classify::routes(photos, for_guests, clients));
        }
        all.with_state(cx)
    }
}
