//! `src/lib/calls/protocol.ts`; unit `shared:lib/calls#1`, note `shared-lib_calls-1.md`.
//!
//! Every event between a phone, the server and the other phone, and the snapshot a phone asks for when it may have missed some. An event
//! comes from a stranger's phone: unknown keys are refused at every level, every text has a limit, and what ends up in a session
//! description holds no line break. The phones keep the TypeScript, so these rules exist twice.
//!
//! Read the text with `js_compat::json::parse`: it also bounds how deep the JSON goes, which nothing here looks at.

use eno_base::calls_types::{CALL_PROTOCOL_VERSION, CallMedia};
use js_compat::{json, text::utf16_len};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value};

pub use eno_base::calls_types::{CallEndReason as EndReason, CallState};

/// For abuse, not for fit: a full description of a browser is below 10 KB.
const MAX_SDP_LENGTH: usize = 64 * 1024;
const MAX_CANDIDATES_PER_EVENT: usize = 20;
const MAX_TOKEN_LENGTH: usize = 64;
const MAX_NEG_ID: u64 = 100_000;
/// A snapshot holds the candidates of several events.
pub const MAX_SNAPSHOT_CANDIDATES_PER_NEG: usize = 64;
pub const MAX_SNAPSHOT_NEGOTIATIONS: usize = 16;
/// In UTF-16 units of the JSON text. A real codec plan or capability report has a few hundred.
const MAX_OPAQUE_JSON_LENGTH: usize = 8 * 1024;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// What a phone may say about why it ended an answered call. Anything else from a phone counts as `Hangup`: a stranger must not say
/// "you were blocked" in the server's name.
pub const PEER_END_REASONS: [EndReason; 4] = [
    EndReason::Hangup,
    EndReason::Lost,
    EndReason::MediaFailed,
    EndReason::ProtocolMismatch,
];

/// Serialises as the phones expect it, version included.
#[derive(Clone, Debug, PartialEq)]
pub struct CallEvent {
    /// As sent: the caller compares it letter by letter.
    pub call_id: String,
    pub idempotency_key: String,
    /// The tab that sent it.
    pub tab_id: String,
    /// The negotiation it belongs to. Always there with an offer, an answer and candidates, sometimes with a restart request, else never.
    pub neg_id: Option<u32>,
    pub payload: Payload,
}

/// An event only the server sends; [`CallEvent::is_server_kind`] tells them apart.
pub type ServerEvent = CallEvent;

#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Ready,
    Offer {
        sdp: String,
        codec_plan: Option<Value>,
        capabilities: Option<Value>,
    },
    Answer {
        sdp: String,
    },
    Candidates(Vec<IceCandidate>),
    RestartRequest,
    /// `seq` counts what this tab sent: a resume can arrive before its hold.
    Hold {
        seq: u64,
    },
    Resume {
        seq: u64,
    },
    End {
        reason: EndReason,
    },
    // From here on only the server sends them.
    Ring {
        media: CallMedia,
    },
    Cancel,
    AnsweredElsewhere {
        /// The tab that answered hears this too, and must not close itself.
        callee_tab_id: String,
    },
    Unavailable,
    Accepted {
        callee_tab_id: String,
        capabilities: Option<Value>,
    },
    Ended {
        reason: EndReason,
    },
}

/// `RTCIceCandidateInit`. Absent and null are kept apart, because it is stored and sent on as it came.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IceCandidate {
    /// Empty: there are no more.
    pub candidate: String,
    #[serde(rename = "sdpMid", skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<Option<String>>,
    #[serde(rename = "sdpMLineIndex", skip_serializing_if = "Option::is_none")]
    pub sdp_mline_index: Option<Option<u8>>,
    #[serde(rename = "usernameFragment", skip_serializing_if = "Option::is_none")]
    pub username_fragment: Option<Option<String>>,
}

/// What the database knows of a call, for one of its two phones.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResyncSnapshot {
    pub v: u32,
    pub call_id: String,
    pub call_state: CallState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<Option<EndReason>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_tab_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_offer: Option<Option<LatestOffer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_answer: Option<Option<LatestAnswer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_hold: Option<Option<PeerHold>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_capabilities: Option<Value>,
    /// Only those of the other phone, oldest first.
    pub candidates: Vec<NegotiationCandidates>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestOffer {
    pub neg_id: u32,
    pub sdp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec_plan: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestAnswer {
    pub neg_id: u32,
    pub sdp: String,
}

/// The newest hold (`held`) or resume of the other phone.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PeerHold {
    pub held: bool,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NegotiationCandidates {
    pub neg_id: u32,
    pub candidates: Vec<IceCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Another build's version: "reload to call", whatever the rest looks like.
    UnsupportedVersion(u64),
    Invalid,
}

/// `parseEvent`.
///
/// # Errors
/// The version is judged first, because a newer one may have changed everything else.
pub fn parse_event(input: &Value) -> Result<CallEvent, ParseError> {
    CallEvent::read(of_this_version(input)?).ok_or(ParseError::Invalid)
}

/// `parseSnapshot`. The server passes what it built from the stored rows through this before a phone gets it.
///
/// # Errors
/// As [`parse_event`].
pub fn parse_snapshot(input: &Value) -> Result<ResyncSnapshot, ParseError> {
    ResyncSnapshot::read(of_this_version(input)?).ok_or(ParseError::Invalid)
}

/// `z.uuid()`, which `Uuid::parse_str` is not: version 1 to 8 and the usual variant, or all zeros, or all `f` in small letters.
#[must_use]
pub fn is_call_id(text: &str) -> bool {
    const NONE: &str = "00000000-0000-0000-0000-000000000000";
    const ALL: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";
    let versioned = || {
        text.len() == NONE.len()
            && text.bytes().enumerate().all(|(at, byte)| match at {
                8 | 13 | 18 | 23 => byte == b'-',
                14 => matches!(byte, b'1'..=b'8'),
                19 => matches!(byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
                _ => byte.is_ascii_hexdigit(),
            })
    };
    text == NONE || text == ALL || versioned()
}

/// The rule for tab ids and idempotency keys: 1 to 64 printable ASCII characters, no space.
#[must_use]
pub fn is_tab_id(text: &str) -> bool {
    (1..=MAX_TOKEN_LENGTH).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

/// Whether a codec plan or a capability report is short enough to store and send on. `value` comes from `js_compat::json::parse`.
#[must_use]
pub fn opaque_within_limit(value: &Value) -> bool {
    json::stringify(value).is_ok_and(|text| utf16_len(&text) <= MAX_OPAQUE_JSON_LENGTH)
}

impl CallEvent {
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self.payload {
            Payload::Ready => "ready",
            Payload::Offer { .. } => "offer",
            Payload::Answer { .. } => "answer",
            Payload::Candidates(_) => "candidates",
            Payload::RestartRequest => "restart_request",
            Payload::Hold { .. } => "hold",
            Payload::Resume { .. } => "resume",
            Payload::End { .. } => "end",
            Payload::Ring { .. } => "ring",
            Payload::Cancel => "cancel",
            Payload::AnsweredElsewhere { .. } => "answered_elsewhere",
            Payload::Unavailable => "unavailable",
            Payload::Accepted { .. } => "accepted",
            Payload::Ended { .. } => "ended",
        }
    }

    /// A phone that sends such an event is refused.
    #[must_use]
    pub fn is_server_kind(&self) -> bool {
        match self.payload {
            Payload::Ring { .. }
            | Payload::Cancel
            | Payload::AnsweredElsewhere { .. }
            | Payload::Unavailable
            | Payload::Accepted { .. }
            | Payload::Ended { .. } => true,
            Payload::Ready
            | Payload::Offer { .. }
            | Payload::Answer { .. }
            | Payload::Candidates(_)
            | Payload::RestartRequest
            | Payload::Hold { .. }
            | Payload::Resume { .. }
            | Payload::End { .. } => false,
        }
    }

    fn read(event: &Map<String, Value>) -> Option<Self> {
        let kind = event.get("kind")?.as_str()?;
        let payload = Payload::read(kind, event.get("payload")?)?;
        let neg_id = match payload {
            Payload::Offer { .. } | Payload::Answer { .. } | Payload::Candidates(_) => {
                Some(neg_id(event)?)
            }
            Payload::RestartRequest if event.contains_key("negId") => Some(neg_id(event)?),
            _ => None,
        };
        let expected = 6 + usize::from(neg_id.is_some());
        // Every key below was read, so one more is an unknown one.
        let read = Self {
            call_id: call_id(event)?,
            idempotency_key: token(event.get("idempotencyKey")?)?,
            tab_id: token(event.get("tabId")?)?,
            neg_id,
            payload,
        };
        (event.len() == expected).then_some(read)
    }
}

impl Serialize for CallEvent {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut event = to.serialize_map(None)?;
        event.serialize_entry("v", &CALL_PROTOCOL_VERSION)?;
        event.serialize_entry("callId", &self.call_id)?;
        event.serialize_entry("idempotencyKey", &self.idempotency_key)?;
        event.serialize_entry("tabId", &self.tab_id)?;
        event.serialize_entry("kind", self.kind())?;
        if let Some(neg_id) = self.neg_id {
            event.serialize_entry("negId", &neg_id)?;
        }
        event.serialize_entry("payload", &self.payload)?;
        event.end()
    }
}

impl Payload {
    fn read(kind: &str, input: &Value) -> Option<Self> {
        let keys: &[&str] = match kind {
            "ready" | "restart_request" | "cancel" | "unavailable" => &[],
            "offer" => &["sdp", "codecPlan", "capabilities"],
            "answer" => &["sdp"],
            "candidates" => &["candidates"],
            "hold" | "resume" => &["seq"],
            "end" | "ended" => &["reason"],
            "ring" => &["media"],
            "answered_elsewhere" => &["calleeTabId"],
            "accepted" => &["calleeTabId", "capabilities"],
            _ => return None,
        };
        let payload = strict(input, keys)?;
        Some(match kind {
            "ready" => Self::Ready,
            "offer" => Self::Offer {
                sdp: sdp(payload)?,
                codec_plan: opaque(payload, "codecPlan")?,
                capabilities: opaque(payload, "capabilities")?,
            },
            "answer" => Self::Answer { sdp: sdp(payload)? },
            "candidates" => {
                let candidates = candidates(payload, MAX_CANDIDATES_PER_EVENT)?;
                if candidates.is_empty() {
                    return None;
                }
                Self::Candidates(candidates)
            }
            "restart_request" => Self::RestartRequest,
            "hold" => Self::Hold { seq: seq(payload)? },
            "resume" => Self::Resume { seq: seq(payload)? },
            "end" => Self::End {
                reason: word(payload.get("reason")?)?,
            },
            "ring" => Self::Ring {
                media: word(payload.get("media")?)?,
            },
            "cancel" => Self::Cancel,
            "answered_elsewhere" => Self::AnsweredElsewhere {
                callee_tab_id: token(payload.get("calleeTabId")?)?,
            },
            "unavailable" => Self::Unavailable,
            "accepted" => Self::Accepted {
                callee_tab_id: token(payload.get("calleeTabId")?)?,
                capabilities: opaque(payload, "capabilities")?,
            },
            "ended" => Self::Ended {
                reason: word(payload.get("reason")?)?,
            },
            _ => return None,
        })
    }
}

impl Serialize for Payload {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut payload = to.serialize_map(None)?;
        match self {
            Self::Ready | Self::RestartRequest | Self::Cancel | Self::Unavailable => {}
            Self::Offer {
                sdp,
                codec_plan,
                capabilities,
            } => {
                payload.serialize_entry("sdp", sdp)?;
                if let Some(plan) = codec_plan {
                    payload.serialize_entry("codecPlan", plan)?;
                }
                if let Some(report) = capabilities {
                    payload.serialize_entry("capabilities", report)?;
                }
            }
            Self::Answer { sdp } => payload.serialize_entry("sdp", sdp)?,
            Self::Candidates(candidates) => payload.serialize_entry("candidates", candidates)?,
            Self::Hold { seq } | Self::Resume { seq } => payload.serialize_entry("seq", seq)?,
            Self::End { reason } | Self::Ended { reason } => {
                payload.serialize_entry("reason", reason)?;
            }
            Self::Ring { media } => payload.serialize_entry("media", media)?,
            Self::AnsweredElsewhere { callee_tab_id } => {
                payload.serialize_entry("calleeTabId", callee_tab_id)?;
            }
            Self::Accepted {
                callee_tab_id,
                capabilities,
            } => {
                payload.serialize_entry("calleeTabId", callee_tab_id)?;
                if let Some(report) = capabilities {
                    payload.serialize_entry("capabilities", report)?;
                }
            }
        }
        payload.end()
    }
}

impl IceCandidate {
    fn read(input: &Value) -> Option<Self> {
        let keys = ["candidate", "sdpMid", "sdpMLineIndex", "usernameFragment"];
        let field = strict(input, &keys)?;
        let line = short_line(field.get("candidate")?, 1024)?;
        if !line.is_empty() && !line.starts_with("candidate:") {
            return None;
        }
        Some(Self {
            candidate: line,
            sdp_mid: nullish(field, "sdpMid", |mid| short_line(mid, 32))?,
            sdp_mline_index: nullish(field, "sdpMLineIndex", |index| {
                u8::try_from(whole(index, 0, 63)?).ok()
            })?,
            username_fragment: nullish(field, "usernameFragment", |name| short_line(name, 256))?,
        })
    }
}

impl ResyncSnapshot {
    fn read(field: &Map<String, Value>) -> Option<Self> {
        let keys = [
            "v",
            "callId",
            "callState",
            "endReason",
            "peerTabId",
            "latestOffer",
            "latestAnswer",
            "peerHold",
            "peerCapabilities",
            "candidates",
        ];
        if !only(field, &keys) {
            return None;
        }
        Some(Self {
            v: CALL_PROTOCOL_VERSION,
            call_id: call_id(field)?,
            call_state: word(field.get("callState")?)?,
            end_reason: nullish(field, "endReason", word)?,
            peer_tab_id: nullish(field, "peerTabId", token)?,
            latest_offer: nullish(field, "latestOffer", |offer| {
                let offer = strict(offer, &["negId", "sdp", "codecPlan", "capabilities"])?;
                Some(LatestOffer {
                    neg_id: neg_id(offer)?,
                    sdp: sdp(offer)?,
                    codec_plan: opaque(offer, "codecPlan")?,
                    capabilities: opaque(offer, "capabilities")?,
                })
            })?,
            latest_answer: nullish(field, "latestAnswer", |answer| {
                let answer = strict(answer, &["negId", "sdp"])?;
                Some(LatestAnswer {
                    neg_id: neg_id(answer)?,
                    sdp: sdp(answer)?,
                })
            })?,
            peer_hold: nullish(field, "peerHold", |hold| {
                let hold = strict(hold, &["held", "seq"])?;
                Some(PeerHold {
                    held: hold.get("held")?.as_bool()?,
                    seq: seq(hold)?,
                })
            })?,
            peer_capabilities: opaque(field, "peerCapabilities")?,
            candidates: list(field, MAX_SNAPSHOT_NEGOTIATIONS, |negotiation| {
                let negotiation = strict(negotiation, &["negId", "candidates"])?;
                Some(NegotiationCandidates {
                    neg_id: neg_id(negotiation)?,
                    candidates: candidates(negotiation, MAX_SNAPSHOT_CANDIDATES_PER_NEG)?,
                })
            })?,
        })
    }
}

fn of_this_version(input: &Value) -> Result<&Map<String, Value>, ParseError> {
    let object = input.as_object().ok_or(ParseError::Invalid)?;
    let version = object.get("v").and_then(|v| whole(v, 1, MAX_SAFE_INTEGER));
    match version.ok_or(ParseError::Invalid)? {
        version if version == u64::from(CALL_PROTOCOL_VERSION) => Ok(object),
        other => Err(ParseError::UnsupportedVersion(other)),
    }
}

// The readers below answer `None` for a value that breaks its rule.

fn only(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.keys().all(|key| keys.contains(&key.as_str()))
}

/// An object with no other keys than these.
fn strict<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    input.as_object().filter(|object| only(object, keys))
}

/// A field that may be absent (`Some(None)`) or null (`Some(Some(None))`).
fn nullish<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl FnOnce(&Value) -> Option<T>,
) -> Option<Option<Option<T>>> {
    match object.get(key) {
        None => Some(None),
        Some(Value::Null) => Some(Some(None)),
        Some(value) => read(value).map(|value| Some(Some(value))),
    }
}

/// A codec plan or a capability report: any JSON, null included, or absent.
fn opaque(object: &Map<String, Value>, key: &str) -> Option<Option<Value>> {
    match object.get(key) {
        Some(value) if !opaque_within_limit(value) => None,
        value => Some(value.cloned()),
    }
}

/// `5.0` and `5e0` are the whole number 5, as in JavaScript.
fn whole(value: &Value, min: u64, max: u64) -> Option<u64> {
    let number = value.as_f64()?;
    // Both limits are whole numbers a double holds exactly, so the way back loses nothing.
    (number.fract() == 0.0 && (min as f64..=max as f64).contains(&number)).then_some(number as u64)
}

fn word<T: std::str::FromStr>(value: &Value) -> Option<T> {
    value.as_str()?.parse().ok()
}

fn token(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    is_tab_id(text).then(|| text.to_owned())
}

/// At most `max` code points, which is what zod counts, and no line break: it ends up as a line of a session description.
fn short_line(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.contains(['\r', '\n']) && text.chars().count() <= max).then(|| text.to_owned())
}

fn call_id(object: &Map<String, Value>) -> Option<String> {
    let text = object.get("callId")?.as_str()?;
    is_call_id(text).then(|| text.to_owned())
}

fn neg_id(object: &Map<String, Value>) -> Option<u32> {
    u32::try_from(whole(object.get("negId")?, 1, MAX_NEG_ID)?).ok()
}

fn seq(object: &Map<String, Value>) -> Option<u64> {
    whole(object.get("seq")?, 1, MAX_SAFE_INTEGER)
}

fn sdp(object: &Map<String, Value>) -> Option<String> {
    let text = object.get("sdp")?.as_str()?;
    let starts = text.starts_with("v=0\n") || text.starts_with("v=0\r\n");
    (starts && text.chars().count() <= MAX_SDP_LENGTH).then(|| text.to_owned())
}

fn candidates(object: &Map<String, Value>, max: usize) -> Option<Vec<IceCandidate>> {
    list(object, max, IceCandidate::read)
}

/// The field `candidates` of an event, a negotiation or a snapshot.
fn list<T>(
    object: &Map<String, Value>,
    max: usize,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let items = object.get("candidates")?.as_array()?;
    if items.len() > max {
        return None;
    }
    items.iter().map(read).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Compares every recorded line, and answers how many there are and how many TypeScript accepts. A line has `t`, the JSON text as sent,
    /// `s` for a snapshot, and `r`, what TypeScript made of it: absent for invalid, a number for that version, a text for the value it
    /// keeps, `true` when that is the text sent. `@@` stands for the fragment `p[0]`, `p[1]` times; the first line lists more such marks.
    fn replay(recording: &str) -> (usize, usize) {
        let mut lines = recording.lines();
        let marks: Map<String, Value> = serde_json::from_str(lines.next().unwrap()).unwrap();
        let (mut all, mut accepted) = (0, 0);
        for line in lines {
            let case: Value = serde_json::from_str(line).unwrap();
            let full = |text: &Value| {
                let mut text = text.as_str().unwrap().to_owned();
                for (mark, long) in &marks {
                    text = text.replace(mark, long.as_str().unwrap());
                }
                match case.get("p") {
                    Some(pad) => {
                        let times = usize::try_from(pad[1].as_u64().unwrap()).unwrap();
                        text.replace("@@", &pad[0].as_str().unwrap().repeat(times))
                    }
                    None => text,
                }
            };
            let sent = full(&case["t"]);
            let input = json::parse(&sent).unwrap();
            let got = if case["s"] == true {
                parse_snapshot(&input).map(|snapshot| json::stringify(&snapshot).unwrap())
            } else {
                parse_event(&input).map(|event| {
                    assert_eq!(event.is_server_kind(), case["box"] == true, "{line}");
                    json::stringify(&event).unwrap()
                })
            };
            let expected = match &case["r"] {
                Value::Null => Err(ParseError::Invalid),
                Value::Bool(_) => Ok(sent),
                kept @ Value::String(_) => Ok(full(kept)),
                version => Err(ParseError::UnsupportedVersion(version.as_u64().unwrap())),
            };
            assert!(got == expected, "{line}\n{:.2000}", format!("{got:?}"));
            all += 1;
            accepted += usize::from(got.is_ok());
        }
        (all, accepted)
    }

    /// `oracle/protocol.ts` writes it.
    #[test]
    fn as_typescript_parses() {
        let events = include_str!("../tests/fixtures/shared-lib_calls-1-events.jsonl");
        let (all, accepted) = replay(events);
        assert!(all > 400 && accepted > 150, "{all} {accepted}");
        let snapshots = include_str!("../tests/fixtures/shared-lib_calls-1-snapshots.jsonl");
        let (all, accepted) = replay(snapshots);
        assert!(all > 150 && accepted > 50, "{all} {accepted}");
    }

    /// `scripts/contract/export.ts` writes the file: it moves with the TypeScript, and a constant that did not move with it fails here.
    #[test]
    fn limits_and_what_a_peer_may_say() {
        let words: Value =
            serde_json::from_str(include_str!("../../../contract/calls-protocol.json")).unwrap();
        assert_eq!(words["peerEndReasons"], serde_json::json!(PEER_END_REASONS));
        assert_eq!(
            words["limits"],
            serde_json::json!({
                "sdpLength": MAX_SDP_LENGTH,
                "candidatesPerEvent": MAX_CANDIDATES_PER_EVENT,
                "idempotencyKeyLength": MAX_TOKEN_LENGTH,
                "tabIdLength": MAX_TOKEN_LENGTH,
                "negId": MAX_NEG_ID,
                "snapshotCandidatesPerNeg": MAX_SNAPSHOT_CANDIDATES_PER_NEG,
                "snapshotNegotiations": MAX_SNAPSHOT_NEGOTIATIONS,
                "opaqueJsonLength": MAX_OPAQUE_JSON_LENGTH,
            })
        );
    }

    /// The reader stops it, so nothing here meets such a value.
    #[test]
    fn deep_json_is_refused_before_it_gets_here() {
        let deep = format!("{}{}", "[".repeat(20_000), "]".repeat(20_000));
        assert!(json::parse(&deep).is_err());
    }

    /// `oracle/protocol.ts` writes it.
    #[test]
    #[ignore = "needs ENO_CALL_PROTOCOL_FULL, the path of the unpacked full recording"]
    fn the_full_recording() {
        let path = std::env::var("ENO_CALL_PROTOCOL_FULL").unwrap();
        let (all, accepted) = replay(&std::fs::read_to_string(path).unwrap());
        println!("{all} cases, {accepted} accepted");
        assert!(all >= 200_000 && accepted > 40_000);
    }
}
