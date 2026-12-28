//! `src/lib/identity/verify-decision.ts`: whether an identity document can be accepted, and the record of what was checked and what was
//! not. Its strings are stored as evidence. No caller sends provider signals or a residence date, so those branches are not here; without
//! a provider only a person can make a record `verified`.

use std::collections::{HashMap, HashSet};

use js_compat::{date, text};

/// The seller's legal tier, not the kind of document that was uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Vietnamese: an ID card may carry no expiry, and the law sets no validity floor.
    A,
    /// Foreign.
    B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HumanReview {
    Approved,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Verified,
    Rejected,
    Pending,
}

impl Status {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Rejected => "rejected",
            Self::Pending => "pending",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assurance {
    /// A person looked at the pictures and accepted them.
    ManualReview,
}

impl Assurance {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ManualReview => "manual_review",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    DocumentExpired,
    DocumentExpiryUnreadable,
    DocumentExpiresSoon,
    ManualReviewRejected,
}

impl RejectReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DocumentExpired => "document_expired",
            Self::DocumentExpiryUnreadable => "document_expiry_unreadable",
            Self::DocumentExpiresSoon => "document_expires_soon",
            Self::ManualReviewRejected => "manual_review_rejected",
        }
    }
}

/// `tier` and `now` have no default: the caller must say which rules apply, and when.
#[derive(Clone, Copy)]
pub struct TierBInput<'a> {
    pub tier: Tier,
    pub surname: &'a str,
    pub given_names: &'a str,
    /// `YYYY-MM-DD`; an empty text counts as absent.
    pub document_expiry: Option<&'a str>,
    /// True only when real check digits passed.
    pub mrz_valid: bool,
    pub account_name: &'a str,
    /// `None`: nobody has looked yet.
    pub human_review: Option<HumanReview>,
    /// The day of the review, in milliseconds since 1970: an approval must run the decision again with its own.
    pub now: i64,
}

/// It names a person: neither name may reach a log.
impl std::fmt::Debug for TierBInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TierBInput").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierBDecision {
    pub status: Status,
    pub assurance: Option<Assurance>,
    pub limitations: &'static [&'static str],
    /// The checks that ran and passed, in order.
    pub checks_passed: Vec<&'static str>,
    pub reject_reason: Option<RejectReason>,
}

const LIMITATIONS: &[&str] = &[
    "not_checked_against_stolen_document_registry",
    "issuing_authority_not_contacted",
    "epassport_chip_signature_not_verified",
    "holder_not_biometrically_bound_to_document",
];

/// A decision that ends before the last step does not record the missing biometric check.
const EARLY_LIMITATIONS: &[&str] = LIMITATIONS.split_at(3).0;

/// Facts about the document come before the name, so that a seller first hears what must be fixed first. A person's approval stands in for
/// a provider, never for the expiry rules.
#[must_use]
pub fn decide_tier_b(input: &TierBInput<'_>) -> TierBDecision {
    let foreign = input.tier == Tier::B;
    let mut passed = Vec::new();
    if input.mrz_valid {
        passed.push("mrz_checksums");
    }

    let given_expiry = input.document_expiry.filter(|v| !v.is_empty());
    let expiry = parse_iso_date(given_expiry);
    if expiry.is_none() && (given_expiry.is_some() || foreign) {
        return refused_early(passed, RejectReason::DocumentExpiryUnreadable);
    }
    if let Some(expiry) = expiry {
        let expiry = expiry as f64;
        // Valid through its last day in Vietnam.
        if expiry < ict_today(input.now) {
            return refused_early(passed, RejectReason::DocumentExpired);
        }
        passed.push("document_unexpired");
        if foreign {
            if expiry < minimum_validity_date(input.now) {
                return refused_early(passed, RejectReason::DocumentExpiresSoon);
            }
            passed.push("document_valid_6_months");
        }
    }

    // A name that does not match is a question for a person, not a refusal.
    if names_correspond(input.surname, input.given_names, input.account_name) {
        passed.push("name_matches_account");
    } else {
        match input.human_review {
            None => {
                return TierBDecision {
                    status: Status::Pending,
                    assurance: None,
                    limitations: EARLY_LIMITATIONS,
                    checks_passed: passed,
                    reject_reason: None,
                };
            }
            Some(HumanReview::Approved) => passed.push("name_mismatch_accepted_by_reviewer"),
            Some(HumanReview::Rejected) => {}
        }
    }

    // Check digits alone do not decide.
    let (status, assurance, reject_reason) = match input.human_review {
        None => (Status::Pending, None, None),
        Some(HumanReview::Rejected) => (
            Status::Rejected,
            None,
            Some(RejectReason::ManualReviewRejected),
        ),
        Some(HumanReview::Approved) => {
            passed.push("human_review_approved");
            (Status::Verified, Some(Assurance::ManualReview), None)
        }
    };
    TierBDecision {
        status,
        assurance,
        limitations: LIMITATIONS,
        checks_passed: passed,
        reject_reason,
    }
}

fn refused_early(checks_passed: Vec<&'static str>, reason: RejectReason) -> TierBDecision {
    TierBDecision {
        status: Status::Rejected,
        assurance: None,
        limitations: EARLY_LIMITATIONS,
        checks_passed,
        reject_reason: Some(reason),
    }
}

/// Strict `YYYY-MM-DD` as midnight UTC in milliseconds; `None` for any other text and for a day that does not exist.
#[must_use]
pub fn parse_iso_date(v: Option<&str>) -> Option<i64> {
    let v = v?;
    let shaped = v.len() == 10
        && v.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !shaped {
        return None;
    }
    let ms = date::parse(&format!("{v}T00:00:00Z")).ok()?;
    // JavaScript rolls 31 February over to 3 March; such a day is refused.
    let fields = date::utc_fields(ms)?;
    if v.get(5..7)?.parse() != Ok(fields.month + 1) || v.get(8..)?.parse() != Ok(fields.day) {
        return None;
    }
    Some(ms as i64)
}

/// Vietnam has no summer time, so the offset is exact.
fn ict_fields(now: i64) -> Option<date::Fields> {
    date::utc_fields(date::time_clip(now as f64) + 7.0 * 3_600_000.0)
}

fn utc_midnight(year: i64, month: u8, day: u8) -> f64 {
    let (month, day) = (f64::from(month), f64::from(day));
    date::utc(year as f64, month, day, 0.0, 0.0, 0.0, 0.0)
}

/// The Vietnamese calendar day of `now` as midnight UTC, like [`parse_iso_date`]. NaN when `now` is no JavaScript date.
fn ict_today(now: i64) -> f64 {
    ict_fields(now).map_or(f64::NAN, |f| utc_midnight(f.year, f.month, f.day))
}

/// The earliest expiry the law accepts for a foreign seller (Decree 248/2026, Art. 18.1.b): six calendar months from the review day in
/// Vietnam, cut to the last day of a shorter month.
fn minimum_validity_date(now: i64) -> f64 {
    const MONTHS: u8 = 6;
    let Some(f) = ict_fields(now) else {
        return f64::NAN;
    };
    // Day 0 of the month after is the last day of the target month.
    let last = date::utc_fields(utc_midnight(f.year, f.month + MONTHS + 1, 0));
    last.map_or(f64::NAN, |last| {
        utc_midnight(f.year, f.month + MONTHS, f.day.min(last.day))
    })
}

/// NFD without the combining marks U+0300 to U+036F, and `d` for `đ`, which NFD leaves whole.
fn without_diacritics(s: &str) -> String {
    text::nfd(s)
        .chars()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36f}'))
        .map(|c| if matches!(c, 'đ' | 'Đ') { 'd' } else { c })
        .collect()
}

/// One word as an ID's machine-readable lines write it: `A` to `Z` only.
#[must_use]
pub fn fold_name(s: &str) -> String {
    without_diacritics(s)
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn folded_words(s: &str, separator: fn(char) -> bool) -> Vec<String> {
    s.split(separator)
        .map(fold_name)
        .filter(|t| !t.is_empty())
        .collect()
}

fn is_filler_or_space(c: char) -> bool {
    c == '<' || text::is_space(c)
}

/// Hyphens too: an ID writes `JEAN-LUC` as `JEAN<LUC`.
fn is_word_separator(c: char) -> bool {
    is_filler_or_space(c) || matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}')
}

/// The lenient comparison that decides whether a person must look: every surname word is in the account name, and one of the two names
/// holds all words of the other. Never use it for a public claim; that is [`name_within_document`].
fn names_correspond(mrz_surname: &str, mrz_given: &str, account: &str) -> bool {
    let surname = folded_words(mrz_surname, is_filler_or_space);
    let given = folded_words(mrz_given, is_filler_or_space);
    let account: HashSet<String> = folded_words(account, is_filler_or_space)
        .into_iter()
        .collect();
    if surname.is_empty() || !surname.iter().all(|t| account.contains(t)) {
        return false;
    }
    let document: HashSet<String> = surname.into_iter().chain(given).collect();
    document.is_subset(&account) || account.is_subset(&document)
}

/// `None` when a word holds something folding would silently drop (another script, a digit, an emoji): that word is not on the document.
fn shown_name_words(s: &str) -> Option<Vec<String>> {
    let written = |c: char| {
        c.is_ascii_alphabetic()
            || matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{2bc}' | '.' | ',')
    };
    // Split first: a separator that only appears through NFD does not split.
    s.split(is_word_separator)
        .filter(|word| !word.is_empty())
        .all(|word| {
            // A word of combining marks alone folds away too, so it is refused, not skipped.
            let bare = without_diacritics(word);
            !bare.is_empty() && bare.chars().all(written)
        })
        .then(|| folded_words(s, is_word_separator))
}

/// The strict comparison behind the public "Identity verified": the shown name may leave out middle names but adds nothing. It holds every
/// surname word, each word at most as often as the document, and a given name that says more than Văn or Thị where there is one.
#[must_use]
pub fn name_within_document(doc_surname: &str, doc_given: &str, shown: &str) -> bool {
    let surname = folded_words(doc_surname, is_word_separator);
    let given = folded_words(doc_given, is_word_separator);
    let Some(shown) = shown_name_words(shown) else {
        return false;
    };
    if surname.is_empty() || !surname.iter().all(|t| shown.contains(t)) {
        return false;
    }
    let generic = |t: &String| t == "VAN" || t == "THI";
    let only_generic = given.iter().all(generic);
    let names_someone = |t: &String| given.contains(t) && (only_generic || !generic(t));
    if !given.is_empty() && !shown.iter().any(names_someone) {
        return false;
    }
    let mut left: HashMap<&str, usize> = HashMap::new();
    for t in surname.iter().chain(&given) {
        *left.entry(t).or_default() += 1;
    }
    shown.iter().all(|t| {
        left.get_mut(t.as_str())
            .and_then(|n| n.checked_sub(1).map(|rest| *n = rest))
            .is_some()
    })
}

#[cfg(test)]
#[path = "identity_verify_decision_tests.rs"]
mod tests;
