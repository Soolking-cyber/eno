//! Who a seller is: the identity check of a person and the papers of a business (`/api/seller/identity/…`, `/api/seller/verification…`). They
//! take and file; what is decided about them stays with the staff's routes.
//!
//! Behind a switch of its own, `ENO_RS_SELLER_IDENTITY=on`; without it the addresses are not here and `eno-route.sh on` refuses their groups.
//! Next and Rust share the challenges, the limits and the rows, so each group can move alone.
//!
//! Filing an identity needs [`PEPPER`], the same as Next's, or one person would have two hashes. The two uploads need [`FILES_KEY`], and the
//! photo also the photo process and its memory. Without them only those addresses are away.

use std::{fs, sync::Arc};

use axum::{Router, middleware::map_response};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::{Fetch, storage::Storage};
use eno_photos::Photos;
use eno_trust::push::BY_NEXT;

use crate::{own_reads::kept_by_nobody, teachers::private_files, uploads::photo_process};

const SWITCH: &str = "ENO_RS_SELLER_IDENTITY";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
const PEPPER: &str = "IDENTITY_HASH_PEPPER";
/// A login for the storage that adds to the bucket of these papers and does nothing else (`scripts/rust-identity-files-role.sql`).
const FILES_KEY: &str = "ENO_RS_IDENTITY_FILES_KEY";
const FILES_ROLE: &str = "eno_rust_identity_files";
const FILES_SCRIPT: &str = "scripts/rust-identity-files-role.sql";

const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. `PERSON_BEFORE_BUSINESS` decides whether a business waits for its person.
const AS_NEXT: [&str; 9] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "IDENTITY_GATE_ENFORCED",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "NODE_ENV",
    "PERSON_BEFORE_BUSINESS",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

/// What these routes need beside the database.
pub struct SellerIdentity {
    photos: Option<Photos>,
    files: Option<Storage>,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn seller_identity(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<SellerIdentity>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
    }
    let given = |name: &str| var(name).filter(|value| !value.is_empty());
    let needed = |name: &str| given(name).ok_or_else(|| format!("{name} is not set"));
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
    match given(PEPPER) {
        Some(pepper) => values.push((PEPPER.to_owned(), pepper)),
        None => tracing::error!("{PEPPER} is not set: filing an identity is not mounted"),
    }
    values.push((BY_NEXT.to_owned(), "true".to_owned()));
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    let photos = photo_process(var("ENO_PHOTO_HELPER"), limit.as_deref())
        .inspect_err(|error| tracing::error!(%error, "the photos of an identity are not mounted"));
    let files = private_files(&var, FILES_KEY, FILES_ROLE, FILES_SCRIPT)
        .inspect_err(|error| tracing::error!(%error, "the papers of sellers are not mounted"));
    Ok(Some(SellerIdentity {
        photos: photos.ok(),
        files: files.ok(),
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
    }))
}

/// [`seller_identity`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<SellerIdentity> {
    seller_identity(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the identity of sellers is not mounted");
        None
    })
}

impl SellerIdentity {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_account::routes::{
            seller_identity_challenge, seller_identity_documents, seller_identity_status,
            seller_identity_submit, seller_verification, seller_verification_documents,
        };

        let mut all = Router::new()
            .merge(seller_identity_status::routes())
            .merge(seller_identity_challenge::routes())
            .merge(seller_verification::routes());
        if self.config.get(PEPPER).is_some() {
            all = all.merge(seller_identity_submit::routes());
        }
        if self.files.is_some() {
            all = all.merge(seller_verification_documents::routes());
            if let Some(photos) = self.photos {
                all = all.merge(seller_identity_documents::routes(photos));
            }
        }
        all.layer(map_response(kept_by_nobody)).with_state(Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: self.files,
            config: self.config,
        })
    }
}
