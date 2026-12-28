//! `src/lib/calls/telemetry.ts`; unit `area:calls#3`, note `area-calls-3.md`.
//!
//! The one shape in which the quality numbers of a call are stored: numbers, booleans and words from the lists below, never free text, so
//! an address of a phone has no field to be in. `summarizeStats` stays in the browser, so shape and limits exist twice: both test suites
//! read `rust/contract/call-telemetry-cases.json`.

use std::borrow::Cow;
use std::sync::LazyLock;

use eno_base::calls_types::CallRole;
use js_compat::json;
use regress::Regex;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::protocol::is_call_id;

pub const CALL_TELEMETRY_VERSION: u8 = 1;

const AUDIO_CODECS: &[&str] = &["opus", "red", "g722", "pcmu", "pcma", "other"];
const VIDEO_CODECS: &[&str] = &["H264", "VP8", "VP9", "AV1", "H265", "other"];
const CANDIDATE_TYPES: &[&str] = &["relay", "srflx", "host", "prflx", "unknown"];
const RELAY_PROTOCOLS: &[&str] = &["udp", "tcp", "tls"];
const QUALITY_LIMITATIONS: &[&str] = &["none", "bandwidth", "cpu", "other"];

// `TELEMETRY_LIMITS`: they refuse nonsense, not bad calls.
const MAX_SEQ: i32 = 10_000;
const MAX_T_SEC: i32 = 4 * 60 * 60;
const MAX_RESTARTS: i32 = 1_000;
const MAX_AUDIO_KBPS: f64 = 2_000.0;
const MAX_PCT: f64 = 100.0;
const MAX_MS: f64 = 10_000.0;
const MAX_FRAME_HEIGHT: i32 = 4_320;
const MAX_FPS: f64 = 240.0;
const MAX_FREEZES: i32 = 10_000;
const MAX_MS_PER_FRAME: f64 = 10_000.0;
const MAX_OUTGOING_KBPS: f64 = 1_000_000.0;

/// `CallTelemetrySummary`, version 1. `None` is JSON's null: this phone could not measure it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub v: u8,
    /// As sent: the caller compares it letter by letter.
    pub call_id: String,
    #[serde(serialize_with = "write_role")]
    pub role: CallRole,
    pub seq: i32,
    pub t_sec: i32,
    pub r#final: bool,
    pub audio: Option<Audio>,
    pub video: Option<Video>,
    pub transport: Transport,
    pub restarts: i32,
    pub held: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub codec: Option<&'static str>,
    pub send_kbps: Option<f64>,
    pub recv_kbps: Option<f64>,
    pub packets_lost_pct: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub concealed_pct: Option<f64>,
    pub rtt_ms: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub codec: Option<&'static str>,
    pub send_height: Option<i32>,
    pub recv_height: Option<i32>,
    pub send_fps: Option<f64>,
    pub recv_fps: Option<f64>,
    pub freeze_count: Option<i32>,
    pub quality_limitation: Option<&'static str>,
    pub encode_ms_per_frame: Option<f64>,
    pub decode_ms_per_frame: Option<f64>,
    pub hardware_encoder: Option<bool>,
    pub paused: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transport {
    pub candidate_type: &'static str,
    pub relay_protocol: Option<&'static str>,
    pub rtt_ms: Option<f64>,
    pub available_outgoing_kbps: Option<f64>,
}

impl Summary {
    /// `None` for a body with a missing or an unknown key at any level, or a value outside its rule.
    pub fn parse(input: &Value) -> Option<Self> {
        let field = strict(
            input,
            &[
                "v",
                "callId",
                "role",
                "seq",
                "tSec",
                "final",
                "audio",
                "video",
                "transport",
                "restarts",
                "held",
            ],
        )?;
        if field.get("v")?.as_f64()? != f64::from(CALL_TELEMETRY_VERSION) {
            return None;
        }
        Some(Self {
            v: CALL_TELEMETRY_VERSION,
            call_id: uuid(field.get("callId")?)?,
            role: role(field.get("role")?)?,
            seq: whole(field.get("seq")?, MAX_SEQ)?,
            t_sec: whole(field.get("tSec")?, MAX_T_SEC)?,
            r#final: field.get("final")?.as_bool()?,
            audio: or_null(field.get("audio")?, Audio::parse)?,
            video: or_null(field.get("video")?, Video::parse)?,
            transport: Transport::parse(field.get("transport")?)?,
            restarts: whole(field.get("restarts")?, MAX_RESTARTS)?,
            held: field.get("held")?.as_bool()?,
        })
    }
}

impl Audio {
    fn parse(input: &Value) -> Option<Self> {
        let field = strict(
            input,
            &[
                "codec",
                "sendKbps",
                "recvKbps",
                "packetsLostPct",
                "jitterMs",
                "concealedPct",
                "rttMs",
            ],
        )?;
        let measured = |key, max| or_null(field.get(key)?, |value| number(value, max));
        Some(Self {
            codec: or_null(field.get("codec")?, |value| word(value, AUDIO_CODECS))?,
            send_kbps: measured("sendKbps", MAX_AUDIO_KBPS)?,
            recv_kbps: measured("recvKbps", MAX_AUDIO_KBPS)?,
            packets_lost_pct: measured("packetsLostPct", MAX_PCT)?,
            jitter_ms: measured("jitterMs", MAX_MS)?,
            concealed_pct: measured("concealedPct", MAX_PCT)?,
            rtt_ms: measured("rttMs", MAX_MS)?,
        })
    }
}

impl Video {
    fn parse(input: &Value) -> Option<Self> {
        let field = strict(
            input,
            &[
                "codec",
                "sendHeight",
                "recvHeight",
                "sendFps",
                "recvFps",
                "freezeCount",
                "qualityLimitation",
                "encodeMsPerFrame",
                "decodeMsPerFrame",
                "hardwareEncoder",
                "paused",
            ],
        )?;
        let measured = |key, max| or_null(field.get(key)?, |value| number(value, max));
        let counted = |key, max| or_null(field.get(key)?, |value| whole(value, max));
        Some(Self {
            codec: or_null(field.get("codec")?, |value| word(value, VIDEO_CODECS))?,
            send_height: counted("sendHeight", MAX_FRAME_HEIGHT)?,
            recv_height: counted("recvHeight", MAX_FRAME_HEIGHT)?,
            send_fps: measured("sendFps", MAX_FPS)?,
            recv_fps: measured("recvFps", MAX_FPS)?,
            freeze_count: counted("freezeCount", MAX_FREEZES)?,
            quality_limitation: or_null(field.get("qualityLimitation")?, |value| {
                word(value, QUALITY_LIMITATIONS)
            })?,
            encode_ms_per_frame: measured("encodeMsPerFrame", MAX_MS_PER_FRAME)?,
            decode_ms_per_frame: measured("decodeMsPerFrame", MAX_MS_PER_FRAME)?,
            hardware_encoder: or_null(field.get("hardwareEncoder")?, Value::as_bool)?,
            paused: or_null(field.get("paused")?, Value::as_bool)?,
        })
    }
}

impl Transport {
    fn parse(input: &Value) -> Option<Self> {
        let field = strict(
            input,
            &[
                "candidateType",
                "relayProtocol",
                "rttMs",
                "availableOutgoingKbps",
            ],
        )?;
        let measured = |key, max| or_null(field.get(key)?, |value| number(value, max));
        let transport = Self {
            candidate_type: word(field.get("candidateType")?, CANDIDATE_TYPES)?,
            relay_protocol: or_null(field.get("relayProtocol")?, |value| {
                word(value, RELAY_PROTOCOLS)
            })?,
            rtt_ms: measured("rttMs", MAX_MS)?,
            available_outgoing_kbps: measured("availableOutgoingKbps", MAX_OUTGOING_KBPS)?,
        };
        // It is the way from the phone to the relay: any other path has none.
        (transport.candidate_type == "relay" || transport.relay_protocol.is_none())
            .then_some(transport)
    }
}

/// An object with exactly these keys. `__proto__` is an unknown key like any other here.
fn strict<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    let object = input.as_object()?;
    (object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key)))
        .then_some(object)
}

/// The outer `None` is a refusal, the inner one JSON's null.
fn or_null<T>(value: &Value, read: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    if value.is_null() {
        Some(None)
    } else {
        read(value).map(Some)
    }
}

fn number(value: &Value, max: f64) -> Option<f64> {
    value.as_f64().filter(|n| (0.0..=max).contains(n))
}

/// `5.0` and `5e0` are the whole number 5, as in JavaScript.
fn whole(value: &Value, max: i32) -> Option<i32> {
    number(value, f64::from(max))
        .filter(|n| n.fract() == 0.0)
        .map(|n| n as i32)
}

fn word(value: &Value, words: &[&'static str]) -> Option<&'static str> {
    let text = value.as_str()?;
    words.iter().copied().find(|word| *word == text)
}

fn role(value: &Value) -> Option<CallRole> {
    [CallRole::Caller, CallRole::Callee]
        .into_iter()
        .find(|role| value.as_str() == Some(role_name(*role)))
}

pub(crate) fn role_name(role: CallRole) -> &'static str {
    match role {
        CallRole::Caller => "caller",
        CallRole::Callee => "callee",
    }
}

fn write_role<S: Serializer>(role: &CallRole, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(role_name(*role))
}

fn uuid(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|id| is_call_id(id))
        .map(str::to_owned)
}

/// `containsIpLikeString` for JSON text: an IPv4 address, a full or a shortened IPv6 address, or the `.local` name that stands for a private
/// one. Broad on purpose: a false alarm costs one summary, a miss stores somebody's address. What cannot be judged counts as an address.
pub fn contains_ip_like(text: &str) -> bool {
    // Both cases written out: with the flag `i`, regress lets U+212A, the Kelvin sign, pass for a k, which JavaScript does not.
    static IP_LIKE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"\d{1,3}(?:\.\d{1,3}){3}|(?:[0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}|::|[0-9a-zA-Z-]\.[lL][oO][cC][aA][lL]\b").ok()
    });
    let Some(ip_like) = IP_LIKE.as_ref() else {
        return true;
    };
    if ip_like.find(text).is_some() {
        return true;
    }
    if !text.contains("\\u") {
        return false;
    }
    // An escape can hide a dot or a digit: look at the text JavaScript would write for the same value too.
    match json::parse(&with_halves(text)) {
        Ok(value) => json::stringify(&value).map_or(true, |text| ip_like.find(&text).is_some()),
        Err(error) => json::only_javascript_reads(&error),
    }
}

/// The text with a second backslash before every escape that is half of a surrogate pair. `JSON.stringify` writes such an escape again, and
/// its digits can belong to an address, where `json::parse` alone would leave U+FFFD. Only one thing is lost: of two keys of one object, one
/// with a half and one that spells the same escape as text, the later replaces the earlier.
fn with_halves(text: &str) -> Cow<'_, str> {
    const MENDED: &str = "\\ufffd";
    // As long as the text, byte for byte: only the escapes differ.
    let Cow::Owned(mended) = json::mend_surrogates(text) else {
        return Cow::Borrowed(text);
    };
    let mut out = String::with_capacity(text.len() * 7 / 6 + 1);
    let mut rest = 0;
    for (at, _) in mended.match_indices(MENDED) {
        if text.get(at..at + MENDED.len()) != Some(MENDED) {
            out.push_str(&text[rest..at]);
            out.push('\\');
            rest = at;
        }
    }
    out.push_str(&text[rest..]);
    Cow::Owned(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn cases() -> Value {
        serde_json::from_str(include_str!("../../../contract/call-telemetry-cases.json")).unwrap()
    }

    fn stored(body: &Value) -> Option<String> {
        Summary::parse(body).map(|summary| json::stringify(&summary).unwrap())
    }

    /// The base with one field changed, or taken out.
    fn changed(base: &Value, at: &str, put: Option<Value>) -> Value {
        let mut body = base.clone();
        let (place, key) = at.rsplit_once('.').unwrap_or(("", at));
        let object = if place.is_empty() {
            &mut body
        } else {
            &mut body[place]
        };
        let object = object.as_object_mut().unwrap();
        match put {
            Some(value) => object[key] = value,
            None => {
                object.shift_remove(key).unwrap();
            }
        }
        body
    }

    #[test]
    fn each_field_as_typescript_judges_it() {
        let cases = cases();
        let base = &cases["base"];
        assert_eq!(stored(base), Some(json::stringify(base).unwrap()));
        let fields = cases["fields"].as_array().unwrap();
        assert!(fields.len() > 700);
        for case in fields {
            let at = case[0].as_str().unwrap();
            let value = |at: usize| case[at].as_str().map(|raw| json::parse(raw).unwrap());
            let expected =
                value(2).map(|kept| json::stringify(&changed(base, at, Some(kept))).unwrap());
            assert_eq!(stored(&changed(base, at, value(1))), expected, "{case}");
        }
    }

    #[test]
    fn whole_bodies_as_typescript_judges_them() {
        let cases = cases();
        let bodies = cases["bodies"].as_array().unwrap();
        assert!(bodies.len() > 40);
        for case in bodies {
            let body = json::parse(case[0].as_str().unwrap()).unwrap();
            assert_eq!(stored(&body).as_deref(), case[1].as_str(), "{case}");
            if let Some(text) = stored(&body) {
                assert!(!contains_ip_like(&text), "{text}");
            }
        }
    }

    #[test]
    fn addresses_as_typescript_finds_them() {
        let cases = cases();
        let texts = cases["ipLike"].as_array().unwrap();
        assert!(texts.len() > 50);
        for case in texts {
            let found = contains_ip_like(case[0].as_str().unwrap());
            assert_eq!(found, case[1], "{case}");
        }
    }

    /// The inputs of `telemetry.review.test.ts`, a tenth as long and with room for a build without optimisation.
    #[test]
    fn no_slow_path_on_a_long_text() {
        for (text, found) in [
            ("1".repeat(100_000), false),
            ("1.".repeat(50_000), true),
            ("aaaaa:".repeat(17_000), false),
            (":a".repeat(50_000), true),
            (format!("{}loca", "a.".repeat(50_000)), false),
            (format!("\"{}\"", "\\u0031".repeat(15_000)), false),
        ] {
            let start = Instant::now();
            assert_eq!(contains_ip_like(&text), found, "{}", &text[..12]);
            assert!(start.elapsed() < Duration::from_secs(10), "{}", &text[..12]);
        }
    }

    /// `oracle/telemetry.ts` writes it: 200,000 bodies and texts.
    #[test]
    #[ignore = "needs ENO_CALL_TELEMETRY_FULL, the path of the unpacked full recording"]
    fn the_full_recording() {
        let path = std::env::var("ENO_CALL_TELEMETRY_FULL").unwrap();
        let (mut accepted, mut found, mut all) = (0, 0, 0);
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            all += 1;
            if let Some(text) = case["t"].as_str() {
                assert_eq!(contains_ip_like(text), case["y"], "{line}");
                found += usize::from(case["y"] == true);
            } else {
                let body = json::parse(case["b"].as_str().unwrap()).unwrap();
                assert_eq!(stored(&body).as_deref(), case["s"].as_str(), "{line}");
                accepted += usize::from(case["s"].is_string());
            }
        }
        println!("{all} cases, {accepted} accepted, {found} like an address");
        assert!(all == 200_000 && accepted > 10_000 && found > 20_000);
    }
}
