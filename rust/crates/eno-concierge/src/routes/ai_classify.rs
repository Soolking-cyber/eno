//! `src/app/api/ai/classify/route.ts`; unit `area:ai#1`, note `area-ai-1.md`.
//!
//! A product photo to a category, a title and the rest of the listing. What the model says is checked against the taxonomy, so a bad
//! answer cannot put an unknown slug on a listing. A guest may ask a few times a day.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::{Ai, CallOpts, GenRequest},
    gemini::GeminiClients,
};
use eno_base::{
    gemini_model::{BACKGROUND_MODEL, quick_thinking},
    phone::contains_phone_number,
    taxonomy::{CategoryDef, FacetDef, TAXONOMY, category_has_brand, is_postable_category},
};
use eno_core::cx::Cx;
use eno_guard::{
    ClientIp, Entered, Hall, Json, MIB, bare_500, error_text, exports, rate_key_for_ip, read_bytes,
    weight,
};
use eno_photos::PhotoError;
use eno_trust::{
    ai_guard::ai_guard_or_guest,
    ai_moderation::Pixels,
    media::{ImageType, sniff_image_type},
};
use js_compat::{
    base64,
    text::{is_space, to_lower_case, trim, utf16_truncate},
    value::truthy,
};
use memchr::{memchr, memmem};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::{task::spawn_blocking, time::timeout};

use super::ai_rephrase::{Door, finished, profile_id, string_or_empty, unavailable};

const PATH: &str = "/api/ai/classify";
const MAX_BYTES: usize = 12 * MIB;
/// The photo that the route promises to take, and the frame around it. (Next cuts a form at 10 MB.)
const MAX_FORM: usize = MAX_BYTES + MIB;
/// For room among the forms in memory. After it the answer is the one for a photo process without a place.
const ROOM_WAIT: Duration = Duration::from_secs(30);

/// ⛔ Without Moving Sale: a photo shows an item, never why it is sold. A seller who is moving picks it.
static PHOTO_CATEGORIES: LazyLock<Vec<&'static CategoryDef>> = LazyLock::new(|| {
    TAXONOMY
        .iter()
        .filter(|c| is_postable_category(Some(&c.slug)) && c.slug != "moving-sale")
        .collect()
});

/// The taxonomy as the model picks from it: the slugs are the contract, the names give context.
static TAXONOMY_TEXT: LazyLock<String> = LazyLock::new(|| {
    let line = |c: &&CategoryDef| {
        let types: Vec<&str> = c.types.iter().map(|t| t.as_str()).collect();
        let subs = c.subcategories.iter();
        let subs: Vec<String> = subs.map(|s| format!("{}({})", s.slug, s.name)).collect();
        let subs = subs.join(", ");
        let subs = if subs.is_empty() { "none" } else { &subs };
        format!(
            "- {} ({}) [types: {}] subcategories: {subs}",
            c.slug,
            c.name,
            types.join(", ")
        )
    };
    let lines: Vec<String> = PHOTO_CATEGORIES.iter().map(line).collect();
    lines.join("\n")
});

/// `pixels`: the photo process, `eno_photos::Photos`; `for_guests` is what somebody signed out may have of it.
/// `clients` are the process's; [`Cx`] has no place for them.
pub fn routes<P: Pixels + Send + 'static>(
    pixels: P,
    for_guests: P,
    clients: Arc<GeminiClients>,
) -> Router<Cx> {
    let door = Arc::new(Door::new(clients));
    let pixels = Arc::new((pixels, for_guests));
    let post =
        async move |State(cx): State<Cx>, Extension(ip): Extension<ClientIp>, request: Request| {
            let Some(ai) = door.ai() else {
                return unavailable();
            };
            let caller = door.caller(&cx, &request);
            let me = profile_id(caller.as_ref()).await;
            let pixels = match me {
                Some(_) => &pixels.0,
                None => &pixels.1,
            };
            let who = Who::new(me.as_deref(), &ip);
            let gate = ai_guard_or_guest(&cx.db, me.as_deref(), &ip, "classify", 40);
            let work = answer(ai, pixels, gate, &who, request);
            let response = eno_photos::for_one_request(work).await;
            finished(caller.as_ref(), response)
        };
    Router::new().route(PATH, exports().post(post).done())
}

pub(super) fn refused(error: &str) -> Response {
    error_text(StatusCode::BAD_REQUEST, error)
}

/// The one refusal with a second key: the type that the upload said.
fn decode_failed(kind: &str) -> Response {
    let body = json!({ "error": "decode_failed", "type": kind });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

async fn answer(
    ai: &Ai,
    pixels: &impl Pixels,
    gate: impl Future<Output = Result<(), Box<Response>>>,
    who: &Who,
    request: Request,
) -> Response {
    if let Err(refused) = gate.await {
        return *refused;
    }
    // `req.formData()` throws for what is no form, and the route does not catch it.
    let failed = || error_text(StatusCode::BAD_GATEWAY, "ai_failed");
    let (form, room) = match form_of(request, who).await {
        Ok(form) => form,
        Err(NoForm::Unread) => {
            tracing::error!("[ai/classify] a body that is no form");
            return bare_500();
        }
        Err(NoForm::NoRoom) => return failed(),
    };
    let file = match form.photo() {
        Ok(file) => file,
        Err(error) => return refused(error),
    };
    // A file is no text: `String(file)` is never "vi".
    let vietnamese = matches!(&form.lang, Some(Field::Text(lang)) if lang == "vi");
    let language = if vietnamese { "Vietnamese" } else { "English" };

    let jpeg = match small_jpeg(pixels, file, "ai/classify").await {
        Ok(jpeg) => jpeg,
        Err(Unusable::Photo) => return decode_failed(&file.kind),
        Err(Unusable::NotRead) => return failed(),
    };
    // ⛔ A model takes up to a minute and a half: neither the photo nor the next visitor waits for it.
    drop((form, room));

    let request = request_of(&jpeg, language);
    let parsed = match ai.generate_content(&request, &CallOpts::default()).await {
        Ok(out) => read_reply(&out.text),
        Err(error) => Err(format!("{error:?}")),
    };
    let parsed = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::error!(error, "[ai/classify]");
            return failed();
        }
    };
    match resolve(&parsed) {
        Some(reply) => Json(reply).into_response(),
        None => bare_500(),
    }
}

/// Whose form it is, as `/api/upload` counts them.
pub(super) struct Who {
    key: String,
    guest: bool,
}

impl Who {
    pub(super) fn new(profile: Option<&str>, ip: &ClientIp) -> Self {
        Self {
            key: profile.map_or_else(|| rate_key_for_ip(&ip.0), str::to_owned),
            guest: profile.is_none(),
        }
    }
}

/// Why there is no form.
pub(super) enum NoForm {
    /// Cut off, too long, or no form at all: where `req.formData()` throws.
    Unread,
    /// Too many other photos are in memory: nothing of this one was read.
    NoRoom,
}

/// `await req.formData()` once there is room for it. ⛔ The room is kept for as long as anything of the form is.
pub(super) async fn form_of(request: Request, who: &Who) -> Result<(Form, Entered), NoForm> {
    let mib = weight(request.headers(), MAX_FORM);
    let room = timeout(ROOM_WAIT, Hall::of_all().enter(&who.key, who.guest, mib)).await;
    let Ok(Ok(room)) = room else {
        tracing::error!("[ai] no room for a photo");
        return Err(NoForm::NoRoom);
    };
    let headers = request.headers().clone();
    let body = read_bytes(request, MAX_FORM).await;
    let body = body.map_err(|_| NoForm::Unread)?;
    // A large one takes a while, and other requests share this thread.
    let read = spawn_blocking(move || Form::read(&headers, &body).map(|form| (form, room))).await;
    read.ok().flatten().ok_or(NoForm::Unread)
}

/// Why the model does not get to see a photo.
pub(super) enum Unusable {
    Photo,
    /// The photo process has no place or failed: nothing is known about the photo.
    NotRead,
}

/// The photo as the model sees it, in base64: 512 pixels at most, JPEG.
pub(super) async fn small_jpeg(
    pixels: &impl Pixels,
    file: &File,
    route: &'static str,
) -> Result<String, Unusable> {
    let (kind, size) = (&file.kind, file.bytes.len());
    // ⛔ The bytes, not the label, before the photo process sees one. `Photos` itself refuses a JPEG with too many scans.
    if sniff_image_type(&file.bytes).is_none() {
        let head = file.bytes.iter().take(8);
        let head: String = head.map(|b| format!("{b:02x}")).collect();
        tracing::warn!(kind, head, "[{route}] rejected bytes");
        return Err(Unusable::Photo);
    }
    match pixels.thumbnail(&file.bytes).await {
        Ok(jpeg) => Ok(base64::encode(&jpeg)),
        Err(PhotoError::Unavailable(error)) => {
            tracing::error!(error, "[{route}] no photo process");
            Err(Unusable::NotRead)
        }
        Err(PhotoError::Refused(error)) => {
            tracing::error!(kind, size, error, "[{route}] decode failed");
            Err(Unusable::Photo)
        }
    }
}

/// The model's JSON, without the code fence it sometimes puts around it. An empty answer is an empty object.
pub(super) fn read_reply(text: &str) -> Result<Value, String> {
    let mut txt = trim(text);
    if let Some(rest) = txt.strip_prefix("```") {
        let json = rest
            .get(..4)
            .is_some_and(|w| w.eq_ignore_ascii_case("json"));
        let rest = if json { &rest[4..] } else { rest };
        txt = trim(rest.strip_suffix("```").unwrap_or(rest));
    }
    let txt = if txt.is_empty() { "{}" } else { txt };
    js_compat::json::parse(txt).map_err(|error| error.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    category_slug: &'static str,
    subcategory_slug: Option<&'static str>,
    listing_type: &'static str,
    condition: Option<&'static str>,
    title: Option<String>,
    brand: Option<String>,
    brand_uncertain: bool,
    model: Option<String>,
    description: Option<String>,
    attributes: Map<String, Value>,
}

fn nothing() -> Map<String, Value> {
    let keys = [
        "categorySlug",
        "subcategorySlug",
        "listingType",
        "condition",
        "title",
        "brand",
        "description",
    ];
    keys.iter()
        .map(|k| ((*k).to_owned(), Value::Null))
        .collect()
}

/// `(value || '').trim().slice(0, max) || null`. `None` where JavaScript throws: what is truthy and no text has no `trim`.
pub(super) fn short(value: Option<&Value>, max: usize) -> Option<Option<String>> {
    let text = match value {
        Some(Value::String(text)) => text.as_str(),
        other if !truthy(other) => "",
        _ => return None,
    };
    let text = utf16_truncate(trim(text), max);
    Some((!text.is_empty()).then_some(text))
}

fn option_of(facet: &'static FacetDef, raw: Option<&Value>) -> Option<Option<&'static str>> {
    let said = to_lower_case(trim(&string_or_empty(raw)?));
    if said.is_empty() {
        return Some(None);
    }
    let found = facet.options.iter().find(|o| {
        if to_lower_case(&o.value) == said {
            return true;
        }
        let words = to_lower_case(&format!("{} {}", o.label, o.label_vi));
        // `said` is not empty, so an empty piece matches nothing.
        words.split(|c| is_space(c) || c == '/').any(|w| w == said)
    });
    Some(found.map(|o| o.value.as_str()))
}

/// What the route answers for the model's JSON. `None` where the route throws.
fn resolve(parsed: &Value) -> Option<Value> {
    if parsed.is_null() {
        return None;
    }
    // Only `false` itself: the photo shows no single clear product.
    if parsed.get("productClear") == Some(&Value::Bool(false)) {
        let mut reply = Map::from_iter([("unclear".to_owned(), Value::Bool(true))]);
        reply.extend(nothing());
        return Some(Value::Object(reply));
    }
    let said = |key: &str| parsed.get(key).and_then(Value::as_str);
    let named = PHOTO_CATEGORIES
        .iter()
        .find(|c| said("category") == Some(c.slug.as_str()));
    let sub = said("subcategory");
    // ⚠️ Not on a name any shelf could use: a belt filed fashion-beauty/accessories stays fashion.
    let owners: Vec<_> = if matches!(sub, Some("accessories" | "supplies")) {
        Vec::new()
    } else {
        let has = |c: &&&CategoryDef| c.subcategories.iter().any(|s| sub == Some(s.slug.as_str()));
        PHOTO_CATEGORIES.iter().filter(has).collect()
    };
    let cat = match named {
        Some(named) if owners.iter().any(|o| o.slug == named.slug) => Some(named),
        _ if owners.len() == 1 => Some(owners[0]),
        _ => named,
    };
    let Some(cat) = cat.copied() else {
        return Some(Value::Object(nothing()));
    };
    let sub = cat
        .subcategories
        .iter()
        .find(|s| sub == Some(s.slug.as_str()));
    let listing_type = cat
        .types
        .iter()
        .map(|t| t.as_str())
        .find(|t| said("listingType") == Some(*t))
        .unwrap_or("sell");
    let condition = ["new", "like_new", "used"]
        .into_iter()
        .find(|c| said("condition") == Some(c));
    let title = short(parsed.get("title"), 140)?;
    let branded = category_has_brand(Some(&cat.slug));
    let confident = parsed.get("brandConfident") == Some(&Value::Bool(true));
    let brand = if branded && confident {
        short(parsed.get("brand"), 40)?
    } else {
        None
    };
    let model = if brand.is_some() {
        short(parsed.get("model"), 60)?
    } else {
        None
    };
    let description = short(parsed.get("description"), 600)?.filter(|d| !contains_phone_number(d));
    let mut attributes = Map::new();
    for key in ["color", "transmission", "fuel", "material"] {
        // The first facet of that key, whatever subcategory it is for.
        let Some(facet) = cat.facets.iter().find(|f| f.key == key) else {
            continue;
        };
        if let Some(value) = option_of(facet, parsed.get(key))? {
            attributes.insert(key.to_owned(), value.into());
        }
    }
    let reply = Reply {
        category_slug: &cat.slug,
        subcategory_slug: sub.map(|s| s.slug.as_str()),
        listing_type,
        condition,
        title,
        brand,
        brand_uncertain: branded && !confident,
        model,
        description,
        attributes,
    };
    serde_json::to_value(reply).ok()
}

/// What `responseSchema` asks for, the keys in the order of the route.
fn schema() -> Value {
    let text = || json!({ "type": "STRING" });
    let yes_no = || json!({ "type": "BOOLEAN" });
    json!({
        "type": "OBJECT",
        "properties": {
            "productClear": yes_no(),
            "category": text(),
            "subcategory": text(),
            "listingType": text(),
            "condition": text(),
            "title": text(),
            "brandConfident": yes_no(),
            "brand": text(),
            "model": text(),
            "description": text(),
            "color": text(),
            "transmission": text(),
            "fuel": text(),
            "material": text(),
        },
        // Required, so that the model always writes them.
        "required": ["productClear", "category", "brandConfident", "brand"],
    })
}

fn request_of(jpeg: &str, language: &str) -> GenRequest {
    let (thinking, most) = quick_thinking(BACKGROUND_MODEL, 768);
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.2));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), json!(most));
    config.insert("responseMimeType".into(), "application/json".into());
    config.insert("responseSchema".into(), schema());
    let photo = json!({ "inlineData": { "mimeType": "image/jpeg", "data": jpeg } });
    let words = json!({ "text": prompt(language) });
    GenRequest {
        model: BACKGROUND_MODEL.to_owned(),
        contents: json!([{ "role": "user", "parts": [photo, words] }]),
        config,
    }
}

/// Byte for byte the template of the route.
fn prompt(language: &str) -> String {
    let taxonomy = TAXONOMY_TEXT.as_str();
    format!(
        r#"You classify product photos for eno.vn, a marketplace for expats in Vietnam.
Focus on the SINGLE main item being sold — the one product in the foreground. IGNORE the background, the surface/table, hands, packaging clutter and any other props. Everything you output describes ONLY that product, never the scene.

First decide "productClear": true if there is one clear, identifiable product that fills enough of the frame to classify confidently; false if the photo is blurry/dark, shows no clear product, is mostly background, or crams in several unrelated items. If productClear is false, leave the other fields empty.

When productClear is true, pick the single best category + subcategory from THIS taxonomy (use the exact slugs):
{taxonomy}
Pick the subcategory first, by what the item IS, then its own category. Appliances of any size, shop and vending machines are furniture-appliances/white-goods; tools, hardware and cleaning things are furniture-appliances/household-supplies; anything worn is fashion-beauty unless it is sportswear. "accessories" in electronics is only for something that goes with a device.

Then fill:
- "listingType": one of the category's listed types; default "sell".
- "condition": "new" only if sealed or in unopened packaging, "like_new" if it shows no visible wear, otherwise "used"; "" if not a physical item / can't tell.
- "brandConfident": be STRICT. true ONLY when you can identify the exact brand with ~95%+ certainty — from a clearly legible logo, brand name or model text ON the product, OR a truly unmistakable iconic design. If the brand is not clearly legible and you would be guessing, set false. NEVER infer a premium or luxury brand (e.g. TAG Heuer, Rolex, Omega, Apple) from a generic shape — many smartwatches, watches and gadgets look alike. When unsure, false.
- "brand": the canonical English brand name (e.g. "Apple", "Huawei", "Honda", "Samsung") ONLY when brandConfident is true; otherwise "".
- "model": the specific model/line WITHOUT the brand word (e.g. brand "Apple" → model "iPhone 14 Pro"; brand "Honda" → model "Wave Alpha"; brand "Kia" → model "Sorento"). Only when you can read or clearly recognize it; otherwise "". Never guess a model.
- "title" in {language} (max 80 chars): name the product accurately. Include the brand/model ONLY when brandConfident is true; when NOT confident, use a correct GENERIC descriptor instead of a guessed brand — e.g. "Round smartwatch, steel bracelet" (NOT "TAG Heuer Smartwatch"). Name the product itself, no scene words ("on a table"), no price, no phone.
- "description" in {language}: 2–4 short lines describing ONLY what is actually visible — what the item is, then a few concrete specs you can really see (type, colour, material, visible size/features, condition cues). Do NOT invent model numbers, capacities, brands or features you cannot see. If brandConfident is false, do NOT name a brand. No scene description, no marketing fluff, no price, no phone.
Then infer these visible attributes ONLY when you can actually see/judge them (else ""):
- "color": the product's dominant colour as ONE simple English word — black, white, grey, silver, red, blue, green, beige or gold.
- "transmission" (vehicles only): "automatic" or "manual" — only if genuinely clear (e.g. a scooter is automatic, a sport bike with a visible clutch/gear lever is manual). Else "".
- "fuel" (vehicles only): "petrol", "electric" or "diesel" — only if clear (e.g. an obvious EV / charging port → electric). Else "".
- "material" (furniture only): "wood", "fabric" or "metal" — the main visible material. Else "".
Return ONLY JSON."#
    )
}

// `await req.formData()`, as Bun reads one. The reader is the one of area:upload#1 (`eno-account/src/routes/upload.rs`), where it is
// private.

/// A file of a form.
#[derive(Debug)]
pub(super) struct File {
    /// `file.type`; empty when nobody can say.
    kind: String,
    bytes: Bytes,
}

#[derive(Debug)]
pub(super) enum Field {
    Text(String),
    File(File),
}

/// Of the fields the two that are asked for, the first of each name: a body may name millions.
#[derive(Debug, Default)]
pub(super) struct Form {
    file: Option<Field>,
    lang: Option<Field>,
}

impl Form {
    /// None where Bun throws.
    pub(super) fn read(headers: &HeaderMap, body: &Bytes) -> Option<Self> {
        let kind = headers.get(header::CONTENT_TYPE)?.as_bytes();
        let small = kind.to_ascii_lowercase();
        let says = |what: &[u8]| memmem::find(&small, what).is_some();
        if says(b"application/x-www-form-urlencoded") {
            let text = String::from_utf8_lossy(body);
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let mut form = Self::default();
            for (name, value) in url::form_urlencoded::parse(text.as_bytes()) {
                if let Some(empty) = form.empty(name.as_bytes()) {
                    *empty = Some(Field::Text(value.into_owned()));
                }
            }
            return Some(form);
        }
        if !says(b"multipart/form-data") {
            return None;
        }
        multipart(boundary(kind)?, body)
    }

    /// Where a field of this name goes, if it is asked for and is the first.
    fn empty(&mut self, name: &[u8]) -> Option<&mut Option<Field>> {
        let place = match name {
            b"file" => &mut self.file,
            b"lang" => &mut self.lang,
            _ => return None,
        };
        place.is_none().then_some(place)
    }

    /// The first part named `file`, or the refusal: a text, nothing in it, over 12 MB.
    pub(super) fn photo(&self) -> Result<&File, &'static str> {
        match &self.file {
            Some(Field::File(file)) if file.bytes.is_empty() => Err("empty_file"),
            Some(Field::File(file)) if file.bytes.len() > MAX_BYTES => Err("too_big"),
            Some(Field::File(file)) => Ok(file),
            _ => Err("no_file"),
        }
    }
}

/// The value of the parameter, which may be empty; None if the header ends at its `=`. Quotes count until it is found, and in it a `;`
/// ends it all the same.
fn boundary(kind: &[u8]) -> Option<&[u8]> {
    let (mut quoted, mut escaped) = (false, false);
    let mut parameters = kind.split(|byte| {
        if escaped {
            escaped = false;
        } else if quoted && *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            quoted = !quoted;
        }
        *byte == b';' && !quoted
    });
    parameters.next();
    let value = parameters.find_map(|parameter| {
        let (name, value) = parameter
            .trim_ascii_start()
            .split_at_checked(b"boundary=".len())?;
        name.eq_ignore_ascii_case(b"boundary=").then_some(value)
    })?;
    if value.is_empty() {
        parameters.next()?;
    }
    let value = value.split(|byte| *byte == b';').next()?;
    let bare = match value.strip_prefix(b"\"") {
        Some(rest) => rest.strip_suffix(b"\"")?,
        None => value,
    };
    (bare.len() <= 72).then_some(bare)
}

fn multipart(boundary: &[u8], body: &Bytes) -> Option<Form> {
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut form = Form::default();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(memmem::find(part, b"\r\n\r\n")?);
        let mut said = Head::default();
        for line in pieces(head, b"\r\n") {
            let (name, value) = line.split_at(memchr(b':', line)?);
            if name.eq_ignore_ascii_case(b"content-disposition") {
                said.disposition(&value[1..]);
            } else if name.eq_ignore_ascii_case(b"content-type") && said.kind.is_none() {
                said.kind = media_type(&value[1..]);
            }
        }
        let Some(empty) = form.empty(said.name) else {
            continue;
        };
        let value = &value[4..];
        let value = value.strip_suffix(b"\r\n").unwrap_or(value);
        *empty = Some(match said.file {
            None => Field::Text(String::from_utf8_lossy(value).into_owned()),
            Some(name) => Field::File(File {
                kind: file_type(said.kind, name, value),
                bytes: body.slice_ref(value),
            }),
        });
    }
    Some(form)
}

/// `bytes.trim()` of the characters in `set`, at both ends.
fn strip<'a>(text: &'a [u8], set: &[u8]) -> &'a [u8] {
    let kept = |b: &u8| !set.contains(b);
    let from = text.iter().position(kept).unwrap_or(text.len());
    let to = text.iter().rposition(kept).map_or(from, |at| at + 1);
    &text[from..to]
}

/// None for one that names nothing or has a character no media type has.
fn media_type(value: &[u8]) -> Option<String> {
    let value = strip(value, b" ;\t");
    let plain = value.iter().all(|b| (0x20..=0x7e).contains(b));
    let text = std::str::from_utf8(value).ok()?;
    (plain && !text.is_empty()).then(|| text.to_ascii_lowercase())
}

/// Bun keeps a string of up to eight bytes in place, where a NUL ends it. A longer one, and one of eight whose last byte is not ASCII, stays
/// whole.
fn kept(value: &[u8]) -> &[u8] {
    let in_place = value.len() < 8 || (value.len() == 8 && value[7].is_ascii());
    let end = memchr(0, value).filter(|_| in_place);
    &value[..end.unwrap_or(value.len())]
}

/// What the form says, else the ending of the name, else the first bytes. ⚠️ Bun knows a thousand endings; of a file without a type only
/// those of pictures and a few common documents are known here. It shows in the text of a refusal alone.
fn file_type(said: Option<String>, name: &[u8], bytes: &[u8]) -> String {
    if let Some(said) = said.filter(|said| !said.starts_with("application/octet-stream")) {
        return said;
    }
    let name = name.rsplit(|b| *b == b'/').next().unwrap_or_default();
    // A dot in front makes no ending.
    let dot = name.iter().rposition(|b| *b == b'.').filter(|at| *at > 0);
    let ending = dot.map_or(&[][..], |at| &name[at + 1..]);
    let by_name = match &*ending.to_ascii_lowercase() {
        b"jpg" | b"jpeg" | b"jpe" => Some(ImageType::Jpeg.mime()),
        b"png" => Some(ImageType::Png.mime()),
        b"webp" => Some(ImageType::Webp.mime()),
        b"gif" => Some("image/gif"),
        b"heic" => Some("image/heic"),
        b"heif" => Some("image/heif"),
        b"avif" => Some("image/avif"),
        b"bmp" => Some("image/x-ms-bmp"),
        b"tif" | b"tiff" => Some("image/tiff"),
        b"svg" => Some("image/svg+xml"),
        b"ico" => Some("image/x-icon"),
        b"pdf" => Some("application/pdf"),
        b"mp4" => Some("video/mp4"),
        b"mov" => Some("video/quicktime"),
        b"txt" => Some("text/plain;charset=utf-8"),
        _ => None,
    };
    // By its bytes Bun knows no WebP.
    let by_bytes = || match sniff_image_type(bytes) {
        Some(ImageType::Webp) => None,
        Some(kind) => Some(kind.mime()),
        None if bytes.starts_with(b"GIF8") => Some("image/gif"),
        None if bytes.starts_with(b"BM") => Some("image/bmp"),
        None if bytes.starts_with(b"II*\0") => Some("image/tiff"),
        None => None,
    };
    by_name.or_else(by_bytes).unwrap_or_default().to_owned()
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = memmem::find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Head<'a> {
    name: &'a [u8],
    file: Option<&'a [u8]>,
    kind: Option<String>,
}

impl<'a> Head<'a> {
    fn disposition(&mut self, line: &'a [u8]) {
        let mut rest = strip(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = strip(parameters, b" \t");
        }
        while let Some(at) = memchr(b'=', rest) {
            let key = strip(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            let value = kept(&rest[..end]);
            if key.eq_ignore_ascii_case(b"name") {
                self.name = value;
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = Some(value);
            }
            if self.file.is_some() && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = memchr(b';', rest) else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

#[cfg(test)]
#[path = "ai_classify_tests.rs"]
pub(super) mod tests;
