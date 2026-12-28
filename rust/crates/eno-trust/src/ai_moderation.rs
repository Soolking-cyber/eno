//! `src/lib/ai-moderation.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! After a listing is published, Claude or Gemini reads its words and photos for what Vietnamese law prohibits. A sure hit is hidden,
//! reported to the admins and told to the seller; trust moves only when an admin confirms it. Any failure leaves the listing alone. The ad
//! review asks [`moderate_listing`] too, and refuses on `None` itself.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use axum::body::Bytes;
use eno_ai::claude_first::{Ai, CallOpts, GenRequest, GenResponse};
use eno_base::gemini_model::{GEMINI_MODEL, quick_thinking};
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::cx::Cx;
use eno_core::listing_surfaces::refresh_listing_surfaces;
use eno_db::{Db, DbError, DbTime, cuid};
use eno_fetch::{Bounds, Call, Fetch, Redirects};
use eno_photos::{PhotoError, Photos};
use js_compat::{base64, json as js_json, number, text, value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The client of `getGemini()`. `listing_photo_check.rs` knows it by this name.
pub type AiClient = Ai;

const MOST_PHOTOS: usize = 4;
/// Our own store answers without a redirect. The byte limit is new: the TypeScript reads a photo of any size.
const PHOTO: Bounds = Bounds::new(Duration::from_secs(8), 25 * 1024 * 1024);
const HOPS: usize = 3;
const ANSWER_TOKENS: u32 = 256;
/// Only a sure hit hides a listing; anything softer is left to the word list and to reports.
const HOLD_CONFIDENCE: f64 = 0.85;
/// `PHOTO_HELD_NOTE` of `listing-photo-hold.ts`.
const PHOTO_HELD_NOTE: &str = "photo:held";

/// The instructions around what the seller wrote.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prompt {
    before_extra: String,
    before_title: String,
    before_description: String,
}

/// Compiled in, and a test reads it. `None` would mean no question at all, never one without its instructions.
static PROMPT: LazyLock<Option<Prompt>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/moderation-prompt.json"))
        .map_err(|error| tracing::error!(%error, "moderation-prompt.json"))
        .ok()
});

/// The photo process.
pub trait Pixels: Sync {
    /// `sharp(photo, { limitInputPixels: 50_000_000 }).rotate().resize({ width: 512, height: 512, fit: 'inside', withoutEnlargement: true })
    /// .jpeg({ quality: 80 })`. An error is the text of the library.
    fn thumbnail(&self, photo: &[u8]) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;
}

impl Pixels for Photos {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        self.small_jpeg(photo, 512).await
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ModerationInput<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub image_urls: &'a [String],
    /// Photos the caller holds already: judged as they are, never fetched again.
    pub image_buffers: &'a [Bytes],
    /// More prohibited categories, one a line.
    pub extra_categories: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModerationResult {
    pub prohibited: bool,
    pub category: String,
    pub confidence: f64,
    pub reason: String,
    /// How many photos the model was shown. An unreadable one is left out, so a caller that must judge the picture refuses at 0.
    pub images: u32,
}

/// Whether this seller's listing is worth the paid call: always, but one in twenty of the sellers who earned trust. `roll` is a random
/// number from 0 up to 1.
#[must_use]
pub fn should_ai_moderate(trust_tier: &str, roll: f64) -> bool {
    !matches!(trust_tier, "trusted" | "exceptional") || roll < 0.05
}

/// Without a random number everybody is moderated.
fn roll() -> f64 {
    // 53 bits, as `Math.random()`.
    getrandom::u64().map_or(0.0, |bits| (bits >> 11) as f64 / (1_u64 << 53) as f64)
}

/// Left out where there is none, as a photo that does not load: the words are judged all the same. Who needs the photo to be seen asks
/// [`ModerationResult::images`].
async fn small(pixels: &impl Pixels, photo: &[u8]) -> Option<Vec<u8>> {
    let made = pixels.thumbnail(photo).await;
    if let Err(PhotoError::Unavailable(error)) = &made {
        tracing::error!(
            error,
            "[ai-moderation] a photo was not looked at (fail-open)"
        );
    }
    made.ok()
}

async fn photos(fetch: &Fetch, pixels: &impl Pixels, i: &ModerationInput<'_>) -> Vec<Value> {
    let part = |jpeg: Vec<u8>| json!({ "inlineData": { "mimeType": "image/jpeg", "data": base64::encode(&jpeg) } });
    let mut parts = Vec::new();
    for raw in i.image_buffers.iter().take(MOST_PHOTOS) {
        parts.extend(small(pixels, raw).await.map(part));
    }
    // Counted once: an address that fails is not replaced by the next one.
    let room = MOST_PHOTOS - parts.len();
    for url in i.image_urls.iter().take(room) {
        let call = Call::get(url.as_str()).redirects(Redirects::Follow(HOPS));
        let Ok(reply) = fetch.send(call, PHOTO).await else {
            continue;
        };
        if !reply.ok() {
            continue;
        }
        let Ok(raw) = reply.bytes().await else {
            continue;
        };
        parts.extend(small(pixels, &raw).await.map(part));
    }
    parts
}

fn prompt(i: &ModerationInput<'_>) -> Option<String> {
    let words = PROMPT.as_ref()?;
    let extra = match i.extra_categories {
        Some(extra) if !extra.is_empty() => format!("\n{}", text::trim(extra)),
        _ => String::new(),
    };
    // Cut after it is written as JSON, so the last escape and the closing quote may be gone.
    let description = text::utf16_truncate(&js_json::stringify(i.description).ok()?, 2000);
    Some(format!(
        "{}{extra}{}{}{}{description}",
        words.before_extra,
        words.before_title,
        js_json::stringify(i.title).ok()?,
        words.before_description,
    ))
}

fn question(parts: Vec<Value>) -> GenRequest {
    let (thinking, most_tokens) = quick_thinking(GEMINI_MODEL, ANSWER_TOKENS);
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.1));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), most_tokens.into());
    config.insert("responseMimeType".into(), "application/json".into());
    config.insert(
        "responseSchema".into(),
        json!({
            "type": "OBJECT",
            "properties": {
                "prohibited": { "type": "BOOLEAN" },
                "category": { "type": "STRING" },
                "confidence": { "type": "NUMBER" },
                "reason": { "type": "STRING" },
            },
            "required": ["prohibited", "category", "confidence", "reason"],
        }),
    );
    GenRequest {
        model: GEMINI_MODEL.to_owned(),
        contents: json!([{ "role": "user", "parts": parts }]),
        config,
    }
}

/// `r.text ?? '{}'`: an answer without any text part (a blocked question) is an empty verdict, one with an empty text is not JSON.
fn answer_text(r: &GenResponse) -> &str {
    let said = |part: &Value| {
        part.get("text").is_some_and(Value::is_string) && part.get("thought") != Some(&json!(true))
    };
    let parts = r
        .candidates
        .first()
        .and_then(|c| c.content.as_ref()?.get("parts")?.as_array());
    if r.text.is_empty() && !parts.is_some_and(|parts| parts.iter().any(said)) {
        "{}"
    } else {
        &r.text
    }
}

/// `None` where the TypeScript throws: the answer is not JSON, or it is `null`.
fn verdict(answer: &str, images: u32) -> Option<ModerationResult> {
    let p = js_json::parse(answer).ok().filter(|p| !p.is_null())?;
    let field = |name: &str| p.as_object().and_then(|p| p.get(name));
    let words = |name: &str| {
        field(name)
            .filter(|v| !v.is_null())
            .map(|v| value::to_text(Some(v)))
            .unwrap_or_default()
    };
    let confidence = value::to_number(field("confidence"));
    Some(ModerationResult {
        prohibited: value::truthy(field("prohibited")),
        category: words("category"),
        confidence: if confidence.is_nan() {
            0.0
        } else {
            confidence.clamp(0.0, 1.0)
        },
        reason: text::utf16_truncate(&words("reason"), 300),
        images,
    })
}

/// Reads the words and up to four photos. `None` when there is no client or anything failed: never a reason to hold a listing.
pub async fn moderate_listing(
    ai: Option<&Ai>,
    fetch: &Fetch,
    pixels: &impl Pixels,
    i: ModerationInput<'_>,
) -> Option<ModerationResult> {
    let ai = ai?.as_judge();
    let mut parts = photos(fetch, pixels, &i).await;
    let images = u32::try_from(parts.len()).unwrap_or(u32::MAX);
    parts.push(json!({ "text": prompt(&i)? }));
    let answer = ai
        .generate_content(&question(parts), &CallOpts::default())
        .await
        .map_err(|error| tracing::error!(%error, "[ai-moderation] classify failed (fail-open)"))
        .ok()?;
    let result = verdict(answer_text(&answer), images);
    if result.is_none() {
        // The answer is not logged: it can repeat what the seller wrote.
        tracing::error!("[ai-moderation] classify failed (fail-open): the answer is no verdict");
    }
    result
}

/// `Listing.images`: the addresses in it, none when it is not a list.
fn parse_images(stored: &str) -> Vec<String> {
    let Ok(Value::Array(items)) = js_json::parse(stored) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            Value::String(url) => Some(url),
            _ => None,
        })
        .collect()
}

#[derive(sqlx::FromRow)]
struct Row {
    title: String,
    description: String,
    images: String,
    status: String,
    listing_type: String,
    seller_id: String,
    trust_tier: String,
    owner_id: Option<String>,
}

async fn read(db: &Db, listing_id: &str) -> Result<Option<Row>, DbError> {
    let row = sqlx::query_as(
        r#"SELECT l.title, l.description, l.images, l.status, l."listingType" AS listing_type, l."sellerId" AS seller_id,
                  s."trustTier" AS trust_tier, s."ownerId"::text AS owner_id
           FROM public."Listing" l JOIN public."Seller" s ON s.id = l."sellerId"
           WHERE l.id = $1"#,
    )
    .bind(listing_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Hidden, reported and told, or none of it. `false`: the listing was removed or erased while the model was reading.
///
/// ⛔ The first statement refuses a removed listing itself: a read before it is no lock, and hiding would give the seller back what a
/// moderator took away. A listing that the seller hid or sold in the meantime is held all the same.
async fn hold(
    db: &Db,
    listing_id: &str,
    row: Row,
    result: &ModerationResult,
) -> Result<bool, DbError> {
    let id = listing_id.to_owned();
    let category = match result.category.as_str() {
        "" => "prohibited",
        category => category,
    };
    let detail = format!("AI moderation: {category} — {}", result.reason);
    let note = format!(
        "Auto-hidden by AI content-safety (confidence {}). Confirm to penalise, or dismiss + un-hide if a false positive.",
        number::to_fixed(result.confidence, 2)
    );
    db.transaction(move |tx| {
        Box::pin(async move {
            let now = DbTime::now();
            let hidden = sqlx::query(
                r#"UPDATE public."Listing" SET status = 'hidden', verified = false, "identityHold" = false, "updatedAt" = $2
                   WHERE id = $1 AND status <> 'removed'"#,
            )
            .bind(&id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            if hidden.rows_affected() == 0 {
                return Ok(false);
            }
            // The seller is the target, or confirming the report would cost nobody anything.
            sqlx::query(
                r#"INSERT INTO public."Report" (id, "listingId", "targetSellerId", "targetProfileId", reason, detail, status, "internalNote", "createdAt")
                   VALUES ($1, $2, $3, $4::text::uuid, 'prohibited', $5, 'open', $6, $7)"#,
            )
            .bind(cuid())
            .bind(&id)
            .bind(&row.seller_id)
            .bind(&row.owner_id)
            .bind(detail)
            .bind(note)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            if let Some(owner) = &row.owner_id {
                sqlx::query(
                    r#"INSERT INTO public."Notification" (id, "recipientId", type, title, body, url, "createdAt")
                       VALUES ($1, $2::text::uuid, 'system', $3, $4, $5, $6)"#,
                )
                .bind(cuid())
                .bind(owner)
                .bind("Listing held for review")
                .bind("Your listing was hidden pending a safety review because it may show a prohibited item. If this is a mistake, our team will restore it.")
                .bind(format!("/listings/{id}"))
                .bind(now)
                .execute(&mut **tx)
                .await?;
            }
            // A photo hold ends here: a new photo must not publish what this check held.
            sqlx::query(
                r#"UPDATE public."Listing" SET "verificationNotes" = NULL, "updatedAt" = $2
                   WHERE id = $1 AND "verificationNotes" = $3"#,
            )
            .bind(&id)
            .bind(now)
            .bind(PHOTO_HELD_NOTE)
            .execute(&mut **tx)
            .await?;
            Ok(true)
        })
    })
    .await
}

#[derive(Debug, PartialEq)]
enum Outcome {
    /// Not live, not chosen, or nothing found.
    Left,
    /// Removed while the model was reading: nothing was written.
    Removed,
    Held {
        teacher: bool,
        category: String,
        confidence: f64,
    },
}

/// Everything but the refresh of the pages.
async fn check(
    db: &Db,
    fetch: &Fetch,
    ai: Option<&Ai>,
    pixels: &impl Pixels,
    listing_id: &str,
    roll: f64,
) -> Result<Outcome, DbError> {
    let Some(row) = read(db, listing_id).await? else {
        return Ok(Outcome::Left);
    };
    if row.status != "active" || !should_ai_moderate(&row.trust_tier, roll) {
        return Ok(Outcome::Left);
    }
    let image_urls = parse_images(&row.images);
    let input = ModerationInput {
        title: &row.title,
        description: &row.description,
        image_urls: &image_urls,
        ..ModerationInput::default()
    };
    let result = match moderate_listing(ai, fetch, pixels, input).await {
        Some(result) if result.prohibited && result.confidence >= HOLD_CONFIDENCE => result,
        _ => return Ok(Outcome::Left),
    };
    let teacher = row.listing_type == TEACHER_LISTING_TYPE;
    if !hold(db, listing_id, row, &result).await? {
        return Ok(Outcome::Removed);
    }
    Ok(Outcome::Held {
        teacher,
        category: result.category,
        confidence: result.confidence,
    })
}

/// Reads the listing as it is now and holds it on a sure hit. For every way a listing is published or changed, after the answer: run it
/// with `Db::spawn_tracked` and `Photos::for_timers`. It never fails, it logs.
pub async fn moderate_listing_by_id(
    ctx: &Cx,
    ai: Option<&Ai>,
    pixels: &impl Pixels,
    listing_id: &str,
) {
    match check(&ctx.db, &ctx.fetch, ai, pixels, listing_id, roll()).await {
        Ok(Outcome::Left) => {}
        Ok(Outcome::Removed) => tracing::warn!(
            "[ai-moderation] {listing_id} was removed during the check — hold skipped"
        ),
        Ok(Outcome::Held {
            teacher,
            category,
            confidence,
        }) => {
            // The page was just rendered with what is now held, and it is kept for 30 days.
            refresh_listing_surfaces(
                ctx,
                vec![listing_id.to_owned()],
                "aiModeration",
                true,
                teacher,
            );
            let confidence = number::to_fixed(confidence, 2);
            tracing::warn!("[ai-moderation] auto-held {listing_id} ({category}, {confidence})");
        }
        Err(error) => tracing::error!(%error, "[ai-moderation] moderateListingById failed"),
    }
}

#[cfg(test)]
#[path = "ai_moderation_tests.rs"]
mod tests;
