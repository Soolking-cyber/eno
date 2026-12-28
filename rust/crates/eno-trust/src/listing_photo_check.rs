//! `src/lib/listing-photo-check.ts`; unit `shared:lib#27`, note `shared-lib-27.md`.
//!
//! Is a photo of a listing a flyer, or does it show how to reach the seller around the site? A model describes the photo, rules decide on what
//! it wrote, and only two different models together refuse one for good.
#![warn(unused, clippy::all, clippy::todo)]

use std::pin::pin;
use std::sync::LazyLock;
use std::time::Duration;

use eno_ai::claude_first::{Ai, CallOpts, GenRequest};
use eno_base::gemini_model::{FLASH_LITE_MODEL, GEMINI_MODEL};
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_db::BoxFuture;
use js_compat::{base64, json as js_json, text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoKind {
    CameraPhoto,
    PhotoOfPrintedMatter,
    DesignedGraphic,
    Screenshot,
    Collage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayText {
    None,
    Small,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactKind {
    Phone,
    MessagingHandle,
    SocialHandle,
    Website,
    Email,
    QrCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Promotes {
    Seller,
    Product,
    None,
}

/// What a model saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoFacts {
    pub kind: PhotoKind,
    pub advertises: bool,
    pub promotes: Promotes,
    pub overlay_text: OverlayText,
    /// Each kind once.
    pub contact: Vec<ContactKind>,
    pub websites: Vec<String>,
}

/// None for anything that is not the whole answer in the known words: half an answer decides nothing.
#[must_use]
pub fn parse_photo_facts(raw: &Value) -> Option<PhotoFacts> {
    // serde would also read a list as the fields in their order, and an object with one key as the word that is its key.
    let fields = raw.as_object()?;
    let is_text = |name: &str| fields.get(name).is_some_and(Value::is_string);
    if !["kind", "promotes", "overlayText"].into_iter().all(is_text)
        || !fields
            .get("contact")?
            .as_array()?
            .iter()
            .all(Value::is_string)
    {
        return None;
    }
    let mut facts = PhotoFacts::deserialize(raw).ok()?;
    let mut once: Vec<ContactKind> = Vec::with_capacity(facts.contact.len());
    for kind in facts.contact {
        if !once.contains(&kind) {
            once.push(kind);
        }
    }
    facts.contact = once;
    Some(facts)
}

/// The mark this site puts on photos itself: `eno.vn` or `eno.forum`, with or without `https://` and `www.`.
fn is_our_mark(website: &str) -> bool {
    // Without the `u` flag `/i` compares capitals only, which for these letters is ASCII.
    let site = text::trim(website).to_ascii_lowercase();
    let site = site
        .strip_prefix("https://")
        .or_else(|| site.strip_prefix("http://"))
        .unwrap_or(&site);
    let site = site.strip_prefix("www.").unwrap_or(site);
    matches!(
        site.strip_suffix('/').unwrap_or(site),
        "eno.vn" | "eno.forum"
    )
}

/// The ways to reach the seller in the photo. Our own mark is none.
#[must_use]
pub fn seller_contact(f: &PhotoFacts) -> Vec<ContactKind> {
    let only_ours = !f.websites.is_empty() && f.websites.iter().all(|site| is_our_mark(site));
    let theirs = |kind: &ContactKind| !(only_ours && *kind == ContactKind::Website);
    f.contact.iter().copied().filter(theirs).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoRule {
    Ok,
    Flyer,
    Contact,
}

/// Why a photo is refused: [`PhotoRule`] without `Ok`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refused {
    Flyer,
    Contact,
}

impl Refused {
    pub const ALL: [Self; 2] = [Self::Flyer, Self::Contact];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flyer => "flyer",
            Self::Contact => "contact",
        }
    }
}

impl PhotoRule {
    #[must_use]
    pub const fn refused(self) -> Option<Refused> {
        match self {
            Self::Ok => None,
            Self::Flyer => Some(Refused::Flyer),
            Self::Contact => Some(Refused::Contact),
        }
    }
}

/// Which rules hold for this listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleOptions {
    pub flyer_rule: bool,
    pub contact_rule: bool,
}

#[must_use]
pub fn photo_rule(f: &PhotoFacts, o: RuleOptions) -> PhotoRule {
    if o.contact_rule && !seller_contact(f).is_empty() {
        return PhotoRule::Contact;
    }
    // The maker's own picture of the goods is no flyer of the seller.
    let flyer = f.kind != PhotoKind::CameraPhoto
        && f.promotes != Promotes::Product
        && (f.advertises || f.overlay_text == OverlayText::Large);
    if o.flyer_rule && flyer {
        PhotoRule::Flyer
    } else {
        PhotoRule::Ok
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoRead {
    pub facts: PhotoFacts,
    pub model: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoDecision {
    Ok,
    /// `confirmed`: two different models refuse it.
    Refused {
        rule: Refused,
        confirmed: bool,
    },
}

/// Two models that refuse decide; of two that disagree the milder one does; one alone only raises a doubt.
#[must_use]
pub fn decide_reads(reads: &[PhotoRead], o: RuleOptions) -> PhotoDecision {
    let mut refusing = reads
        .iter()
        .filter_map(|read| Some((read.model.as_str(), photo_rule(&read.facts, o).refused()?)));
    let Some((first, rule)) = refusing.next() else {
        return PhotoDecision::Ok;
    };
    if refusing.any(|(model, _)| model != first) {
        return PhotoDecision::Refused {
            rule,
            confirmed: true,
        };
    }
    if reads.iter().any(|read| read.model != first) {
        return PhotoDecision::Ok;
    }
    PhotoDecision::Refused {
        rule,
        confirmed: false,
    }
}

pub const PHOTO_MODEL: &str = FLASH_LITE_MODEL;
pub const PHOTO_MODELS: [&str; 2] = [PHOTO_MODEL, GEMINI_MODEL];
/// The second model is asked too when the first takes longer than this.
const HEDGE: Duration = Duration::from_secs(4);

#[must_use]
pub fn timeout_for(model: &str) -> Duration {
    Duration::from_secs(if model == PHOTO_MODEL { 10 } else { 15 })
}

#[must_use]
pub fn other_model(model: &str) -> &'static str {
    if model == PHOTO_MODEL {
        GEMINI_MODEL
    } else {
        PHOTO_MODEL
    }
}

/// Takes one read out of the budget before the model is asked. False: nothing is left.
pub trait Charge: Send + Sync {
    fn charge<'a>(&'a self, model: &'a str) -> BoxFuture<'a, bool>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    Budget,
    Unreadable,
    /// The error of the AI client, without the question.
    Failed(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Budget => "listing_photo_budget",
            Self::Unreadable => "listing_photo_unreadable_answer",
            Self::Failed(why) => why,
        })
    }
}

impl std::error::Error for ReadError {}

#[must_use]
pub fn is_budget_refused(e: &ReadError) -> bool {
    *e == ReadError::Budget
}

/// The question, and what the pass tells sellers.
#[derive(Default, Deserialize)]
pub(crate) struct Texts {
    instruction: String,
    ask: String,
    schema: Value,
    pub(crate) bells: Bells,
}

#[derive(Default, Deserialize)]
pub(crate) struct Bells {
    pub(crate) held: Bell,
    pub(crate) stripped: Bell,
    pub(crate) released: Bell,
}

#[derive(Default, Deserialize)]
pub(crate) struct Bell {
    pub(crate) title: TwoLanguages,
    pub(crate) body: TwoLanguages,
}

#[derive(Default, Deserialize)]
pub(crate) struct TwoLanguages {
    en: String,
    vi: String,
}

impl TwoLanguages {
    /// `pickLocale`: Vietnamese for `vi`, English for everybody else.
    pub(crate) fn for_locale(&self, locale: Option<&str>) -> &str {
        if locale == Some("vi") {
            &self.vi
        } else {
            &self.en
        }
    }
}

/// Compiled in, and a test reads it. None would mean no question at all, never one without its instructions.
pub(crate) static TEXTS: LazyLock<Option<Texts>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/listing-photo.json"))
        .map_err(|error| tracing::error!(%error, "listing-photo.json"))
        .ok()
});

fn question(jpeg: &[u8], model: &str) -> Option<GenRequest> {
    let texts = TEXTS.as_ref()?;
    let mut config = Map::new();
    let mut put = |name: &str, value: Value| config.insert(name.to_owned(), value);
    put("systemInstruction", json!(texts.instruction));
    put("responseMimeType", json!("application/json"));
    put("responseSchema", texts.schema.clone());
    put("maxOutputTokens", json!(2_048));
    put("thinkingConfig", json!({ "thinkingLevel": "LOW" }));
    let timeout = u64::try_from(timeout_for(model).as_millis()).unwrap_or(u64::MAX);
    put(
        "httpOptions",
        json!({ "timeout": timeout, "retryOptions": { "attempts": 1 } }),
    );
    Some(GenRequest {
        model: model.to_owned(),
        contents: json!([{ "role": "user", "parts": [
            { "inlineData": { "mimeType": "image/jpeg", "data": base64::encode(jpeg) } },
            { "text": texts.ask },
        ] }]),
        config,
    })
}

/// The answer as it came. Whoever stands behind the second model's name must not be the one behind the first.
pub async fn ask_photo_facts(ai: &Ai, jpeg: &[u8], model: &str) -> Result<Value, ReadError> {
    let question = question(jpeg, model)
        .ok_or_else(|| ReadError::Failed("listing-photo.json cannot be read".to_owned()))?;
    let second;
    let ai = if model == PHOTO_MODEL {
        ai
    } else {
        second = ai.as_second_reader();
        &second
    };
    let answer = ai
        .generate_content(&question, &CallOpts::default())
        .await
        .map_err(|error| ReadError::Failed(error.to_string()))?;
    js_json::parse(&answer.text).map_err(|_| ReadError::Unreadable)
}

pub async fn read_photo(
    ai: &Ai,
    jpeg: &[u8],
    model: &str,
    charge: &dyn Charge,
) -> Result<PhotoRead, ReadError> {
    if !charge.charge(model).await {
        return Err(ReadError::Budget);
    }
    let facts = parse_photo_facts(&ask_photo_facts(ai, jpeg, model).await?);
    Ok(PhotoRead {
        facts: facts.ok_or(ReadError::Unreadable)?,
        model: model.to_owned(),
    })
}

/// The first model, and the second one too once the first fails or takes long. What both said, if both were asked and answered. Without
/// budget for the first the second is not asked.
pub async fn hedged_read(
    ai: &Ai,
    jpeg: &[u8],
    charge: &dyn Charge,
) -> Result<Vec<PhotoRead>, ReadError> {
    let mut first = pin!(read_photo(ai, jpeg, PHOTO_MODEL, charge));
    let mut second = pin!(read_photo(ai, jpeg, GEMINI_MODEL, charge));
    let one = |read: Result<PhotoRead, ReadError>| read.map(|read| vec![read]);
    tokio::select! {
        read = &mut first => return match read {
            Err(ReadError::Budget) | Ok(_) => one(read),
            Err(_) => one(second.await),
        },
        () = tokio::time::sleep(HEDGE) => {}
    }
    let (first, second) = tokio::select! {
        read = &mut first => match read {
            Err(ReadError::Budget) => return Err(ReadError::Budget),
            read => (read, second.await),
        },
        read = &mut second => (first.await, read),
    };
    match (first, second) {
        (Ok(a), Ok(b)) => Ok(vec![a, b]),
        (Ok(read), Err(_)) | (Err(_), Ok(read)) => Ok(vec![read]),
        (_, Err(ReadError::Budget)) => Err(ReadError::Budget),
        (Err(error), Err(_)) => Err(error),
    }
}

const VINWONDERS_SELLER_ID: &str = "cmt6v9x4o00004fq4v6qokman";
const SDC_STORE_SELLER_ID: &str = "cmtckzkuc01wm01s7ub6f0xsi";

/// `PHOTO_CHECK_EXEMPT`: whose photos are never read.
pub const EXEMPT_CATEGORIES: [&str; 1] = ["teachers"];
pub const EXEMPT_SELLER_IDS: [&str; 2] = [VINWONDERS_SELLER_ID, SDC_STORE_SELLER_ID];
pub const EXEMPT_HANDLES: [&str; 1] = ["eno-trading"];
/// Category and subcategory, for shops nobody owns.
pub const EXEMPT_OWNERLESS_IN: [(&str, &str); 1] = [("services", "esim")];

#[derive(Clone, Copy, Debug, Default)]
pub struct ExemptInput<'a> {
    pub category: &'a str,
    pub subcategory: Option<&'a str>,
    pub seller_id: &'a str,
    pub handle: Option<&'a str>,
    pub ownerless: bool,
    pub official_partner: bool,
    pub owner_email: Option<&'a str>,
}

#[must_use]
pub fn photo_check_exempt(l: &ExemptInput<'_>) -> bool {
    let shelf = |s: &(&str, &str)| s.0 == l.category && Some(s.1) == l.subcategory;
    EXEMPT_CATEGORIES.contains(&l.category)
        || EXEMPT_SELLER_IDS.contains(&l.seller_id)
        || l.handle
            .is_some_and(|handle| EXEMPT_HANDLES.contains(&handle))
        || (l.ownerless && EXEMPT_OWNERLESS_IN.iter().any(shelf))
        || partner_photo_exempt(l.official_partner, l.owner_email)
}

/// A partner's photos are agreed on with the partner. An account the app stores test with is none, whatever its shop says.
#[must_use]
pub fn partner_photo_exempt(partner: bool, owner_email: Option<&str>) -> bool {
    partner && !is_review_seat_email(owner_email)
}

/// A job ad may be a poster.
#[must_use]
pub fn flyer_rule_for(cat: &str) -> bool {
    cat != "jobs"
}

#[cfg(test)]
#[path = "listing_photo_check_tests.rs"]
mod tests;
