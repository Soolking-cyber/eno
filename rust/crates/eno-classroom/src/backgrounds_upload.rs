//! `src/lib/classroom/backgrounds-upload.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! A room a teacher uploads for behind their tutors. Children see it, so ⛔ it is looked at before it is kept, by two models that both have
//! to agree, and no answer refuses it. What is looked at is what students see: the same crop is stored and checked.
//!
//! The pixels are the work of the photo process (libvips), behind [`RoomPixels`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use axum::body::Bytes;
use eno_ai::claude_first::{Ai, AiError, CallOpts, GenRequest};
use eno_base::gemini_model::{FLASH_LITE_MODEL, GEMINI_MODEL};
use eno_db::{BoxFuture, Db, DbError};
use eno_photos::{PhotoError, Photos};
use js_compat::{base64, json as js_json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::backgrounds::{
    Background, RoomSize, background_image, background_thumb, uploaded_room_url,
};
use crate::persona::parse_traits;

/// The call screen is a phone held upright.
pub const FULL: Size = Size {
    width: 1080,
    height: 1920,
};
const SMALLER: Size = Size {
    width: 720,
    height: 1280,
};
/// For the wizard and the cards.
pub const THUMB: Size = Size {
    width: 288,
    height: 512,
};
/// `fit: 'inside'` a square of 768.
const CHECK: Size = Size {
    width: 432,
    height: 768,
};
/// The table takes 1,048,576.
pub const MAX_IMAGE_BYTES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// What the photo process has to do. No answer carries metadata.
pub trait RoomPixels: Send + Sync {
    /// `sharp(photo, { failOn: 'error', limitInputPixels: 40_000_000 }).rotate().resize(size, { fit: 'cover', position: 'attention' })
    /// .flatten({ background: '#ffffff' }).png()`; small pictures are enlarged,
    /// but one longer than about 11 to 1 is refused.
    fn crop(&self, photo: Bytes, size: Size) -> BoxFuture<'_, Result<Bytes, PhotoError>>;
    /// `sharp(crop).resize(size).webp({ quality })`
    fn webp(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>>;
    /// `sharp(crop).resize(size).jpeg({ quality })`
    fn jpeg(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>>;
}

/// The smaller pictures have the shape of the crop, so "within" is all of it.
impl RoomPixels for Photos {
    fn crop(&self, photo: Bytes, size: Size) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        Box::pin(async move { Ok(self.cut_to(&photo, size.width, size.height).await?.into()) })
    }
    fn webp(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        let within = (size.width, size.height);
        Box::pin(async move { Ok(self.webp_within(&crop, within, quality).await?.into()) })
    }
    fn jpeg(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        let within = (size.width, size.height);
        Box::pin(async move { Ok(self.jpeg_within(&crop, within, quality).await?.into()) })
    }
}

pub type PhotoProcess = Arc<dyn RoomPixels>;

/// The picture to store, its small one, and the JPEG the check reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBackground {
    pub image: Bytes,
    pub thumb: Bytes,
    pub check: Bytes,
}

/// One crop, three pictures of it. A picture full of detail is written again with less quality, then smaller, until the table takes it.
///
/// # Errors
/// Refused when the bytes are no picture or no attempt was small enough (`background_too_detailed`); unavailable when nobody looked.
pub async fn prepare_background(
    photos: &PhotoProcess,
    bytes: Bytes,
) -> Result<PreparedBackground, PhotoError> {
    let crop = photos.crop(bytes, FULL).await?;
    let mut image = photos.webp(crop.clone(), FULL, 80).await?;
    for (size, quality) in [(FULL, 65), (FULL, 50), (FULL, 35), (SMALLER, 35)] {
        if image.len() <= MAX_IMAGE_BYTES {
            break;
        }
        image = photos.webp(crop.clone(), size, quality).await?;
    }
    if image.len() > MAX_IMAGE_BYTES {
        return Err(PhotoError::refused("background_too_detailed"));
    }
    let (thumb, check) = tokio::try_join!(
        photos.webp(crop.clone(), THUMB, 72),
        photos.jpeg(crop, CHECK, 82),
    )?;
    Ok(PreparedBackground {
        image,
        thumb,
        check,
    })
}

/// `ROOM_CHECK_INSTRUCTION`, `ASK` and `ROOM_CHECK_SCHEMA`.
#[derive(Deserialize)]
struct Question {
    instruction: String,
    ask: String,
    schema: Value,
}

/// Compiled in, and a test reads it. `None` would mean that no room can be checked, never a question without its instructions.
static QUESTION: LazyLock<Option<Question>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/classroom-room-check.json"))
        .map_err(|error| tracing::error!(%error, "classroom-room-check.json"))
        .ok()
});

/// Why a room is refused, the strictest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomReason {
    Unsafe,
    Person,
    PersonalDetails,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomVerdict {
    Ok,
    Refused(RoomReason),
}

/// The decision, from the model's facts. `None` when they are not of the shape asked for: the caller refuses.
#[must_use]
pub fn room_verdict(raw: &Value) -> Option<RoomVerdict> {
    let flag = |name: &str| raw.as_object()?.get(name)?.as_bool();
    let (person, harm, details) = (
        flag("anyPerson")?,
        flag("unsafe")?,
        flag("personalDetails")?,
    );
    let reasons = [
        (harm, RoomReason::Unsafe),
        (person, RoomReason::Person),
        (details, RoomReason::PersonalDetails),
    ];
    let found = reasons.into_iter().find(|(seen, _)| *seen);
    Some(found.map_or(RoomVerdict::Ok, |(_, reason)| RoomVerdict::Refused(reason)))
}

/// Ok only when all are, else the strictest refusal.
#[must_use]
pub fn both_agree(v: &[RoomVerdict]) -> RoomVerdict {
    let order = [
        RoomReason::Unsafe,
        RoomReason::Person,
        RoomReason::PersonalDetails,
    ];
    let refused = order.map(RoomVerdict::Refused);
    let found = refused.into_iter().find(|refusal| v.contains(refusal));
    found.unwrap_or(RoomVerdict::Ok)
}

/// Why there is no verdict.
#[derive(Clone, Debug)]
pub enum RoomCheckError {
    Ai(AiError),
    /// `room_check_unreadable_answer`
    Unreadable,
}

impl RoomCheckError {
    /// `error.name`, for the log.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Ai(error) => error.name(),
            Self::Unreadable => "SyntaxError",
        }
    }
}

/// ⛔ Both models decide: the room is kept only when both say ok, and one that does not answer means no verdict.
///
/// # Errors
/// The first failure of the two.
pub async fn check_room(ai: &Ai, jpeg: Bytes) -> Result<RoomVerdict, RoomCheckError> {
    // Two different Claude models sit behind the two seats.
    let second = ai.as_second_reader();
    let (one, two) = tokio::try_join!(
        read(ai, FLASH_LITE_MODEL, &jpeg),
        read(&second, GEMINI_MODEL, &jpeg),
    )?;
    Ok(both_agree(&[one, two]))
}

async fn read(ai: &Ai, model: &str, jpeg: &[u8]) -> Result<RoomVerdict, RoomCheckError> {
    let request = question(model, jpeg).ok_or(RoomCheckError::Unreadable)?;
    let answer = ai.generate_content(&request, &CallOpts::default()).await;
    let answer = answer.map_err(RoomCheckError::Ai)?;
    let facts = js_json::parse(&answer.text).map_err(|_| RoomCheckError::Unreadable)?;
    room_verdict(&facts).ok_or(RoomCheckError::Unreadable)
}

fn question(model: &str, jpeg: &[u8]) -> Option<GenRequest> {
    let Question {
        instruction,
        ask,
        schema,
    } = QUESTION.as_ref()?;
    let config = [
        ("systemInstruction", json!(instruction)),
        ("responseMimeType", json!("application/json")),
        ("responseSchema", schema.clone()),
        ("maxOutputTokens", json!(2_048)),
        ("thinkingConfig", json!({ "thinkingLevel": "LOW" })),
        // Once more after a rate limit, a 5xx or a time-out.
        (
            "httpOptions",
            json!({ "timeout": 12_000, "retryOptions": { "attempts": 2 } }),
        ),
    ];
    Some(GenRequest {
        model: model.to_owned(),
        contents: json!([{ "role": "user", "parts": [
            { "inlineData": { "mimeType": "image/jpeg", "data": base64::encode(jpeg) } },
            { "text": ask },
        ] }]),
        config: Map::from_iter(config.map(|(name, value)| (name.to_owned(), value))),
    })
}

/// The room a tutor shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    /// The one from the library, also when an uploaded one is shown.
    pub background: Background,
    pub background_url: Option<String>,
    pub background_thumb_url: Option<String>,
}

/// The uploaded room of a tutor while it is one of `ok`, else its room from the library.
#[must_use]
pub fn room_of(traits: &Value, background_id: Option<&str>, ok: &HashSet<String>) -> Room {
    let background = parse_traits(traits).background;
    let (background_url, background_thumb_url) = match shown(background_id, ok) {
        Some(id) => (
            Some(uploaded_room_url(id, RoomSize::Full)),
            Some(uploaded_room_url(id, RoomSize::Thumb)),
        ),
        None => (background_image(background), background_thumb(background)),
    };
    Room {
        background,
        background_url,
        background_thumb_url,
    }
}

/// The id while its room is still ok. One taken down is not handed back: the page would show a dead picture and send an id a save refuses.
pub(crate) fn shown<'a>(id: Option<&'a str>, ok: &HashSet<String>) -> Option<&'a str> {
    id.filter(|id| !id.is_empty() && ok.contains(*id))
}

/// Which of these uploaded rooms are still ok, in one query.
///
/// # Errors
/// The database did not answer.
pub async fn ok_room_ids(
    db: &Db,
    ids: impl IntoIterator<Item = Option<String>>,
) -> Result<HashSet<String>, DbError> {
    let ids = ids.into_iter().flatten().filter(|id| !id.is_empty());
    let wanted: HashSet<String> = ids.collect();
    if wanted.is_empty() {
        return Ok(wanted);
    }
    let ok: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomBackground" WHERE id = ANY($1) AND status = 'ok'"#,
    )
    .bind(Vec::from_iter(wanted))
    .fetch_all(db)
    .await?;
    Ok(HashSet::from_iter(ok))
}

#[cfg(test)]
#[path = "backgrounds_upload_tests.rs"]
mod tests;
