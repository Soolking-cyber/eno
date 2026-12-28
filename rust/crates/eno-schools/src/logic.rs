//! `src/lib/schools/logic.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! Everything that turns rows into a public number, and the screen of a review's text.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{cmp::Ordering, collections::HashMap, sync::LazyLock};

use eno_base::{
    fold::fold,
    schools_constants::{
        Label, PAY_MAX_AGE_YEARS, PAY_MIN_REPORTS, ROLE_LABEL, ROLES, TENURE_LABEL, TENURES,
    },
};
use eno_db::DbTime;
use js_compat::{
    number::round,
    order::{Collation, LocaleOrder, compare_utf16},
    text::is_space,
};
use time::{Date, Month};

/// `PayReport.payPeriod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PayPeriod {
    Hour,
    Month,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayReport {
    pub pay_vnd: i32,
    pub pay_period: PayPeriod,
    pub created_at: DbTime,
    /// The account's id as text.
    pub profile_id: String,
}

/// Below the floor a period has a count and no range; above it a range and no count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaySummary {
    Hidden { period: PayPeriod, n: usize },
    Shown { period: PayPeriod, lo: i64, hi: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchoolSort {
    Top,
    Net,
    Reviews,
    Hiring,
    Name,
}

impl SchoolSort {
    /// `isSchoolSort`: `None` for anything that is not one of `SCHOOL_SORTS`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "top" => Some(Self::Top),
            "net" => Some(Self::Net),
            "reviews" => Some(Self::Reviews),
            "hiring" => Some(Self::Hiring),
            "name" => Some(Self::Name),
            _ => None,
        }
    }
}

/// What a comparator reads of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RankRow<'a> {
    pub name: &'a str,
    pub up: i64,
    pub down: i64,
    pub reviews: i64,
    pub jobs: i64,
}

static BY_NAME: LazyLock<Option<LocaleOrder>> =
    LazyLock::new(|| LocaleOrder::new(Collation::Default));

/// `a.localeCompare(b)`.
pub(crate) fn name_order(a: &str, b: &str) -> Ordering {
    // `new` fails only without the compiled tables, which the tests rule out.
    BY_NAME
        .as_ref()
        .map_or_else(|| compare_utf16(a, b), |order| order.compare(a, b))
}

/// The comparator of each sort. Ties fall through to more votes, then the name, so the order is stable.
#[must_use]
pub fn compare_schools(sort: SchoolSort, a: &RankRow<'_>, b: &RankRow<'_>) -> Ordering {
    let by_name = || name_order(a.name, b.name);
    let by_votes = || (b.up + b.down).cmp(&(a.up + a.down));
    let by_net = || (b.up - b.down).cmp(&(a.up - a.down));
    let by_score = || {
        wilson_lower(b.up, b.down)
            .partial_cmp(&wilson_lower(a.up, a.down))
            .unwrap_or(Ordering::Equal)
    };
    match sort {
        SchoolSort::Top => by_score()
            .then_with(by_net)
            .then_with(by_votes)
            .then_with(by_name),
        SchoolSort::Net => by_net().then_with(by_votes).then_with(by_name),
        SchoolSort::Reviews => b
            .reviews
            .cmp(&a.reviews)
            .then_with(by_score)
            .then_with(by_net)
            .then_with(by_name),
        SchoolSort::Hiring => b
            .jobs
            .cmp(&a.jobs)
            .then_with(by_score)
            .then_with(by_net)
            .then_with(by_name),
        SchoolSort::Name => by_name(),
    }
}

/// Legal-form words, removed only as whole words. (`co phan` and `viet nam` are removed before the split.)
const LEGAL_WORDS: [&str; 16] = [
    "co",
    "company",
    "ltd",
    "limited",
    "jsc",
    "llc",
    "inc",
    "corp",
    "corporation",
    "plc",
    "group",
    "cong",
    "ty",
    "tnhh",
    "mtv",
    "vietnam",
];

/// The fold with every run of anything but `a-z`, `0-9` and space as one space.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut other = false;
    for c in fold(text).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ' {
            out.push(c);
            other = false;
        } else if !other {
            out.push(' ');
            other = true;
        }
    }
    out
}

/// An employer name as `SchoolAlias.alias` holds it, for an exact match.
#[must_use]
pub fn norm_employer(name: Option<&str>) -> String {
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        return String::new();
    };
    let replaced = fold(name).replace('&', " and ");
    let words: Vec<String> = plain(&replaced)
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let joined = format!(" {} ", words.join(" "))
        .replace(" co phan ", " ")
        .replace(" viet nam ", " ");
    let mut words: Vec<&str> = joined
        .split(' ')
        .filter(|word| !word.is_empty() && !LEGAL_WORDS.contains(word))
        .collect();
    if words.first() == Some(&"the") {
        words.remove(0);
    }
    words.join(" ")
}

/// Names too generic to identify one school. Compared after [`norm_employer`].
const GENERIC_EMPLOYERS: [&str; 60] = [
    "school",
    "schools",
    "international school",
    "international schools",
    "bilingual school",
    "international bilingual school",
    "private school",
    "public school",
    "public schools",
    "kindergarten",
    "preschool",
    "primary school",
    "high school",
    "english",
    "english center",
    "english centre",
    "english school",
    "english language center",
    "english language centre",
    "language center",
    "language centre",
    "language school",
    "foreign language center",
    "foreign language centre",
    "academy",
    "education",
    "university",
    "college",
    "institute",
    "center",
    "centre",
    "training center",
    "training centre",
    "confidential",
    "private",
    "employer",
    "recruiter",
    "agency",
    "client",
    "our client",
    "partner school",
    "partner schools",
    "trung tam anh ngu",
    "trung tam ngoai ngu",
    "truong quoc te",
    "anh ngu",
    "ngoai ngu",
    "truong hoc",
    "giao duc",
    "american school",
    "british school",
    "australian school",
    "canadian school",
    "international school vietnam",
    "asian school",
    "london school",
    "japanese school",
    "korean school",
    "french school",
    "german school",
];

#[must_use]
pub fn is_generic_employer(normalised: &str) -> bool {
    js_compat::text::utf16_len(normalised) < 3 || GENERIC_EMPLOYERS.contains(&normalised)
}

/// Wilson score lower bound (95 %) of the share of positive votes.
#[must_use]
pub fn wilson_lower(up: i64, down: i64) -> f64 {
    let z = 1.96_f64;
    #[allow(clippy::cast_precision_loss)]
    let (up, down) = (up as f64, down as f64);
    let n = up + down;
    // No up-vote is exactly 0, written out: the floating point of the formula would not say so.
    if n <= 0.0 || up <= 0.0 {
        return 0.0;
    }
    let p = up / n;
    let z2 = z * z;
    (p + z2 / (2.0 * n) - z * ((p * (1.0 - p) + z2 / (4.0 * n)) / n).sqrt()) / (1.0 + z2 / n)
}

/// Whole-number share of positive votes; `None` with no votes.
#[must_use]
pub fn positive_pct(up: i64, down: i64) -> Option<i64> {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    (up + down > 0).then(|| round(up as f64 / (up + down) as f64 * 100.0) as i64)
}

/// `cutoff.setFullYear(year - n)` in UTC: 29 February rolls to 1 March.
fn years_before(now: DbTime, years: i32) -> DbTime {
    let at = now.as_utc();
    let year = at.year() - years;
    let date = Date::from_calendar_date(year, at.month(), at.day())
        .or_else(|_| Date::from_calendar_date(year, Month::March, 1));
    date.map_or(now, |date| DbTime::from(at.replace_date(date)))
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let i = sorted.len().saturating_sub(1) as f64 * p;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = |i: f64| sorted.get(i as usize).copied().unwrap_or_default();
    let (lo, hi) = (at(i.floor()), at(i.ceil()));
    lo + (hi - lo) * (i - i.floor())
}

/// Pay per period, from the public reviews. Hourly and monthly are never pooled.
#[must_use]
pub fn summarise_pay(reports: &[PayReport], now: DbTime) -> Vec<PaySummary> {
    let cutoff = years_before(now, PAY_MAX_AGE_YEARS);
    let mut out = Vec::new();
    for (period, step) in [(PayPeriod::Hour, 50_000.0), (PayPeriod::Month, 1_000_000.0)] {
        // One report per account: the last one wins.
        let by_profile: HashMap<&str, i32> = reports
            .iter()
            .filter(|r| r.pay_period == period && r.created_at >= cutoff && r.pay_vnd > 0)
            .map(|r| (r.profile_id.as_str(), r.pay_vnd))
            .collect();
        let mut values: Vec<f64> = by_profile.into_values().map(f64::from).collect();
        values.sort_by(f64::total_cmp);
        if values.is_empty() {
            continue;
        }
        if values.len() < PAY_MIN_REPORTS {
            out.push(PaySummary::Hidden {
                period,
                n: values.len(),
            });
            continue;
        }
        let lo = (percentile(&values, 0.2) / step).floor() * step;
        let hi = (lo + step).max((percentile(&values, 0.8) / step).ceil() * step);
        #[allow(clippy::cast_possible_truncation)]
        out.push(PaySummary::Shown {
            period,
            lo: lo as i64,
            hi: hi as i64,
        });
    }
    out
}

/// USD to VND at a given rate, whole đồng. Any currency but `"VND"` is read as USD, as TypeScript reads it.
#[must_use]
pub fn to_vnd(amount: f64, currency: &str, vnd_per_usd: Option<f64>) -> Option<f64> {
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    if currency == "VND" {
        return Some(round(amount));
    }
    let rate = vnd_per_usd.filter(|rate| (5_000.0..=100_000.0).contains(rate))?;
    Some(round(amount * rate))
}

/// The sanity band of a pay report (VND).
#[must_use]
pub fn pay_in_band(vnd: f64, period: PayPeriod) -> bool {
    match period {
        PayPeriod::Hour => (50_000.0..=5_000_000.0).contains(&vnd),
        PayPeriod::Month => (3_000_000.0..=300_000_000.0).contains(&vnd),
    }
}

/// What `stintParts` reads of a review.
#[derive(Clone, Copy, Debug)]
pub struct Stint<'a> {
    pub current: bool,
    pub tenure: &'a str,
    pub role: &'a str,
    pub left_year: Option<i32>,
    pub show_left_year: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Bi {
    pub en: String,
    pub vi: String,
}

/// The pseudonymous line above a review. `None` for a role or tenure that is not listed (the database refuses both).
#[must_use]
pub fn stint_parts(r: &Stint<'_>) -> Option<Vec<Bi>> {
    let of = |ids: &[&str], labels: &[Label], id: &str| {
        ids.iter()
            .zip(labels)
            .find(|(known, _)| **known == id)
            .map(|(_, label)| *label)
    };
    let role = of(&ROLES, &ROLE_LABEL, r.role)?;
    let tenure = of(&TENURES, &TENURE_LABEL, r.tenure)?;
    let lower = role.en.to_lowercase();
    let who = if r.current {
        Bi {
            en: format!("Current {lower}"),
            vi: format!("{} hiện tại", role.vi),
        }
    } else {
        Bi {
            en: format!("Former {lower}"),
            vi: format!("{} cũ", role.vi),
        }
    };
    let mut parts = vec![
        who,
        Bi {
            en: tenure.en.to_owned(),
            vi: tenure.vi.to_owned(),
        },
    ];
    if let Some(year) = r.left_year.filter(|year| *year != 0)
        && !r.current
        && r.show_left_year
    {
        parts.push(Bi {
            en: format!("left {year}"),
            vi: format!("nghỉ năm {year}"),
        });
    }
    Some(parts)
}

/// Words that turn an experience into an accusation of a crime: flagged for the moderator, not refused.
const ACCUSATION: [&str; 19] = [
    "scam",
    "scammer",
    "scammers",
    "fraud",
    "fraudulent",
    "thief",
    "thieves",
    "steal",
    "stole",
    "stolen",
    "criminal",
    "illegal",
    "lua dao",
    "lua gat",
    "an cap",
    "an cuop",
    "tham nhung",
    "phi phap",
    "vi pham phap luat",
];

/// The endings of an address that `logic.ts` knows.
const TLDS: [&str; 16] = [
    "com", "net", "org", "edu", "gov", "info", "biz", "io", "co", "me", "ly", "app", "dev", "xyz",
    "asia", "vn",
];

/// `/(https?:\/\/|www\.)\S+/i`: a scheme or `www.` in any case, with something behind it.
fn has_url(text: &str) -> bool {
    let bytes = text.as_bytes();
    ["http://", "https://", "www."].iter().any(|start| {
        bytes
            .windows(start.len())
            .enumerate()
            .filter(|(_, found)| found.eq_ignore_ascii_case(start.as_bytes()))
            // The match is ASCII, so what follows it starts at a character.
            .any(|(at, _)| {
                let next = text[at + start.len()..].chars().next();
                next.is_some_and(|c| !is_space(c))
            })
    })
}

/// `/\b[a-z0-9][a-z0-9-]*(\.[a-z0-9-]+)*\.(com|…|vn)(\/\S*)?(?![A-Za-z0-9-])/`: a bare lower-case address. The path behind the ending
/// decides nothing, since a `/` already ends the address.
///
/// ⛔ One walk over the text, so its time grows with the length only.
fn has_bare_domain(text: &str) -> bool {
    /// What is read of an address that may still go on.
    #[derive(PartialEq)]
    enum Read {
        Nothing,
        Label,
        /// The full stop behind a label.
        Stop,
    }
    let bytes = text.as_bytes();
    let mut read = Read::Nothing;
    // `\b`: whether an address may start here.
    let mut edge = true;
    for (at, &b) in bytes.iter().enumerate() {
        let small = b.is_ascii_lowercase() || b.is_ascii_digit();
        read = match b {
            b'.' if read == Read::Label => {
                if starts_with_tld(&bytes[at + 1..]) {
                    return true;
                }
                Read::Stop
            }
            _ if small && edge => Read::Label,
            _ if (small || b == b'-') && read != Read::Nothing => Read::Label,
            _ => Read::Nothing,
        };
        edge = !(b.is_ascii_alphanumeric() || b == b'_');
    }
    false
}

/// An ending with no letter, digit or `-` behind it.
fn starts_with_tld(rest: &[u8]) -> bool {
    TLDS.iter().any(|tld| {
        rest.strip_prefix(tld.as_bytes()).is_some_and(|rest| {
            rest.first()
                .is_none_or(|b| !(b.is_ascii_alphanumeric() || *b == b'-'))
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinksNotAllowed;

/// Links are refused outright; accusation words only flag. The flags, or the refusal `links_not_allowed`.
///
/// # Errors
/// The text has a link.
pub fn screen_review_text(texts: &[Option<&str>]) -> Result<Vec<&'static str>, LinksNotAllowed> {
    let all: Vec<&str> = texts
        .iter()
        .filter_map(|t| t.filter(|t| !t.is_empty()))
        .collect();
    let all = all.join("\n");
    if has_url(&all) || has_bare_domain(&all) {
        return Err(LinksNotAllowed);
    }
    let folded = format!(" {} ", plain(&all));
    let accused = ACCUSATION
        .iter()
        .any(|w| folded.contains(&format!(" {w} ")));
    Ok(if accused {
        vec!["accusation"]
    } else {
        Vec::new()
    })
}

/// `schools.<base>/<path>` to the canonical `/schools` URL, path and query kept.
#[must_use]
pub fn schools_redirect_path(pathname: &str, search: &str) -> String {
    let clean = pathname.trim_end_matches('/');
    // Concatenated, never resolved against a base: `//evil.example` would leave our domain.
    let tail = if clean.is_empty() {
        String::new()
    } else {
        format!("/{}", clean.trim_start_matches('/'))
    };
    format!("/schools{tail}{search}")
}

#[cfg(test)]
#[path = "logic_tests.rs"]
mod tests;
