//! The classroom, as far as a teacher sets it up: the tutors, "write with AI", the rooms behind them, the teacher's own voice, how a voice
//! sounds, and the face a session would start with.
//!
//! Behind a switch of its own, `ENO_RS_CLASSROOM=on`; without it the addresses are not here and `eno-route.sh on` refuses their groups. ⛔ The
//! voice lines are kept in memory, once for the process: a session finds the opening that `/api/classroom/face` had made, and a voice that
//! was deleted leaves them. So whatever speaks in a tutor's voice belongs to the same [`SessionVoice`] and is switched at the same time.
//!
//! Without the photo process, or the memory for it, only the upload of a room is away: `POST /api/classroom/backgrounds`.

use std::{fs, sync::Arc};

use axum::Router;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_classroom::{backgrounds_upload::PhotoProcess, session_voice::SessionVoice};
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;

use crate::uploads::photo_process;

const SWITCH: &str = "ENO_RS_CLASSROOM";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";

const NEEDED: [&str; 5] = [
    "ADMIN_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. Without the key of a service its part is away, as in Next: no face, no own
/// voice, no draft.
const AS_NEXT: [&str; 20] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "CLASSROOM_SPEECH_KEY",
    "CLASSROOM_SPEECH_URL",
    "CLASSROOM_STT_MODEL",
    "CLASSROOM_TTS_MODEL",
    "GEMINI_CREDENTIALS",
    "GEMINI_LOCATION",
    "GEMINI_PROJECT",
    "GOOGLE_VERTEX_CREDENTIALS",
    "GOOGLE_VERTEX_PROJECT",
    "NODE_ENV",
    "SONIOX_API_KEY",
    "SONIOX_REGION",
    "SPATIUS_API_KEY",
    "SPATIUS_APP_ID",
    "SPATIUS_CHILD_AGE",
    "SPATIUS_REGION",
    "SUPABASE_INTERNAL_FETCH",
];

/// What these routes need beside the database.
pub struct Classroom {
    photos: Option<PhotoProcess>,
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn classroom(var: impl Fn(&str) -> Option<String>) -> Result<Option<Classroom>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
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
    EditionConfig::from_env(&var)?;
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    let photos = photo_process(var("ENO_PHOTO_HELPER"), limit.as_deref())
        .inspect_err(|error| tracing::error!(%error, "the upload of rooms is not mounted"));
    Ok(Some(Classroom {
        photos: photos.ok().map(|photos| Arc::new(photos) as PhotoProcess),
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
    }))
}

/// [`classroom`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Classroom> {
    classroom(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the classroom is not mounted");
        None
    })
}

impl Classroom {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_classroom::routes::{
            avatar_persona_ai, avatar_photo, backgrounds, backgrounds_id, backgrounds_id_image,
            face, own_voice, own_voice_recording, own_voice_sample, own_voice_tutors, tutors,
            tutors_id, voices_id_sample,
        };

        let cx = Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        };
        let lines = SessionVoice::new(cx.clone());
        let all = Router::new()
            .merge(avatar_persona_ai::routes())
            .merge(avatar_photo::routes())
            .merge(backgrounds_id::routes())
            .merge(backgrounds_id_image::routes())
            .merge(face::routes(lines.clone()))
            .merge(own_voice::routes(lines.clone()))
            .merge(own_voice_recording::routes())
            .merge(own_voice_sample::routes())
            .merge(own_voice_tutors::routes())
            .merge(tutors::routes())
            .merge(tutors_id::routes())
            .merge(voices_id_sample::routes(lines));
        let rooms = match self.photos {
            Some(photos) => backgrounds::routes(photos),
            None => backgrounds::only_list(),
        };
        all.merge(rooms).with_state(cx)
    }
}
