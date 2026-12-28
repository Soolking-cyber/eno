//! `src/lib/teachers/photo-check.ts`; unit `shared:lib/teachers#5`, note `shared-lib_teachers-5.md`.
//!
//! Does a teacher's profile photo show a face? A model describes the picture in a few facts; the decision is made here, from those facts,
//! and it is lenient: only what is no photograph, shows no face, or shows young children alone is refused. ⛔ Nothing about the person is
//! asked: no identity, age, gender, origin or expression.
//!
//! The pixels are the work of the photo process (crate `eno-photos`), behind [`Pixels`].

#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use eno_ai::claude_first::{AiError, CallOpts, GenRequest, GoogleGenAI};
use eno_base::gemini_model::{FLASH_LITE_MODEL, GEMINI_MODEL};
use eno_base::teachers_photo_focus::HeadSpan;
use eno_photos::{PhotoError, Photos};
use js_compat::{base64, json as js_json};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::timeout;

/// Asked first: as accurate as the other for this, and faster.
pub const PHOTO_MODEL: &str = FLASH_LITE_MODEL;
const FIRST_LIMIT: Duration = Duration::from_secs(10);
const SECOND_LIMIT: Duration = Duration::from_secs(15);
/// Without an answer by then the second model starts beside the first.
const HEDGE: Duration = Duration::from_secs(4);
const ANSWER_TOKENS: u32 = 2048;
const ASK: &str = "Describe the image above by returning the JSON from your instructions.";

/// `PHOTO_CHECK_INSTRUCTION` and `PHOTO_CHECK_SCHEMA`.
#[derive(Deserialize)]
struct Question {
    instruction: String,
    schema: Value,
}

/// Compiled in, and a test reads it. `None` would mean that no photo can be checked, never a question without its instructions.
static QUESTION: LazyLock<Option<Question>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/teacher-photo-check.json"))
        .map_err(|error| tracing::error!(%error, "teacher-photo-check.json"))
        .ok()
});

/// Why a photo is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoReason {
    /// A drawing, a logo, a text.
    NotPhoto,
    /// Nobody's face, or only young children's.
    NoFace,
}

impl PhotoReason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotPhoto => "not_photo",
            Self::NoFace => "no_face",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PhotoVerdict {
    /// `head`, for the card's crop, decides nothing. `None` when the answer had no usable one.
    Ok {
        head: Option<HeadSpan>,
    },
    Refused(PhotoReason),
}

/// The decision, from the model's facts. `None` when they are not of the shape asked for: that is "could not check", never a refusal.
#[must_use]
pub fn photo_verdict(facts: &Value) -> Option<PhotoVerdict> {
    let flag = |name: &str| facts.as_object()?.get(name)?.as_bool();
    let (photograph, face) = (flag("photograph")?, flag("faceVisible")?);
    let only_children = flag("onlyYoungChildren")?;
    if !photograph {
        return Some(PhotoVerdict::Refused(PhotoReason::NotPhoto));
    }
    // A class of young children with nobody older in it does not show the teacher either.
    if !face || only_children {
        return Some(PhotoVerdict::Refused(PhotoReason::NoFace));
    }
    let place = |name: &str| facts.get(name)?.as_f64();
    let head = place("headTop")
        .zip(place("chin"))
        .map(|(top, chin)| HeadSpan { top, chin })
        .filter(|head| head.top >= 0.0 && head.chin > head.top && head.chin <= 100.0);
    Some(PhotoVerdict::Ok { head })
}

/// The picture as the model gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jpeg {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The photo process.
pub trait Pixels: Sync {
    /// `sharp(photo, { failOn: 'error', limitInputPixels: 40_000_000 }).rotate().resize(768, 768, { fit: 'inside', withoutEnlargement: true })
    /// .flatten({ background: '#ffffff' }).jpeg({ quality: 82 })`, without any metadata. An error, also for what is no image, is the text
    /// of the library.
    fn for_check(&self, photo: &[u8]) -> impl Future<Output = Result<Jpeg, PhotoError>> + Send;
}

impl Pixels for Photos {
    async fn for_check(&self, photo: &[u8]) -> Result<Jpeg, PhotoError> {
        let made = self.for_check(photo).await?;
        Ok(Jpeg {
            bytes: made.bytes,
            width: made.width,
            height: made.height,
        })
    }
}

/// Why one model gave no verdict.
#[derive(Clone, Debug)]
pub enum ReadError {
    Ai(AiError),
    /// `photo_check_unreadable_answer`
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checked {
    pub verdict: PhotoVerdict,
    /// The seat that answered, by its Gemini name also when Claude sat in it.
    pub model: &'static str,
}

/// One check by two models: the second starts when the first fails or has not answered within four seconds, and the first readable answer
/// wins.
///
/// # Errors
/// The failures of both, only when both failed.
pub async fn check_teacher_photo(ai: &GoogleGenAI, jpeg: &[u8]) -> Result<Checked, [ReadError; 2]> {
    let first = read(ai, jpeg, PHOTO_MODEL, FIRST_LIMIT);
    // Asks nobody before it is awaited.
    let second = read(ai, jpeg, GEMINI_MODEL, SECOND_LIMIT);
    tokio::pin!(first, second);
    match timeout(HEDGE, &mut first).await {
        Ok(Ok(checked)) => return Ok(checked),
        Ok(Err(one)) => return second.await.map_err(|two| [one, two]),
        Err(_) => {}
    }
    tokio::select! {
        biased;
        checked = &mut first => match checked {
            Ok(checked) => Ok(checked),
            Err(one) => second.await.map_err(|two| [one, two]),
        },
        checked = &mut second => match checked {
            Ok(checked) => Ok(checked),
            Err(two) => first.await.map_err(|one| [one, two]),
        },
    }
}

async fn read(
    ai: &GoogleGenAI,
    jpeg: &[u8],
    model: &'static str,
    limit: Duration,
) -> Result<Checked, ReadError> {
    let request = question(jpeg, model, limit).ok_or(ReadError::Unreadable)?;
    // Two different Claude models sit behind the two seats.
    let answer = if model == PHOTO_MODEL {
        ai.generate_content(&request, &CallOpts::default()).await
    } else {
        let ai = ai.as_second_reader();
        ai.generate_content(&request, &CallOpts::default()).await
    };
    let answer = answer.map_err(ReadError::Ai)?;
    let facts = js_json::parse(&answer.text).map_err(|_| ReadError::Unreadable)?;
    let verdict = photo_verdict(&facts).ok_or(ReadError::Unreadable)?;
    Ok(Checked { verdict, model })
}

fn question(jpeg: &[u8], model: &str, limit: Duration) -> Option<GenRequest> {
    let Question {
        instruction,
        schema,
    } = QUESTION.as_ref()?;
    let config = [
        ("systemInstruction", json!(instruction)),
        ("responseMimeType", json!("application/json")),
        ("responseSchema", schema.clone()),
        ("maxOutputTokens", json!(ANSWER_TOKENS)),
        ("thinkingConfig", json!({ "thinkingLevel": "LOW" })),
        (
            "httpOptions",
            json!({ "timeout": u64::try_from(limit.as_millis()).ok()?, "retryOptions": { "attempts": 1 } }),
        ),
    ];
    Some(GenRequest {
        model: model.to_owned(),
        contents: json!([{ "role": "user", "parts": [
            { "inlineData": { "mimeType": "image/jpeg", "data": base64::encode(jpeg) } },
            { "text": ASK },
        ] }]),
        config: Map::from_iter(config.map(|(name, value)| (name.to_owned(), value))),
    })
}

#[cfg(test)]
#[path = "photo_check_tests.rs"]
pub(crate) mod tests;
