//! `src/lib/publish-guard.ts`; unit `shared:lib#43`, note `shared-lib-43.md`.
//!
//! What stops a listing from being published: too few photos, a way to be reached in its text, a banned word, no place, an account that may
//! not. ⛔ The post form runs the TypeScript: both must refuse the same. The patterns are its own, in JavaScript's syntax.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use js_compat::text::{nfc, nfd, to_lower_case, trim, trim_start, utf16_len, utf16_truncate};
use regress::Regex;
use serde::Deserialize;

use crate::compliance_account_state::VerificationStatus;
use crate::fold::fold;
use crate::geo::has_real_coords;
use crate::image_hash_url::{SAME_ANGLE_THRESHOLD, count_distinct_angles};
use crate::phone::contains_phone_number;
use crate::utils::no_odd_letters;

/// Why a listing may not be published, in the order of the TypeScript type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishBlockCode {
    IdentityUnverified,
    IdentityPending,
    IdentityExpired,
    IdentitySuspended,
    IdentitySignInRequired,
    AccountRestricted,
    ReleasedChargeListingCap,
    PhotoRequired,
    PhotosMin,
    BannedWords,
    ContactInText,
    ContactInName,
    DuplicateListing,
    LocationRequired,
    CategoryNotPostable,
    TeacherProfileInstead,
    ProviderLicenceRequired,
    ProviderLicenceInvalid,
    JobResidenceWording,
    JobDiscrimination,
    JobCandidateFee,
    JobAdultVenue,
    PhotoNotAllowed,
    PriceRequired,
    NotAListing,
    PricePlaceholder,
    ListingCheckLimit,
    HomeRentalCategory,
    ApplyByRequired,
    ApplyByInvalid,
}

impl PublishBlockCode {
    /// The code as clients read it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IdentityUnverified => "identity_unverified",
            Self::IdentityPending => "identity_pending",
            Self::IdentityExpired => "identity_expired",
            Self::IdentitySuspended => "identity_suspended",
            Self::IdentitySignInRequired => "identity_sign_in_required",
            Self::AccountRestricted => "account_restricted",
            Self::ReleasedChargeListingCap => "released_charge_listing_cap",
            Self::PhotoRequired => "photo_required",
            Self::PhotosMin => "photos_min",
            Self::BannedWords => "banned_words",
            Self::ContactInText => "contact_in_text",
            Self::ContactInName => "contact_in_name",
            Self::DuplicateListing => "duplicate_listing",
            Self::LocationRequired => "location_required",
            Self::CategoryNotPostable => "category_not_postable",
            Self::TeacherProfileInstead => "teacher_profile_instead",
            Self::ProviderLicenceRequired => "provider_licence_required",
            Self::ProviderLicenceInvalid => "provider_licence_invalid",
            Self::JobResidenceWording => "job_residence_wording",
            Self::JobDiscrimination => "job_discrimination",
            Self::JobCandidateFee => "job_candidate_fee",
            Self::JobAdultVenue => "job_adult_venue",
            Self::PhotoNotAllowed => "photo_not_allowed",
            Self::PriceRequired => "price_required",
            Self::NotAListing => "not_a_listing",
            Self::PricePlaceholder => "price_placeholder",
            Self::ListingCheckLimit => "listing_check_limit",
            Self::HomeRentalCategory => "home_rental_category",
            Self::ApplyByRequired => "apply_by_required",
            Self::ApplyByInvalid => "apply_by_invalid",
        }
    }
}

/// The codes that concern who posts, not what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentityBlockCode {
    Unverified,
    Pending,
    Expired,
    Suspended,
    SignInRequired,
}

impl IdentityBlockCode {
    pub const ALL: [Self; 5] = [
        Self::Unverified,
        Self::Pending,
        Self::Expired,
        Self::Suspended,
        Self::SignInRequired,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        PublishBlockCode::of_identity(self).as_str()
    }

    /// `isIdentityBlockCode`, for a code that is text.
    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == code)
    }
}

impl PublishBlockCode {
    #[must_use]
    pub const fn of_identity(code: IdentityBlockCode) -> Self {
        match code {
            IdentityBlockCode::Unverified => Self::IdentityUnverified,
            IdentityBlockCode::Pending => Self::IdentityPending,
            IdentityBlockCode::Expired => Self::IdentityExpired,
            IdentityBlockCode::Suspended => Self::IdentitySuspended,
            IdentityBlockCode::SignInRequired => Self::IdentitySignInRequired,
        }
    }

    #[must_use]
    pub const fn identity(self) -> Option<IdentityBlockCode> {
        match self {
            Self::IdentityUnverified => Some(IdentityBlockCode::Unverified),
            Self::IdentityPending => Some(IdentityBlockCode::Pending),
            Self::IdentityExpired => Some(IdentityBlockCode::Expired),
            Self::IdentitySuspended => Some(IdentityBlockCode::Suspended),
            Self::IdentitySignInRequired => Some(IdentityBlockCode::SignInRequired),
            _ => None,
        }
    }
}

/// `PublishBlockedError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishBlocked {
    pub code: PublishBlockCode,
    pub detail: Option<String>,
}

impl PublishBlocked {
    #[must_use]
    pub fn with(code: PublishBlockCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: Some(detail.into()),
        }
    }
}

impl From<PublishBlockCode> for PublishBlocked {
    fn from(code: PublishBlockCode) -> Self {
        Self { code, detail: None }
    }
}

impl std::fmt::Display for PublishBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code.as_str())
    }
}

impl std::error::Error for PublishBlocked {}

type Checked = Result<(), PublishBlocked>;

/// `JOB_TEXT_BLOCK_CODES`: what the screen of a job's text refuses.
pub const JOB_TEXT_BLOCK_CODES: [PublishBlockCode; 4] = [
    PublishBlockCode::JobResidenceWording,
    PublishBlockCode::JobDiscrimination,
    PublishBlockCode::JobCandidateFee,
    PublishBlockCode::JobAdultVenue,
];

#[must_use]
pub fn is_job_text_block_code(c: &str) -> bool {
    JOB_TEXT_BLOCK_CODES.iter().any(|code| code.as_str() == c)
}

pub const MIN_IMAGE_ANGLES: u8 = 3;
const SINGLE_PHOTO_GOODS: [&str; 12] = [
    "moving-sale",
    "furniture-appliances",
    "electronics",
    "fashion-beauty",
    "sports",
    "baby-kids",
    "books-stationery",
    "hobbies-sports",
    "pets",
    "community-events",
    "tickets-travel",
    "food-drink",
];
/// Three photos in this one aisle of a single-photo category, and in the category while the aisle is not known.
const THREE_PHOTO_SUBCATEGORY: (&str, &str) = ("electronics", "phones-tablets");

/// A pattern of the TypeScript. `None` only if it does not compile, and a test says that they all do.
/// One with `i` and without `u` looks at [`no_odd_letters`] of a text.
type Pattern = LazyLock<Option<Regex>>;

fn found(pattern: &Pattern, text: &str) -> bool {
    pattern.as_ref().is_some_and(|re| re.find(text).is_some())
}

static NAMES_A_PHONE: Pattern = LazyLock::new(|| {
    Regex::with_flags(r"iphone|ipad(?![a-z])|smartphone|điện thoại|dien thoai|(?:galaxy|samsung) (?:galaxy )?(?:[saz]\d|note|fold|flip|ultra)|pixel \d|xiaomi \d|redmi|oppo (?:reno|find|a\d)", "i").ok()
});

/// How many different photos a listing needs.
#[must_use]
pub fn min_photos_for(cat: Option<&str>, sub: Option<&str>, title: Option<&str>) -> u8 {
    let sub = sub.filter(|sub| !sub.is_empty());
    match cat {
        Some("jobs") => 0,
        Some("services") => 1,
        Some(cat) if SINGLE_PHOTO_GOODS.contains(&cat) => {
            let (strict, aisle) = THREE_PHOTO_SUBCATEGORY;
            let names_a_phone =
                || title.is_some_and(|title| found(&NAMES_A_PHONE, &no_odd_letters(&nfc(title))));
            let three = (cat == strict && (sub.is_none() || sub == Some(aisle)))
                || (sub != Some("accessories") && names_a_phone());
            if three { MIN_IMAGE_ANGLES } else { 1 }
        }
        _ => MIN_IMAGE_ANGLES,
    }
}

/// Not a job and not a service.
#[must_use]
pub fn sells_an_object(cat: Option<&str>) -> bool {
    !matches!(cat, Some("jobs" | "services"))
}

/// What an account that was held once may still publish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleasedCharge {
    pub waives_restricted: bool,
    pub remaining: i64,
}

/// What the check before publishing reads. The first text is the title.
#[derive(Clone, Debug, Default)]
pub struct PublishInput<'a> {
    pub trust_tier: Option<&'a str>,
    pub verification_status: Option<&'a str>,
    pub released_charge: Option<ReleasedCharge>,
    pub images: &'a [String],
    pub texts: &'a [Option<&'a str>],
    pub category_slug: Option<&'a str>,
    pub subcategory_slug: Option<&'a str>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub district: Option<&'a str>,
    pub imported: bool,
}

/// The first reason in this order: who, how many photos, what the texts say, where.
///
/// # Errors
/// The refusal.
pub fn assert_publishable(i: &PublishInput<'_>) -> Checked {
    publishable(i, &contains_phone_number)
}

pub(crate) fn publishable(i: &PublishInput<'_>, phone: &dyn Fn(&str) -> bool) -> Checked {
    assert_identity_verified(i.verification_status)?;
    let charge = i.released_charge;
    if i.trust_tier == Some("restricted") && !charge.is_some_and(|c| c.waives_restricted) {
        return Err(PublishBlockCode::AccountRestricted.into());
    }
    if charge.is_some_and(|c| c.remaining <= 0) {
        return Err(PublishBlockCode::ReleasedChargeListingCap.into());
    }
    let angles = AngleOpts {
        imported: i.imported,
        subcategory_slug: i.subcategory_slug,
        title: i.texts.first().copied().flatten(),
    };
    assert_enough_angles(i.images, i.category_slug, angles)?;
    clean_texts(i.texts, phone)?;
    assert_has_location(i.district, i.lat, i.lng)
}

/// `None`: nobody asked for it.
///
/// # Errors
/// The refusal.
pub fn assert_identity_verified(s: Option<&str>) -> Checked {
    match s.and_then(identity_block_code_for) {
        Some(code) => Err(PublishBlockCode::of_identity(code).into()),
        None => Ok(()),
    }
}

/// `None` for `verified`.
#[must_use]
pub fn identity_block_code_for(s: &str) -> Option<IdentityBlockCode> {
    match VerificationStatus::parse(s) {
        Some(VerificationStatus::Verified) => None,
        Some(VerificationStatus::Pending) => Some(IdentityBlockCode::Pending),
        Some(VerificationStatus::Expired) => Some(IdentityBlockCode::Expired),
        Some(VerificationStatus::Revoked) => Some(IdentityBlockCode::Suspended),
        Some(VerificationStatus::Unverified | VerificationStatus::Rejected) | None => {
            Some(IdentityBlockCode::Unverified)
        }
    }
}

/// # Errors
/// The refusal.
pub fn assert_has_location(district: Option<&str>, lat: Option<f64>, lng: Option<f64>) -> Checked {
    if district.is_some_and(|d| !trim(d).is_empty()) || has_real_coords(lat, lng) {
        return Ok(());
    }
    Err(PublishBlockCode::LocationRequired.into())
}

/// `externalId` prefixes of the partners whose goods come with one photo.
pub const ONE_PHOTO_IMPORT_PREFIXES: [&str; 9] = [
    "fb:",
    "hagasmartech:",
    "fpt-internet:",
    "karplus:",
    "carbi:",
    "ankhanhtravel:",
    "quehuong:",
    "dungmotorbikes:",
    "phuong-nam-motobike:",
];

#[must_use]
pub fn is_one_photo_import(id: Option<&str>) -> bool {
    id.is_some_and(|id| ONE_PHOTO_IMPORT_PREFIXES.iter().any(|p| id.starts_with(p)))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AngleOpts<'a> {
    /// An imported row needs one photo at most.
    pub imported: bool,
    pub subcategory_slug: Option<&'a str>,
    pub title: Option<&'a str>,
}

/// # Errors
/// The refusal: no photo at all, or too few that differ.
pub fn assert_enough_angles<S: AsRef<str>>(
    images: &[S],
    cat: Option<&str>,
    o: AngleOpts<'_>,
) -> Checked {
    let floor = min_photos_for(cat, o.subcategory_slug, o.title);
    let min = if o.imported { floor.min(1) } else { floor };
    if min == 0 {
        return Ok(());
    }
    if images.is_empty() {
        return Err(PublishBlockCode::PhotoRequired.into());
    }
    let images: Vec<String> = images.iter().map(|url| url.as_ref().to_owned()).collect();
    if count_distinct_angles(&images, SAME_ANGLE_THRESHOLD) < usize::from(min) {
        return Err(PublishBlockCode::PhotosMin.into());
    }
    Ok(())
}

/// # Errors
/// The refusal; its detail is `phone`, `contact` or the banned word.
pub fn assert_clean_texts(t: &[Option<&str>]) -> Checked {
    clean_texts(t, &contains_phone_number)
}

fn clean_texts(texts: &[Option<&str>], phone: &dyn Fn(&str) -> bool) -> Checked {
    texts
        .iter()
        .flatten()
        .try_for_each(|text| clean(text, PublishBlockCode::ContactInText, phone))
}

/// # Errors
/// The refusal; its detail is `phone`, `contact` or the banned word.
pub fn assert_clean_contact_name(n: Option<&str>) -> Checked {
    clean(
        n.unwrap_or(""),
        PublishBlockCode::ContactInName,
        &contains_phone_number,
    )
}

pub(crate) fn clean(
    text: &str,
    contact: PublishBlockCode,
    phone: &dyn Fn(&str) -> bool,
) -> Checked {
    if text.is_empty() {
        return Ok(());
    }
    if phone(text) {
        return Err(PublishBlocked::with(contact, "phone"));
    }
    if contains_contact_info(text) {
        return Err(PublishBlocked::with(contact, "contact"));
    }
    match find_banned_word(text) {
        Some(word) => Err(PublishBlocked::with(PublishBlockCode::BannedWords, word)),
        None => Ok(()),
    }
}

/// A name that may be shown: one with a way to reach its owner is masked, or empty when nothing of it is left.
#[must_use]
pub fn public_safe_name(n: Option<&str>) -> String {
    safe_name(n.unwrap_or(""), &contains_phone_number)
}

pub(crate) fn safe_name(name: &str, phone: &dyn Fn(&str) -> bool) -> String {
    let name = trim(name);
    if name.is_empty() || (!contains_contact_info(name) && !phone(name)) {
        return name.to_owned();
    }
    let local = trim(name.split('@').next().unwrap_or(""));
    if utf16_len(local) < 2 {
        return String::new();
    }
    format!("{}***", utf16_truncate(local, 2))
}

fn pattern(source: &str, flags: &str) -> Option<Regex> {
    Regex::with_flags(source, flags).ok()
}

const TOP_LEVEL: &str = r"(?:com|net|org|vn|io|co|info|mail|edu|gov)\b";
/// What follows the `@` or the "at" of an address that is written apart.
const APART: &str = r"[ \t]{0,4}[)\]]?[ \t]{0,4}[a-z0-9-]{2,64}[ \t]{0,4}[([]?[ \t]{0,4}";
/// What stands before it.
const LOCAL: &str = r"[a-z0-9._%+-]{2,64}[ \t]{0,4}[([]?[ \t]{0,4}";

fn at_sign() -> String {
    format!(r"@{APART}(?:\.|\bdot\b|\bcham\b)[ \t]{{0,4}}[)\]]?[ \t]{{0,4}}{TOP_LEVEL}")
}

fn at_word() -> String {
    format!(r"\bat\b{APART}(?:\bdot\b|\bcham\b)[ \t]{{0,4}}[)\]]?[ \t]{{0,4}}{TOP_LEVEL}")
}

static EMAIL: Pattern = LazyLock::new(|| pattern(r"[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}", "i"));
// The second half alone comes first: it starts at a sign or a word that few texts have, the whole pattern at every letter.
static AT_SIGN_REST: Pattern = LazyLock::new(|| pattern(&at_sign(), "i"));
static AT_WORD_REST: Pattern = LazyLock::new(|| pattern(&at_word(), "i"));
static EMAIL_OBF_AT_SIGN: Pattern =
    LazyLock::new(|| pattern(&(LOCAL.to_owned() + &at_sign()), "i"));
static EMAIL_OBF_AT_WORD: Pattern =
    LazyLock::new(|| pattern(&(LOCAL.to_owned() + &at_word()), "i"));
static LINK: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:https?:\/\/|www\.)\S+|\b[a-z0-9-]{2,}\.(?:com|net|org|io|info|shop|store|xyz)\b",
        "i",
    )
});
static LINK_REST: Pattern = LazyLock::new(|| {
    pattern(
        r"\bhttps?:\/\/|\bwww\.|\.(?:com|net|org|io|info|shop|store|xyz)\b",
        "i",
    )
});
static HANDLE: Pattern = LazyLock::new(|| pattern(r"(?:^|\s)@[a-z0-9._]{3,}", ""));
static SOCIAL: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:zalo|whatsapp|telegram|wechat|viber|messenger|facebook|instagram|tiktok)\b\s*[:@#]\s*[\w.+-]{2,}",
        "i",
    )
});
static HOUSE: Pattern = LazyLock::new(|| pattern(r"\bsố\s*nhà\s*\d{1,4}\b", "iu"));

/// [`EMAIL`] finds something. The same question without going back over a long run of letters.
fn has_email(text: &str) -> bool {
    let bytes = text.as_bytes();
    let is_local = |b: u8| b.is_ascii_alphanumeric() || b"._%+-".contains(&b);
    let is_domain = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    text.match_indices('@').any(|(at, _)| {
        let named = at
            .checked_sub(1)
            .is_some_and(|before| is_local(bytes[before]));
        let domain = &bytes[at + 1..];
        let end = domain
            .iter()
            .position(|b| !is_domain(*b))
            .unwrap_or(domain.len());
        let domain = &domain[..end];
        named
            && domain
                .windows(3)
                .skip(1)
                .any(|three| three[0] == b'.' && three[1..].iter().all(u8::is_ascii_alphabetic))
    })
}

/// An address, a link, a handle or a house number. A telephone number is asked for elsewhere: [`contains_phone_number`].
#[must_use]
pub fn contains_contact_info(t: &str) -> bool {
    if t.is_empty() {
        return false;
    }
    let f = fold(t);
    let (f, plain) = (no_odd_letters(&f), no_odd_letters(t));
    has_email(t)
        || (found(&AT_SIGN_REST, &f) && found(&EMAIL_OBF_AT_SIGN, &f))
        || (found(&AT_WORD_REST, &f) && found(&EMAIL_OBF_AT_WORD, &f))
        || (found(&LINK_REST, &plain) && found(&LINK, &plain))
        || (t.contains('@') && found(&HANDLE, &plain))
        || found(&SOCIAL, &plain)
        || found(&HOUSE, t)
}

/// Where the text says how to reach somebody, in UTF-16 units as in TypeScript, by their start. Two of them may overlap.
#[must_use]
pub fn find_contact_spans(t: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let plain = no_odd_letters(t);
    let plain = plain.as_ref();
    let patterns = [
        (&SOCIAL, plain, true),
        (&EMAIL, plain, has_email(t)),
        (&LINK, plain, found(&LINK_REST, plain)),
        (&HANDLE, plain, t.contains('@')),
        (&HOUSE, t, true),
    ];
    for (pattern, text, _) in patterns.into_iter().filter(|(.., possible)| *possible) {
        for hit in pattern.iter().flat_map(|re| re.find_iter(text)) {
            let found = &t[hit.range()];
            let start = hit.end() - trim_start(found).len();
            spans.push(utf16_len(&t[..start])..utf16_len(&t[..hit.end()]));
        }
    }
    spans.sort_by_key(|span: &Range<usize>| span.start);
    spans
}

#[derive(Deserialize)]
struct BannedWords {
    /// `BANNED_WORDS`, folded.
    banned: Vec<String>,
    /// `BANNED_ACCENTED`
    accented: HashMap<String, Vec<String>>,
}

static BANNED: LazyLock<TermMatcher> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/publish-words.json"))
        .map(|words: BannedWords| {
            TermMatcher::new(words.banned, words.accented, TermOpts::default())
        })
        .inspect_err(|error| tracing::error!(%error, "publish-words.json"))
        .unwrap_or_default()
});

/// The first banned word, accents ignored.
#[must_use]
pub fn find_banned_word(t: &str) -> Option<&'static str> {
    BANNED.folded(t)
}

/// The first banned word that the accents do not make another one: "ban dam" is a bed cover when it is written "bàn đạm".
#[must_use]
pub fn find_banned_word_accent_aware(t: &str) -> Option<&'static str> {
    BANNED.accent_aware(t)
}

#[derive(Clone, Debug, Default)]
pub struct TermOpts {
    /// Terms that count only with their own accents.
    pub accented_only: HashSet<String>,
    /// Look for a term at every place, also inside one that was found.
    pub overlapping: bool,
}

/// `buildTermMatcher`: finds folded terms as whole words. The first in the text wins, and at one place the first of the list.
#[derive(Clone, Debug, Default)]
pub struct TermMatcher {
    terms: Vec<String>,
    accented: HashMap<String, Vec<String>>,
    opts: TermOpts,
}

/// `\b` between two bytes of UTF-8: only ASCII makes a word.
fn is_edge(text: &[u8], at: usize) -> bool {
    let is_word = |at: Option<usize>| {
        at.and_then(|at| text.get(at))
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    };
    is_word(at.checked_sub(1)) != is_word(Some(at))
}

impl TermMatcher {
    /// The terms folded already, the accented spellings by their term.
    #[must_use]
    pub fn new(terms: Vec<String>, accented: HashMap<String, Vec<String>>, opts: TermOpts) -> Self {
        Self {
            terms,
            accented,
            opts,
        }
    }

    fn at(&self, folded: &str, at: usize) -> Option<&str> {
        let text = folded.as_bytes();
        if !is_edge(text, at) {
            return None;
        }
        let rest = text.get(at..)?;
        let term = self
            .terms
            .iter()
            .find(|term| rest.starts_with(term.as_bytes()) && is_edge(text, at + term.len()));
        term.map(String::as_str)
    }

    #[must_use]
    pub fn folded(&self, value: &str) -> Option<&str> {
        let folded = fold(value);
        (0..folded.len()).find_map(|at| self.at(&folded, at))
    }

    /// Each term that is there, once.
    fn hits(&self, folded: &str) -> Vec<&str> {
        let mut hits = Vec::new();
        let mut at = 0;
        while at < folded.len() {
            let Some(term) = self.at(folded, at) else {
                at += 1;
                continue;
            };
            if !hits.contains(&term) {
                hits.push(term);
            }
            at += if self.opts.overlapping {
                1
            } else {
                term.len().max(1)
            };
        }
        hits
    }

    /// As [`Self::folded`], but a word with accents counts only when they can be the term's own. A term without a known accented
    /// spelling counts as it stands.
    #[must_use]
    pub fn accent_aware(&self, value: &str) -> Option<&str> {
        let hits = self.hits(&fold(value));
        if hits.is_empty() {
            return None;
        }
        let accented = is_accented(value);
        let raw = if accented {
            tokens_of(value)
        } else {
            Vec::new()
        };
        let folded: Vec<String> = raw.iter().map(|word| fold(word)).collect();
        hits.into_iter().find(|term| {
            let strict = self.opts.accented_only.contains(*term);
            match self.accented.get(*term) {
                Some(spellings) if accented => spelled(term, spellings, strict, &raw, &folded),
                _ => !strict,
            }
        })
    }
}

/// One of the places where the folded words are the term has accents that fit a spelling.
fn spelled(
    term: &str,
    spellings: &[String],
    strict: bool,
    raw: &[String],
    folded: &[String],
) -> bool {
    let want: Vec<&str> = term.split(' ').collect();
    let known: Vec<Vec<Option<Signature>>> = spellings
        .iter()
        .map(|spelling| spelling.split(' ').map(signature).collect())
        .collect();
    let mut located = false;
    for (words, plain) in raw.windows(want.len()).zip(folded.windows(want.len())) {
        if plain != want {
            continue;
        }
        located = true;
        // Not strict: a word without accents fits every spelling, and so does one whose accents are no Vietnamese syllable's.
        let here: Vec<Option<Signature>> = words
            .iter()
            .map(|word| {
                (strict || is_accented(word))
                    .then(|| signature(word))
                    .flatten()
            })
            .collect();
        let fits = known.iter().any(|spelling| {
            spelling.iter().enumerate().all(|(at, sound)| {
                match here.get(at) {
                    Some(Some(word)) => sound.as_ref() == Some(word),
                    // A spelling with more words than the term: TypeScript compares with nothing there.
                    None => false,
                    Some(None) => !strict,
                }
            })
        });
        if fits {
            return true;
        }
    }
    // The words stand apart by something that is no space: nobody can say how they are accented.
    !located && !strict
}

fn is_combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

fn is_accented(raw: &str) -> bool {
    nfd(raw)
        .chars()
        .any(|c| is_combining(c) || matches!(c, 'đ' | 'Đ'))
}

static MARK: Pattern = LazyLock::new(|| pattern(r"^\p{M}", "u"));
static BETWEEN_WORDS: Pattern = LazyLock::new(|| pattern(r"[^\p{L}\p{M}\p{N}]+", "u"));

fn tokens_of(raw: &str) -> Vec<String> {
    let raw = nfc(raw);
    let mut words = Vec::new();
    let mut from = 0;
    for gap in BETWEEN_WORDS.iter().flat_map(|re| re.find_iter(&raw)) {
        words.push(&raw[from..gap.start()]);
        from = gap.end();
    }
    words.push(&raw[from..]);
    let words = words.into_iter().filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}

/// The letters of a syllable, its marks in order, each once, and whether there is a `đ`. So the order in which the marks were typed, and
/// the letter that bears the tone, make no difference.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Signature {
    letters: String,
    marks: Vec<char>,
    d: bool,
}

/// `None` for what is no Vietnamese syllable: another mark, two tones, or a mark at the start.
fn signature(word: &str) -> Option<Signature> {
    let word = to_lower_case(&nfd(word));
    if found(&MARK, &word) {
        return None;
    }
    let mut marks: Vec<char> = word.chars().filter(|c| is_combining(*c)).collect();
    marks.sort_unstable();
    marks.dedup();
    let is_tone = |c: &char| matches!(c, '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}');
    let is_vowel_mark = |c: &char| matches!(c, '\u{302}' | '\u{306}' | '\u{31b}');
    if !marks.iter().all(|c| is_tone(c) || is_vowel_mark(c))
        || marks.iter().filter(|c| is_tone(c)).count() > 1
    {
        return None;
    }
    let letters = word.chars().filter(|c| !is_combining(*c));
    Some(Signature {
        letters: letters.map(|c| if c == 'đ' { 'd' } else { c }).collect(),
        marks,
        d: word.contains('đ'),
    })
}

#[cfg(test)]
#[path = "publish_guard_tests.rs"]
pub(crate) mod tests;
