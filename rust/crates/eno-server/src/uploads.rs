//! What people upload: photos of a listing or a profile, and the clip of a listing.
//!
//! Turning a clip into MP4 stays with Next, with ffmpeg and its queue in memory: `/api/upload/video/transcode` reads who owns a clip from
//! the shared table, whoever wrote it there. The check of all photos by timer stays too: it is called past nginx, so no switch here would
//! move it.
//!
//! Without one of [`NEEDED`] none is mounted, and without the photo process, the memory for it or a model that reads photos no photo; `eno-route.sh on` then refuses
//! their groups.

use std::{fs, path::Path, sync::Arc};

use axum::Router;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbTime};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_photos::Photos;
use js_compat::base64;
use serde_json::Value;

const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
/// A login for the storage alone: it writes to the two buckets and is not the service key, which [`Storage`] refuses.
const FILES_KEY: &str = "ENO_RS_FILES_KEY";

/// Days before its end from which the log asks for a new one.
pub(crate) const RENEW: i64 = 30;

const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. The models read a photo of a listing before it is stored.
const AS_NEXT: [&str; 17] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "GEMINI_API_KEY",
    "GEMINI_CREDENTIALS",
    "GEMINI_LOCATION",
    "GEMINI_PROJECT",
    "GOOGLE_VERTEX_CREDENTIALS",
    "GOOGLE_VERTEX_PROJECT",
    "HIDDEN_DESK_OWNER_EMAILS",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_AI_ASSIST",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "PHOTO_RULES_WRITE",
    "SUPABASE_INTERNAL_FETCH",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

/// One of them must be there, or a photo of a listing would be stored without a look at it, with a warning in the log of the start alone.
const MODELS: [&str; 4] = [
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "GEMINI_PROJECT",
    "GOOGLE_VERTEX_PROJECT",
];

/// The forms in memory and two photo processes at their limit, beside everything else the service does.
const MEMORY: u64 = 2 << 30;

/// What these routes need beside the database.
pub struct Uploads {
    photos: Option<Photos>,
    storage: Storage,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// The error names the setting, never a value.
pub fn uploads(var: impl Fn(&str) -> Option<String>) -> Result<Uploads, String> {
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    EditionConfig::from_env(&var)?;
    let public = needed("NEXT_PUBLIC_SUPABASE_URL")?;
    // On a developer's machine the storage is a stand-in at an address the client for the outside refuses.
    let here = var("ENO_RS_FAKE_SERVICES").map(|_| public.as_str());
    let key = needed(FILES_KEY)?;
    let storage = Storage::new(&public, here, &key);
    let storage = storage.map_err(|error| format!("{FILES_KEY}: {error}"))?;
    if let Some(days) =
        days_left(FILES_KEY, &key, DbTime::now().millis())?.filter(|days| *days < RENEW)
    {
        tracing::error!(
            days,
            "{FILES_KEY} ends soon: scripts/rust-files-role.sql says how to renew it"
        );
    }
    let fetch = match here {
        Some(address) => Fetch::inside(HangUp::Fails, &[address])?,
        None => Fetch::public()?,
    };
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    let read = MODELS
        .iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()));
    let photos = read
        .then_some(())
        .ok_or_else(|| {
            format!(
                "no model reads photos: none of {} is set",
                MODELS.join(", ")
            )
        })
        .and_then(|()| photo_process(var("ENO_PHOTO_HELPER"), limit.as_deref()))
        .inspect_err(|error| tracing::error!(%error, "the upload of photos is not mounted"));
    Ok(Uploads {
        photos: photos.ok(),
        storage,
        fetch,
        bridge,
        config: Arc::new(config),
    })
}

/// How long the token is still good for. An error for one without an end; `None` for a key that is no token.
pub(crate) fn days_left(name: &str, key: &str, now: i64) -> Result<Option<i64>, String> {
    let claims = key.split('.').nth(1).map(base64::decode_lenient);
    let claims = claims.and_then(|claims| serde_json::from_slice::<Value>(&claims).ok());
    let Some(claims) = claims else {
        return Ok(None);
    };
    let end = claims.get("exp").and_then(Value::as_i64);
    let end = end.ok_or_else(|| format!("{name} has no end"))?;
    Ok(Some((end - now / 1000).div_euclid(86_400)))
}

/// `limit`: what the container may use, by the kernel's word. No file or `max` is no limit.
fn photo_process(named: Option<String>, limit: Option<&str>) -> Result<Photos, String> {
    let limit = limit.and_then(|limit| limit.trim().parse::<u64>().ok());
    if let Some(limit) = limit.filter(|limit| *limit < MEMORY) {
        return Err(format!("{limit} bytes of memory are less than {MEMORY}"));
    }
    let photos = match named {
        Some(program) => Path::new(&program)
            .is_file()
            .then(|| Photos::at(program.into())),
        None => Photos::installed(),
    };
    photos.ok_or_else(|| "there is no photo process".to_owned())
}

/// [`uploads`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Uploads> {
    uploads(var)
        .inspect_err(|error| tracing::error!(%error, "the uploads are not mounted"))
        .ok()
}

impl Uploads {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_account::routes::{upload, upload_video_complete, upload_video_sign};

        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: Some(self.storage),
            config: self.config,
        };
        let clips = upload_video_sign::routes().merge(upload_video_complete::routes());
        let all = match self.photos {
            Some(photos) => clips.merge(upload::routes(photos.clone(), photos.for_guests())),
            None => clips,
        };
        all.with_state(cx)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{days_left, photo_process};

    #[test]
    fn the_key_of_the_storage_has_an_end() {
        let key =
            |claims: &str| format!("h.{}.s", js_compat::base64::encode_url(claims.as_bytes()));
        let now = 1_800_000_000;
        let left = |end: i64| days_left("KEY", &key(&format!(r#"{{"exp":{end}}}"#)), now * 1000);
        assert_eq!(left(now + 30 * 86_400), Ok(Some(30)));
        assert_eq!(left(now + 30 * 86_400 - 1), Ok(Some(29)));
        assert_eq!(left(now - 1), Ok(Some(-1)));
        assert!(days_left("KEY", &key(r#"{"role":"eno_rust_files"}"#), 0).is_err());
        assert_eq!(days_left("KEY", "files", 0), Ok(None));
    }

    #[test]
    fn photos_need_their_program_and_two_gigabytes() {
        let program = || Some(std::env::current_exe().unwrap().display().to_string());
        for limit in [None, Some("max\n"), Some("2147483648\n")] {
            assert!(photo_process(program(), limit).is_ok(), "{limit:?}");
        }
        assert!(photo_process(program(), Some("1073741824\n")).is_err());
        assert!(photo_process(Some("/no/such/program".to_owned()), None).is_err());
        assert!(photo_process(None, None).is_err());
    }
}
