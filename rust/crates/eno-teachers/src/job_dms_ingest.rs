//! `src/lib/teachers/job-dms/ingest.ts`; unit `shared:lib/teachers/job-dms#3`, note `shared-lib_teachers_job-dms-3.md`.
//!
//! What a sender may hand in at `POST /api/cron/job-posts`. A post that fails is refused with a reason; nothing is half stored.
//!
//! ⛔ A link has one shape per source: it is the one thing from outside that reaches a teacher through eno's account. ⛔ Phones,
//! addresses and chat links are masked in what is stored, also when the sender did it before. Only the "Apply:" line of a post our own
//! team forwards keeps its contact: that is how a teacher applies.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::fold::fold;
use eno_base::teachers_job_dms_constants::JobSource;
use eno_db::DbTime;
use js_compat::date;
use js_compat::text::{trim, utf16_len, utf16_truncate};
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// In UTF-16 units, but for `posts`.
#[derive(Clone, Copy, Debug)]
pub struct IngestLimits {
    pub posts: usize,
    pub text: usize,
    pub key: usize,
    pub short: usize,
    pub apply: usize,
}

pub const INGEST_LIMITS: IngestLimits = IngestLimits {
    posts: 50,
    text: 6000,
    key: 200,
    short: 200,
    apply: 200,
};
const LONGEST_URL: usize = 500;
const LONGEST_LANG: usize = 8;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestPost {
    pub source: JobSource,
    pub external_key: String,
    pub source_name: String,
    pub source_ref: Option<String>,
    pub group_public: Option<bool>,
    pub url: Option<String>,
    pub apply_text: Option<String>,
    pub title: Option<String>,
    pub company: Option<String>,
    pub location_text: Option<String>,
    pub text: String,
    pub lang: Option<String>,
    pub posted_at: Option<DbTime>,
}

/// A post that was refused. `key` is what the sender gave, cut if it is too long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rejected {
    pub key: String,
    pub reason: &'static str,
}

struct Patterns {
    /// What follows the `@` of an address.
    host: Regex,
    chat_link: Regex,
    phones: [Regex; 2],
    line_breaks: Regex,
    money: Regex,
    facebook_post: Regex,
    linkedin_job: Regex,
}

/// The patterns of TypeScript. `None` only if one does not compile, and a test says they do; every post is then refused.
///
/// Its flag `i` is written out: `regress` would also take a long s for an `s`. The text of `money` is folded and needs none.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let re = |source| Regex::new(source).ok();
    Some(Patterns {
        host: re(r"^[\w-]+(\.[\w-]+)+")?,
        chat_link: re(
            r"\b(?:[hH][tT][tT][pP][sS]?:\/\/)?(?:[zZ][aA][lL][oO]|[wW][aA]|[mM]|[tT]|[lL][iI][nN][eE]|[fF][bB])\.[mM][eE]\/\S+",
        )?,
        phones: [
            // A Vietnamese salary has dots like a phone number ("30.000.000-40.000.000"): a phone begins a number, never inside one.
            re(r"(?<![\d.,])(?:\(?\+?84\)?[\s.-]?|0)\(?[1-9](?:\)?[\s.-]?\d){7,9}\b")?,
            re(r"(?<![\d.,])\(?\+\d{1,3}\)?(?:\)?[\s.-]?\(?\d){7,12}\b")?,
        ],
        line_breaks: re(r"[\r\n]+")?,
        // Not "tiền" alone (the name Tiến) nor "12 D…" (an address).
        money: re(
            r"\b(fees?|deposits?|pay|payment|transfer|bank|cash|money|phi|dat coc|chuyen khoan|(nop|gui|dong|chuyen) tien)\b|\b\d+ ?(k|tr|trieu|million|vnd|vnđ|dong|usd)\b|\$\s?\d",
        )?,
        facebook_post: re(
            r"^https:\/\/(www\.|m\.)?facebook\.com\/groups\/[\w.-]+\/(posts|permalink)\/\d+\/?$",
        )?,
        linkedin_job: re(r"^https:\/\/(www\.)?linkedin\.com\/jobs\/view\/\d+\/?$")?,
    })
});

/// `replace(/[\w.+-]+@[\w-]+(\.[\w-]+)+/g, '[email]')`, which as a pattern reads a long word again from each of its letters.
fn mask_addresses(host: &Regex, text: &str) -> String {
    let in_name = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('@') {
        let kept = before.trim_end_matches(in_name);
        let found = host.find(after).filter(|_| kept.len() < before.len());
        if let Some(found) = found {
            out.push_str(kept);
            out.push_str("[email]");
            rest = &after[found.end()..];
        } else {
            out.push_str(before);
            out.push('@');
            rest = after;
        }
    }
    out + rest
}

fn mask(p: &Patterns, text: &str) -> String {
    let mut text = p
        .chat_link
        .replace_all(&mask_addresses(&p.host, text), "[link]");
    for phone in &p.phones {
        text = phone.replace_all(&text, "[phone]");
    }
    text
}

/// Phone numbers, mail addresses and chat links taken out.
#[must_use]
pub fn mask_contacts(s: &str) -> String {
    PATTERNS.as_ref().map(|p| mask(p, s)).unwrap_or_default()
}

/// A text without control characters, trimmed and cut; line breaks and tabs stay. None if nothing is left.
fn clean(v: Option<&Value>, max: usize) -> Option<String> {
    let control = |c: char| c.is_ascii_control() && !matches!(c, '\t' | '\n' | '\r');
    let s = v?.as_str()?.replace(control, "");
    let s = trim(&s);
    (!s.is_empty()).then(|| utf16_truncate(s, max))
}

/// ⛔ Masked before it is cut: a contact across the limit would lose its end and not read as one. So twice as much is read.
fn clean_masked(p: &Patterns, v: Option<&Value>) -> Option<String> {
    let masked = mask(p, &clean(v, 2 * INGEST_LIMITS.short)?);
    clean(Some(&Value::String(masked)), INGEST_LIMITS.short)
}

/// The "Apply:" line of a forwarded post, on one line. None when it speaks of money: it goes out under eno's name.
fn apply_line(p: &Patterns, v: Option<&Value>) -> Option<String> {
    let s = clean(v, INGEST_LIMITS.apply)?;
    let line = p.line_breaks.replace_all(&s, " ");
    p.money.find(&fold(&line)).is_none().then_some(line)
}

fn is_key(key: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"_:.@<>/+=-".contains(&b);
    key.bytes().all(allowed)
}

/// A field that is there.
fn given<'a>(raw: &'a Value, name: &str) -> Option<&'a Value> {
    raw.get(name).filter(|v| !v.is_null())
}

/// The post as it may be stored, or why not.
///
/// # Errors
/// The first rule it breaks.
pub fn check_post(raw: &Value, now: DbTime) -> Result<IngestPost, Rejected> {
    let given_key = given(raw, "externalKey").and_then(Value::as_str);
    // Too long is refused, never cut: two keys with the same beginning would become one post.
    let key = given_key
        .filter(|key| utf16_len(trim(key)) <= INGEST_LIMITS.key)
        .and_then(|_| clean(given(raw, "externalKey"), INGEST_LIMITS.key));
    let shown = key.clone().unwrap_or_else(|| {
        given_key.map_or_else(|| "(no key)".to_owned(), |key| utf16_truncate(key, 40))
    });
    read(raw, key, now).map_err(|reason| Rejected { key: shown, reason })
}

fn read(raw: &Value, key: Option<String>, now: DbTime) -> Result<IngestPost, &'static str> {
    let field = |name| given(raw, name);
    let source = field("source").and_then(|v| JobSource::deserialize(v).ok());
    let source = source.ok_or("source")?;
    let external_key = key.filter(|key| is_key(key)).ok_or("externalKey")?;
    let p = PATTERNS.as_ref().ok_or("sourceName")?;
    clean(field("sourceName"), INGEST_LIMITS.short).ok_or("sourceName")?;
    let raw_text = field("text").and_then(Value::as_str).unwrap_or_default();
    if trim(raw_text).is_empty() {
        return Err("text");
    }
    if utf16_len(raw_text) > INGEST_LIMITS.text {
        return Err("text_too_long");
    }
    let url = match field("url") {
        Some(url) => Some(post_url(p, source, url).ok_or("url")?),
        None => None,
    };
    let posted_at = match field("postedAt") {
        Some(at) => Some(posted_at(at, now)?),
        None => None,
    };
    // Nothing but control characters.
    let text = clean(field("text"), INGEST_LIMITS.text).ok_or("text")?;
    let intake = source == JobSource::Intake;
    Ok(IngestPost {
        source,
        external_key,
        source_name: clean_masked(p, field("sourceName")).unwrap_or_else(|| "—".to_owned()),
        source_ref: clean(field("sourceRef"), INGEST_LIMITS.short),
        group_public: field("groupPublic")
            .and_then(Value::as_bool)
            .filter(|_| source == JobSource::Fb),
        url,
        apply_text: field("applyText")
            .filter(|_| intake)
            .and_then(|v| apply_line(p, Some(v))),
        title: clean_masked(p, field("title")),
        company: clean_masked(p, field("company")),
        location_text: clean_masked(p, field("locationText")),
        // Cut again: "[phone]" can be longer than what it hides, and the table takes no more.
        text: utf16_truncate(&mask(p, &text), INGEST_LIMITS.text),
        lang: clean(field("lang"), LONGEST_LANG),
        posted_at,
    })
}

/// Refused, never cut: a cut link can still look right and open another post.
fn post_url(p: &Patterns, source: JobSource, url: &Value) -> Option<String> {
    let pattern = match source {
        JobSource::Fb => &p.facebook_post,
        JobSource::Linkedin => &p.linkedin_job,
        JobSource::Intake => return None,
    };
    if utf16_len(trim(url.as_str()?)) > LONGEST_URL {
        return None;
    }
    clean(Some(url), LONGEST_URL).filter(|url| pattern.find(url).is_some())
}

/// Not more than a day ahead (a clock may be wrong) and not older than 60 days (an old post found again).
fn posted_at(at: &Value, now: DbTime) -> Result<DbTime, &'static str> {
    // JavaScript guesses at some more forms of a date; here they are refused.
    let ms = at.as_str().and_then(|at| date::parse(at).ok());
    let ms = ms.filter(|ms| ms.is_finite()).ok_or("postedAt")?;
    let ahead = ms - now.millis() as f64;
    if ahead > DAY_MS {
        return Err("postedAt_future");
    }
    if ahead < -60.0 * DAY_MS {
        return Err("postedAt_old");
    }
    DbTime::from_millis(ms as i64).ok_or("postedAt")
}

#[cfg(test)]
#[path = "job_dms_ingest_tests.rs"]
mod tests;
