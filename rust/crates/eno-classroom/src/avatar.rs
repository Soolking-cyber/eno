//! `src/lib/classroom/avatar.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! What a teacher may save as a tutor. Every free text goes through the screen for teachers' own words, for the persona becomes what the
//! avatar says in a class.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::publish_guard::PublishBlockCode;
use eno_db::{Db, DbError, DbTime};
use eno_teachers::text_screen::teacher_text_refusal;
use js_compat::text::utf16_len;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::constants::AvatarLook;
use crate::library_avatars::library_avatar_by_id;
use crate::persona::{
    AVATAR_NAME_MAX, BEST_FOR_MAX, PERSONA_MAX, Traits, clean_text, parse_traits,
};
use crate::voices::voice_by_id;

const GREETING_MAX: usize = 200;
/// In UTF-16 units.
const BACKGROUND_ID_MAX: usize = 64;

/// The teacher behind a classroom.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ClassroomTeacher {
    pub id: String,
    pub profile_id: Uuid,
    pub full_name: String,
    pub photo_url: Option<String>,
    pub nationality: String,
    /// `live` or `hidden`; both are answered.
    pub status: String,
}

/// The one teacher profile of an account.
pub async fn teacher_for_classroom(
    db: &Db,
    profile_id: Uuid,
) -> Result<Option<ClassroomTeacher>, DbError> {
    let teacher = sqlx::query_as(
        r#"SELECT id, "profileId", "fullName", "photoUrl", nationality, status FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(db)
    .await?;
    Ok(teacher)
}

/// A checked form. In the fields with two `Option`s the outer `None` means that the request did not say: what is stored stays.
#[derive(Clone, Debug, PartialEq)]
pub struct AvatarInput<T = Traits> {
    pub name: String,
    /// Whom this tutor suits.
    pub best_for: String,
    /// A room the teacher uploaded; `Some(None)` is the room in `traits`. Whether it is this teacher's is for the route to check.
    pub background_id: Option<Option<String>>,
    /// Speak in the teacher's own voice. Whether that voice is ready is for the route to check.
    pub own_voice: Option<bool>,
    /// What a save writes for `own_voice`; the route fills it in.
    pub own_voice_id: Option<Option<String>>,
    pub persona: String,
    pub greeting: String,
    pub traits: T,
    pub voice: &'static str,
    pub look: AvatarLook,
    pub library_avatar_id: Option<&'static str>,
}

/// The form as it may be saved, or the code of the refusal. `custom_status` is that of the stored avatar: a teacher picks the 3D likeness
/// only once it is ready.
///
/// # Errors
/// `name_required`, `voice_invalid`, `look_invalid`, or what the screen says of a text.
pub fn validate_avatar(
    raw: &Map<String, Value>,
    custom_status: &str,
) -> Result<AvatarInput, &'static str> {
    let screen = |field: &str, text: &str| teacher_text_refusal(field, Some(text));
    validate_by(raw, custom_status, clean_text, screen, parse_traits)
}

fn validate_by<T>(
    raw: &Map<String, Value>,
    custom_status: &str,
    clean: impl Fn(&Value, usize) -> String,
    screen: impl Fn(&str, &str) -> Option<PublishBlockCode>,
    traits: impl FnOnce(&Value) -> T,
) -> Result<AvatarInput<T>, &'static str> {
    const NO_VOICE: &str = "voice_invalid";
    const NO_LOOK: &str = "look_invalid";
    let field = |name: &str| raw.get(name).unwrap_or(&Value::Null);
    // Cut first: the line breaks that are left become spaces.
    let one_line = |name: &str, max: usize| clean(field(name), max).replace('\n', " ");

    let name = one_line("name", AVATAR_NAME_MAX as usize);
    if name.is_empty() {
        return Err("name_required");
    }
    let persona = clean(field("persona"), PERSONA_MAX as usize);
    let greeting = one_line("greeting", GREETING_MAX);
    let best_for = one_line("bestFor", BEST_FOR_MAX as usize);
    let background_id = match raw.get("backgroundId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(id)) if (1..=BACKGROUND_ID_MAX).contains(&utf16_len(id)) => {
            Some(Some(id.clone()))
        }
        Some(_) => return Err(NO_LOOK),
    };
    let own_voice = match raw.get("ownVoice") {
        None => None,
        Some(Value::Bool(own)) => Some(*own),
        Some(_) => return Err(NO_VOICE),
    };
    let voice = field("voice").as_str().and_then(voice_by_id);
    let voice = voice.ok_or(NO_VOICE)?.id;
    // Only a text is a look: `["photo"]` is refused (decision 27).
    let look = field("look").as_str().and_then(AvatarLook::of);
    let look = look.ok_or(NO_LOOK)?;
    let library_avatar_id = match look {
        AvatarLook::Library => {
            let id = field("libraryAvatarId").as_str();
            Some(id.and_then(library_avatar_by_id).ok_or(NO_LOOK)?.id)
        }
        AvatarLook::Custom if custom_status != "ready" => return Err(NO_LOOK),
        AvatarLook::Photo | AvatarLook::Custom => None,
    };
    let texts = [
        ("headline", &name),
        ("headline", &best_for),
        ("bio", &persona),
        ("bio", &greeting),
    ];
    if let Some(code) = texts.iter().find_map(|(field, text)| screen(field, text)) {
        return Err(code.as_str());
    }
    Ok(AvatarInput {
        name,
        best_for,
        background_id,
        own_voice,
        own_voice_id: None,
        persona,
        greeting,
        traits: traits(field("traits")),
        voice,
        look,
        library_avatar_id,
    })
}

/// The columns a save writes. A `None` of the outer `Option` is a column to leave alone.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarColumns<'a, T = Traits> {
    pub name: &'a str,
    pub best_for: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_id: Option<Option<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_voice_id: Option<Option<&'a str>>,
    pub persona: &'a str,
    pub greeting: &'a str,
    pub traits: &'a T,
    pub voice: &'a str,
    pub look: &'static str,
    pub library_avatar_id: Option<&'a str>,
}

#[must_use]
pub fn avatar_data<T>(v: &AvatarInput<T>) -> AvatarColumns<'_, T> {
    AvatarColumns {
        name: &v.name,
        best_for: &v.best_for,
        background_id: v.background_id.as_ref().map(Option::as_deref),
        own_voice_id: v.own_voice_id.as_ref().map(Option::as_deref),
        persona: &v.persona,
        greeting: &v.greeting,
        traits: &v.traits,
        voice: v.voice,
        look: v.look.as_str(),
        library_avatar_id: v.library_avatar_id,
    }
}

/// `AVATAR_SELECT`: what the teacher's screen gets of a `ClassroomAvatar`, in this order.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct AvatarRow {
    pub id: String,
    pub name: String,
    pub best_for: String,
    pub background_id: Option<String>,
    pub own_voice_id: Option<String>,
    pub persona: String,
    pub greeting: String,
    /// As it is stored.
    pub traits: Value,
    pub voice: String,
    pub look: String,
    pub library_avatar_id: Option<String>,
    pub custom_status: String,
    pub photo_consent_at: Option<DbTime>,
    pub created_at: DbTime,
    pub updated_at: DbTime,
}

#[cfg(test)]
#[path = "avatar_tests.rs"]
mod tests;
