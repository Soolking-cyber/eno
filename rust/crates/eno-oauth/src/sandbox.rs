//! `src/lib/api/sandbox.ts`; unit `shared:lib/api#3`, note `shared-lib_api-3.md`: the test side of the partner API.
//!
//! Nothing here reads or writes the database. A test key and a job's id are signed texts, and a job's state is its age. The signing key
//! has a label of its own, so none of these signatures is good anywhere else. The sample data is `contract/sandbox.json`, exported from
//! the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, fmt, sync::LazyLock};

use eno_base::phone::contains_phone_number;
use eno_core::cx::Config;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use js_compat::{
    number::integer_to_radix,
    text::{trim, utf16_len, utf16_truncate},
    value::to_text,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;

use crate::oauth::random;

pub const KEY_TTL_SEC: i64 = 86_400;
/// For each address, because a key costs nothing to make.
pub const KEYS_PER_IP_PER_HOUR: u32 = 10;
pub const RATE_PER_MIN: u32 = 120;

const JOB_RUNNING_AFTER_MS: i64 = 2_000;
const JOB_DONE_AFTER_MS: i64 = 5_000;
const JOB_TTL_MS: i64 = 3_600_000;
/// How far a job may seem to come from the future: the clocks of two servers differ.
const JOB_EARLY_MS: i64 = 5_000;
/// The signing key itself, derived from the site's secret by `infra/vn-node/rs/eno-rs-keys.py`, for a server that holds no secret of the
/// site: 64 hexadecimal digits.
pub const SANDBOX_KEY: &str = "ENO_RS_SANDBOX_KEY";

/// Signs test keys and jobs. Made once at start.
#[derive(Clone)]
pub struct Signer(Hmac<Sha256>);

/// Its key must not reach a log.
impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signer").finish_non_exhaustive()
    }
}

/// A new test key, good until `expires_at_ms`.
#[derive(Clone)]
pub struct MintedKey {
    pub key: String,
    pub expires_at_ms: i64,
}

/// The key must not reach a log.
impl fmt::Debug for MintedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MintedKey")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRefusal {
    Invalid,
    Expired,
    /// This server has no secret to check a key with.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Pending,
    Running,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub status: JobStatus,
    pub created_at_ms: i64,
    pub done_at_ms: i64,
}

impl Signer {
    /// `None` for an empty secret.
    #[must_use]
    pub fn new(secret: &str) -> Option<Self> {
        if secret.is_empty() {
            return None;
        }
        let mut key = [0; 32];
        // Neither step can fail with 32 bytes.
        Hkdf::<Sha256>::new(Some(b"eno-sandbox-v1"), secret.as_bytes())
            .expand(b"partner-api-sandbox", &mut key)
            .ok()?;
        Self::keyed(&key)
    }

    fn keyed(key: &[u8]) -> Option<Self> {
        Hmac::new_from_slice(key).ok().map(Self)
    }

    /// From [`SANDBOX_KEY`] where it is set, and then from nothing else. Otherwise from `SUPABASE_SECRET_KEY`, or `CRON_SECRET` when that
    /// is missing or empty, as the TypeScript. `None` without any of them: the sandbox is then unavailable.
    #[must_use]
    pub fn from_config(config: &Config) -> Option<Self> {
        if let Some(derived) = config.get(SANDBOX_KEY) {
            let digits = derived.len() == 64 && derived.bytes().all(|b| b.is_ascii_hexdigit());
            let half = |at: usize| u128::from_str_radix(derived.get(at..at + 32)?, 16).ok();
            let key = [half(0), half(32)];
            let [Some(high), Some(low)] = key else {
                return None;
            };
            return digits
                .then(|| [high.to_be_bytes(), low.to_be_bytes()].concat())
                .and_then(|key| Self::keyed(&key));
        }
        let mut secrets = ["SUPABASE_SECRET_KEY", "CRON_SECRET"].into_iter();
        secrets.find_map(|name| Self::new(config.get(name)?))
    }

    #[must_use]
    pub fn mint_key(&self, now_ms: i64) -> MintedKey {
        self.key(now_ms, &hex(&random::<12>()))
    }

    fn key(&self, now_ms: i64, nonce: &str) -> MintedKey {
        let expires = now_ms.div_euclid(1000) + KEY_TTL_SEC;
        let time = base36(expires);
        let signature = hex(&self
            .sign(&format!("key|{time}|{nonce}"))
            .finalize()
            .into_bytes()[..16]);
        MintedKey {
            key: format!("eno_test_{time}_{nonce}_{signature}"),
            expires_at_ms: expires * 1000,
        }
    }

    /// The id of a job that starts now and only this key may read.
    #[must_use]
    pub fn start_job(&self, key_id: &str, now_ms: i64) -> String {
        self.job(key_id, now_ms, &hex(&random::<8>()))
    }

    fn job(&self, key_id: &str, now_ms: i64, nonce: &str) -> String {
        let time = base36(now_ms);
        let signed = self.sign(&format!("job|{key_id}|{time}|{nonce}"));
        let signature = hex(&signed.finalize().into_bytes()[..16]);
        format!("job_{time}_{nonce}_{signature}")
    }

    /// `None` for a malformed, forged or expired job and for another key's: the caller cannot tell them apart.
    #[must_use]
    pub fn read_job(&self, job_id: &str, key_id: &str, now_ms: i64) -> Option<Job> {
        let parts = Parts::read(job_id.strip_prefix("job_")?, 8, 16)?;
        let Parts { time, nonce, .. } = parts;
        if !self.signed(&format!("job|{key_id}|{time}|{nonce}"), &parts) {
            return None;
        }
        let created_at_ms = parts.number()?;
        let age = now_ms - created_at_ms;
        if !(-JOB_EARLY_MS..=JOB_TTL_MS).contains(&age) {
            return None;
        }
        Some(Job {
            status: match age {
                JOB_DONE_AFTER_MS.. => JobStatus::Done,
                JOB_RUNNING_AFTER_MS.. => JobStatus::Running,
                _ => JobStatus::Pending,
            },
            created_at_ms,
            done_at_ms: created_at_ms + JOB_DONE_AFTER_MS,
        })
    }

    fn sign(&self, text: &str) -> Hmac<Sha256> {
        let mut mac = self.0.clone();
        mac.update(text.as_bytes());
        mac
    }

    /// In constant time.
    fn signed(&self, text: &str, parts: &Parts<'_>) -> bool {
        self.sign(text)
            .verify_truncated_left(&parts.signature)
            .is_ok()
    }
}

/// The key's id: not secret, never the key itself. A text of another shape is invalid also on a server without a secret.
pub fn verify_key(signer: Option<&Signer>, raw: &str, now_ms: i64) -> Result<String, KeyRefusal> {
    let parts = raw
        .strip_prefix("eno_test_")
        .and_then(|rest| Parts::read(rest, 6, 24))
        .ok_or(KeyRefusal::Invalid)?;
    let Parts { time, nonce, .. } = parts;
    let signer = signer.ok_or(KeyRefusal::Unavailable)?;
    if !signer.signed(&format!("key|{time}|{nonce}"), &parts) {
        return Err(KeyRefusal::Invalid);
    }
    let expires = parts.number().ok_or(KeyRefusal::Invalid)?;
    if expires * 1000 <= now_ms {
        return Err(KeyRefusal::Expired);
    }
    Ok(nonce.to_owned())
}

/// `<time>_<nonce>_<signature>`: a time in base 36 and two hexadecimal numbers, in small letters.
struct Parts<'a> {
    time: &'a str,
    nonce: &'a str,
    signature: [u8; 16],
}

impl<'a> Parts<'a> {
    /// The time has `shortest` to 9 digits, the nonce `nonce_length`.
    fn read(text: &'a str, shortest: usize, nonce_length: usize) -> Option<Self> {
        let digits = |text: &str, last: u8| {
            text.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=last).contains(&b))
        };
        let (time, rest) = text.split_once('_')?;
        let (nonce, signature) = rest.split_once('_')?;
        let right = (shortest..=9).contains(&time.len())
            && digits(time, b'z')
            && nonce.len() == nonce_length
            && digits(nonce, b'f')
            && signature.len() == 32
            && digits(signature, b'f');
        right.then_some(Self {
            time,
            nonce,
            signature: u128::from_str_radix(signature, 16).ok()?.to_be_bytes(),
        })
    }

    fn number(&self) -> Option<i64> {
        i64::from_str_radix(self.time, 36).ok()
    }
}

/// A time of the clock, so never below zero.
fn base36(time: i64) -> String {
    integer_to_radix(time.unsigned_abs(), 36)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Samples {
    categories: Vec<Value>,
    listings: Vec<Value>,
}

fn read_samples() -> serde_json::Result<Samples> {
    serde_json::from_str(include_str!("../../../contract/sandbox.json"))
}

/// The file is compiled in and a test reads it, so the empty samples are never served.
static SAMPLES: LazyLock<Samples> = LazyLock::new(|| {
    read_samples().unwrap_or_else(|error| {
        tracing::error!(%error, "sandbox.json");
        Samples::default()
    })
});

/// The sample categories as the API shows them. Written with [`js_compat::json::stringify`].
#[must_use]
pub fn categories() -> &'static [Value] {
    &SAMPLES.categories
}

/// The sample listings as the API shows them, newest first.
#[must_use]
pub fn listings() -> &'static [Value] {
    &SAMPLES.listings
}

/// Always answered with 422.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: Cow<'static, str>,
}

/// The fields that were sent and accepted, echoed to the caller in this order.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Received {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing_type: Option<String>,
}

/// The rules of the live API for a new listing or, with `partial`, a change: there every field may be left out, but not all.
/// Unknown fields are ignored. `body` comes from [`js_compat::json::parse_bytes`].
pub fn check_listing(body: &Value, partial: bool) -> Result<Received, Refusal> {
    let received = check_fields(body, partial)?;
    let texts = [&received.title, &received.description];
    if texts
        .into_iter()
        .flatten()
        .any(|text| contains_phone_number(text))
    {
        return Err(Refusal {
            code: "no_phone_in_listing",
            message: "Phone numbers are not allowed in the title or description.".into(),
        });
    }
    Ok(received)
}

/// Every rule but the one about phone numbers, which comes last.
fn check_fields(body: &Value, partial: bool) -> Result<Received, Refusal> {
    let invalid = |message: &'static str| Refusal {
        code: "invalid_input",
        message: message.into(),
    };
    let body = body
        .as_object()
        .ok_or_else(|| invalid("The body must be a JSON object."))?;
    let sent = |name: &str| body.get(name).filter(|value| !value.is_null());
    let mut received = Received::default();
    let slug = sent("categorySlug");
    if slug.is_some() || !partial {
        let slug = slug.map_or_else(String::new, |slug| to_text(Some(slug)));
        let slug = trim(&slug);
        let mut slugs = categories().iter().filter_map(|c| c["slug"].as_str());
        if !slugs.clone().any(|known| known == slug) {
            let known: Vec<_> = slugs.by_ref().collect();
            return Err(Refusal {
                code: "unknown_category",
                message: format!("Unknown category. The sandbox has: {}.", known.join(", ")).into(),
            });
        }
        received.category_slug = Some(slug.to_owned());
    }
    let title = sent("title");
    if title.is_some() || !partial {
        let title = trim(title.and_then(Value::as_str).unwrap_or_default());
        let title = utf16_truncate(title, 140);
        if utf16_len(&title) < 3 {
            return Err(invalid("A title of at least 3 characters is required."));
        }
        received.title = Some(title);
    }
    let price = sent("price");
    if price.is_some() || !partial {
        let price = price.and_then(Value::as_f64);
        let price = price.filter(|price| (0.0..=1e12).contains(price));
        received.price =
            Some(price.ok_or_else(|| invalid("price must be a number from 0 to 1e12 (VND)."))?);
    }
    if let Some(description) = sent("description") {
        let description = description.as_str().filter(|text| utf16_len(text) <= 5000);
        let refusal = "description must be a string of at most 5000 characters.";
        received.description = Some(description.ok_or_else(|| invalid(refusal))?.to_owned());
    }
    if let Some(kind) = sent("listingType") {
        let kind = kind
            .as_str()
            .filter(|kind| ["sell", "rent", "free", "wanted"].contains(kind));
        let refusal = "listingType must be one of sell, rent, free, wanted.";
        received.listing_type = Some(kind.ok_or_else(|| invalid(refusal))?.to_owned());
    }
    if received == Received::default() {
        return Err(invalid(
            "Send at least one of categorySlug, title, price, description, listingType.",
        ));
    }
    Ok(received)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
pub(crate) mod tests {
    use js_compat::json;
    use serde_json::json;
    use sha2::Digest as _;

    use super::*;

    const SECRET: &str = "test-secret-material";
    const T0: i64 = 1_794_970_800_000;

    /// What the TypeScript answered, one case a line. `ENO_SANDBOX_FULL` names a folder with a longer recording.
    pub(crate) fn recorded(name: &str, sample: &str) -> Vec<Value> {
        let text = match std::env::var("ENO_SANDBOX_FULL") {
            Ok(folder) => std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
            Err(_) => sample.to_owned(),
        };
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn sha256(text: &str) -> String {
        hex(&Sha256::digest(text))
    }

    /// `["mint", secret, now, nonce, hash of the key, expires]`, `["verify", secret, pieces of the key, now, answer]`,
    /// `["start", secret, key id, now, nonce, hash of the id]`, `["read", secret, pieces of the id, key id, now, answer]`.
    #[test]
    fn keys_and_jobs_are_those_of_typescript() {
        let sample = include_str!("../tests/fixtures/sandbox-keys.jsonl");
        for line in recorded("sandbox-keys", sample) {
            let text = |at: usize| line[at].as_str().unwrap();
            let number = |at: usize| line[at].as_i64().unwrap();
            let joined = |at: usize| {
                let pieces = line[at].as_array().unwrap().iter();
                pieces
                    .map(|p| p.as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("_")
            };
            let signer = line[1].as_str().and_then(Signer::new);
            let (got, expected) = match text(0) {
                "mint" => {
                    let minted = signer.unwrap().key(number(2), text(3));
                    (
                        json!([sha256(&minted.key), minted.expires_at_ms]),
                        json!([line[4], line[5]]),
                    )
                }
                "verify" => {
                    let got = match verify_key(signer.as_ref(), &joined(2), number(3)) {
                        Ok(id) => json!({ "keyId": id }),
                        Err(KeyRefusal::Invalid) => json!("invalid"),
                        Err(KeyRefusal::Expired) => json!("expired"),
                        Err(KeyRefusal::Unavailable) => json!("unavailable"),
                    };
                    (got, line[4].clone())
                }
                "start" => {
                    let job = signer.unwrap().job(text(2), number(3), text(4));
                    (json!(sha256(&job)), line[5].clone())
                }
                _ => {
                    let job = signer.and_then(|s| s.read_job(&joined(2), text(3), number(4)));
                    let got = job.map(|j| json!([j.status, j.created_at_ms, j.done_at_ms]));
                    (json!(got), line[5].clone())
                }
            };
            assert_eq!(got, expected, "{line}");
        }
    }

    #[test]
    fn a_new_key_and_job_are_good_and_differ() {
        let signer = Signer::new(SECRET).unwrap();
        let (one, two) = (signer.mint_key(T0 + 999), signer.mint_key(T0 + 999));
        assert_ne!(one.key, two.key);
        assert_eq!(one.expires_at_ms, T0 + 86_400_000);
        let id = verify_key(Some(&signer), &one.key, T0).unwrap();
        assert!(one.key.contains(&id) && !crate::oauth::looks_like_access_token(&one.key));
        let job = signer.start_job(&id, T0);
        assert_ne!(job, signer.start_job(&id, T0));
        assert!(signer.read_job(&job, &id, T0).is_some());
        let other = verify_key(Some(&signer), &two.key, T0).unwrap();
        assert_eq!(signer.read_job(&job, &other, T0), None);
        let shown = format!("{signer:?} {one:?}");
        assert!(!shown.contains(&id) && !shown.contains("key:"), "{shown}");
    }

    #[test]
    fn an_empty_secret_counts_as_none() {
        let signer = |values: &[(&str, &str)]| {
            let values = values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned()));
            Signer::from_config(&Config::new(values))
        };
        let key = Signer::new(SECRET).unwrap().mint_key(T0).key;
        let good = |s: Option<Signer>| verify_key(s.as_ref(), &key, T0).is_ok();
        assert!(good(signer(&[
            ("SUPABASE_SECRET_KEY", ""),
            ("CRON_SECRET", SECRET)
        ])));
        assert!(good(signer(&[("CRON_SECRET", SECRET)])));
        assert!(good(signer(&[
            ("SUPABASE_SECRET_KEY", SECRET),
            ("CRON_SECRET", "other")
        ])));
        assert!(!good(signer(&[
            ("SUPABASE_SECRET_KEY", "other"),
            ("CRON_SECRET", SECRET)
        ])));
        assert!(signer(&[("SUPABASE_SECRET_KEY", ""), ("CRON_SECRET", "")]).is_none());
        assert!(signer(&[]).is_none());
    }

    /// The derived key that the server script writes is the one the TypeScript signs with: the SHA-256 is that of what `crypto.hkdfSync`
    /// gave for [`SECRET`]. A server with it needs no secret of the site, and prefers it to one.
    #[test]
    fn a_derived_key_is_the_signer_of_the_secret() {
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(b"eno-sandbox-v1"), SECRET.as_bytes())
            .expand(b"partner-api-sandbox", &mut key)
            .unwrap();
        let key = hex(&key);
        assert_eq!(
            sha256(&key),
            "b7fba93a6b5db8a7b32ab930f8d9cd87072740111dde2d8df4522169017e408b"
        );
        let signer = |values: &[(&str, &str)]| {
            let values = values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned()));
            Signer::from_config(&Config::new(values))
        };
        let minted = Signer::new(SECRET).unwrap().mint_key(T0).key;
        let derived = signer(&[(SANDBOX_KEY, &key), ("SUPABASE_SECRET_KEY", "other")]);
        assert!(verify_key(derived.as_ref(), &minted, T0).is_ok());
        for wrong in ["short", &key[1..], &format!("+{}", &key[1..])] {
            assert!(
                signer(&[(SANDBOX_KEY, wrong), ("SUPABASE_SECRET_KEY", SECRET)]).is_none(),
                "{wrong}"
            );
        }
    }

    /// The hashes are those of `JSON.stringify(SANDBOX_CATEGORIES)` and `JSON.stringify(SANDBOX_LISTINGS)`.
    #[test]
    fn the_samples_are_written_as_in_typescript() {
        assert_eq!(read_samples().unwrap().listings.len(), 6);
        for (values, hash) in [
            (
                categories(),
                "5ff1120ece9f5979af9dc01e148c72001fce02d203e6b50623beb07f767e2847",
            ),
            (
                listings(),
                "e5337a0f42ab9cc0a421fb189bc9cdf5430fd5465244e32acbaadd7447a8a447",
            ),
        ] {
            assert_eq!(sha256(&json::stringify(values).unwrap()), hash);
        }
    }

    fn told(answer: Result<Received, Refusal>) -> Value {
        match answer {
            Ok(received) => json!(json::stringify(&received).unwrap()),
            Err(refusal) => json!([422, refusal.code, refusal.message]),
        }
    }

    /// Lines of `[body, partial, the accepted fields as text or the refusal]`.
    fn checks() -> impl Iterator<Item = (Value, bool, Value)> {
        let sample = include_str!("../tests/fixtures/sandbox-checks.jsonl");
        recorded("sandbox-checks", sample).into_iter().map(|line| {
            let body = json::parse(line[0].as_str().unwrap()).unwrap();
            (body, line[1] == true, line[2].clone())
        })
    }

    #[test]
    fn input_is_checked_as_in_typescript() {
        let mut compared = 0;
        for (body, partial, expected) in checks() {
            let got = check_fields(&body, partial);
            if expected[1] == "no_phone_in_listing" {
                assert!(got.is_ok(), "{body}");
            } else {
                assert_eq!(told(got), expected, "{body} {partial}");
                compared += 1;
            }
        }
        assert!(compared > 300);
    }

    #[test]
    fn phone_numbers_are_refused_as_in_typescript() {
        for (body, partial, expected) in checks() {
            assert_eq!(
                told(check_listing(&body, partial)),
                expected,
                "{body} {partial}"
            );
        }
    }

    /// JavaScript throws here, and Next answers 500.
    #[test]
    fn an_object_as_category_is_an_unknown_one() {
        let body = json!({ "categorySlug": { "toString": 1 } });
        assert_eq!(
            check_listing(&body, true).unwrap_err().code,
            "unknown_category"
        );
    }
}
