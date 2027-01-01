//! What changes an account as a whole or hands out all of it: a person or a business (`/api/profile/account-type`), the copy of everything eno
//! holds about a person (`/api/account/export`), and the deletion (`/api/account/delete`).
//!
//! ⛔ Behind a switch that names each of them, `ENO_RS_ACCOUNT=type,export,delete`; one that is not named is not here, and `eno-route.sh on`
//! refuses its group. None works with the login's rights of today: each needs its own first, and the deletion the keys in [`ERASING`] too.
//!
//! ⛔ A deletion that runs to its end without a part of what it needs leaves something of a person behind, and nobody looks for it again. So the
//! route is only here with every key; without the keys of Apple only where Next has none either.

use std::{collections::BTreeSet, sync::Arc};

use axum::{Router, middleware::map_response};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbTime};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_trust::push::BY_NEXT;

use crate::{
    own_reads::kept_by_nobody,
    uploads::{RENEW, days_left},
};

const SWITCH: &str = "ENO_RS_ACCOUNT";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 14] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "IDENTITY_GATE_ENFORCED",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "META_CAPI_TOKEN",
    "META_PIXEL_ID",
    "META_TEST_EVENT_CODE",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "NEXT_PUBLIC_META_PIXEL_ID",
    "NODE_ENV",
    "SIGN_IN_RECORD",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
    "IDENTITY_HASH_PEPPER",
];

/// The login of the deletion for the storage: it lists the private buckets and deletes in the public ones.
const FILES_KEY: &str = "ENO_RS_ERASURE_FILES_KEY";
/// The key that deletes a login at the auth server.
const LOGINS_KEY: &str = "SUPABASE_SECRET_KEY";
/// Only for the deletion.
const ERASING: [&str; 2] = [FILES_KEY, LOGINS_KEY];
/// Only for the deletion, and as Next has them: Apple's grants are taken back, those of a call's relay too, and the pages leave the search.
const ERASING_AS_NEXT: [&str; 14] = [
    "APPLE_SIWA_BUNDLE_ID",
    "APPLE_SIWA_KEY_ID",
    "APPLE_SIWA_PRIVATE_KEY",
    "APPLE_SIWA_SERVICES_ID",
    "APPLE_SIWA_TEAM_ID",
    "APPLE_TOKEN_ENC_KEY",
    "CF_TURN_KEY_API_TOKEN",
    "CF_TURN_KEY_ID",
    "GOOGLE_VERTEX_CREDENTIALS",
    "GOOGLE_VERTEX_PROJECT",
    "NEXT_PUBLIC_APPLE_SIGNIN",
    "VERTEX_SEARCH_DATASTORE_ID",
    "VERTEX_SEARCH_ENGINE_ID",
    "VERTEX_SEARCH_LOCATION",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Type,
    Export,
    Delete,
}

/// The steps the switch names. A word it does not know is an error: a step must not be missing because it was misspelt.
fn steps(switch: Option<&str>) -> Result<BTreeSet<Step>, String> {
    let words = switch.unwrap_or_default().split(',').map(str::trim);
    let words = words.filter(|word| !word.is_empty() && *word != "off");
    words
        .map(|word| match word {
            "type" => Ok(Step::Type),
            "export" => Ok(Step::Export),
            "delete" => Ok(Step::Delete),
            _ => Err(format!("{SWITCH} names of `type`, `export`, `delete`")),
        })
        .collect()
}

/// What these routes need beside the database.
pub struct AccountSteps {
    steps: BTreeSet<Step>,
    fetch: Fetch,
    bridge: Bridge,
    config: Config,
    /// With the settings of the deletion, which the other steps do not see.
    erasing: Option<(Config, Storage)>,
}

/// `None` while the switch names nothing.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn account_steps(var: impl Fn(&str) -> Option<String>) -> Result<Option<AccountSteps>, String> {
    let steps = steps(var(SWITCH).as_deref())?;
    if steps.is_empty() {
        return Ok(None);
    }
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let as_next = |names: &[&str]| {
        let mut values = Vec::new();
        for name in names {
            match var(name) {
                Some(value) => values.push(((*name).to_owned(), value)),
                None => tracing::warn!(name, "not set: right only if Next has none either"),
            }
        }
        values
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = as_next(&AS_NEXT);
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    EditionConfig::from_env(&var)?;
    // A push to the devices of the other side of a call leaves from Next.
    values.push((BY_NEXT.to_owned(), "true".to_owned()));
    let public = needed("NEXT_PUBLIC_SUPABASE_URL")?;
    // On a developer's machine the services are a stand-in at an address the client for the outside refuses.
    let here = var("ENO_RS_FAKE_SERVICES").map(|_| public.as_str());
    let erasing = if steps.contains(&Step::Delete) {
        let mut values = values.clone();
        values.extend(as_next(&ERASING_AS_NEXT));
        let [files, logins] = ERASING.map(needed);
        values.push((LOGINS_KEY.to_owned(), logins?));
        let files = files?;
        let storage = Storage::new(&public, here, &files);
        let storage = storage.map_err(|error| format!("{FILES_KEY}: {error}"))?;
        match days_left(FILES_KEY, &files, DbTime::now().millis())? {
            Some(days) if days < 0 => return Err(format!("{FILES_KEY} has ended")),
            Some(days) if days < RENEW => tracing::error!(days, "{FILES_KEY} ends soon"),
            _ => {}
        }
        Some((Config::new(values), storage))
    } else {
        None
    };
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(Some(AccountSteps {
        steps,
        fetch: match here {
            Some(address) => Fetch::inside(HangUp::Fails, &[address])?,
            None => Fetch::public()?,
        },
        bridge,
        config,
        erasing,
    }))
}

/// [`account_steps`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<AccountSteps> {
    account_steps(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the steps of an account are not mounted");
        None
    })
}

impl AccountSteps {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_account::routes::{delete, export, profile_account_type};

        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: Arc::new(self.config),
        };
        let mut all = Router::new();
        if self.steps.contains(&Step::Type) {
            all = all.merge(profile_account_type::routes().with_state(cx.clone()));
        }
        if self.steps.contains(&Step::Export) {
            all = all.merge(export::routes().with_state(cx.clone()));
        }
        if let Some((config, storage)) = self.erasing {
            all = all.merge(delete::routes().with_state(Cx {
                storage: Some(storage),
                config: Arc::new(config),
                ..cx
            }));
        }
        all.layer(map_response(kept_by_nobody))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_names_each_step() {
        let named = |switch: &str| steps(Some(switch)).map(|steps| steps.into_iter().collect());
        for (switch, expected) in [
            ("", vec![]),
            ("off", vec![]),
            ("type", vec![Step::Type]),
            (" delete , export ", vec![Step::Export, Step::Delete]),
            (
                "type,export,delete",
                vec![Step::Type, Step::Export, Step::Delete],
            ),
        ] {
            assert_eq!(named(switch), Ok(expected), "{switch}");
        }
        assert!(steps(None).unwrap().is_empty());
        for switch in ["on", "types", "type;export", "Delete"] {
            assert!(named(switch).unwrap_err().contains(SWITCH), "{switch}");
        }
    }

    #[test]
    fn the_deletion_wants_every_key() {
        let with = |switch: &'static str, missing: &'static str| {
            account_steps(move |name| match name {
                _ if name == missing => None,
                SWITCH => Some(switch.to_owned()),
                NEXT | "NEXT_PUBLIC_SUPABASE_URL" | "ENO_RS_FAKE_SERVICES" => {
                    Some("http://127.0.0.1:1".to_owned())
                }
                NEXT_SECRET => Some("0123456789".repeat(4)),
                "ADMIN_EMAILS" => Some("staff@example.com".to_owned()),
                "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
                "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" | FILES_KEY | LOGINS_KEY => {
                    Some("a key".to_owned())
                }
                _ => None,
            })
        };
        assert!(with("delete", "").unwrap().unwrap().erasing.is_some());
        for missing in ERASING {
            assert!(with("delete", missing).err().unwrap().contains(missing));
            let others = with("type,export", missing).unwrap().unwrap();
            assert!(others.erasing.is_none());
        }
        // Whoever only reads has no key of the deletion in its settings.
        let all = with("type,export,delete", "").unwrap().unwrap();
        assert!(all.config.get(LOGINS_KEY).is_none());
        assert!(all.erasing.unwrap().0.get(LOGINS_KEY).is_some());
        for missing in NEEDED.into_iter().chain([NEXT, NEXT_SECRET]) {
            assert!(with("type", missing).err().unwrap().contains(missing));
        }
        assert!(with("", "").unwrap().is_none());
    }
}
