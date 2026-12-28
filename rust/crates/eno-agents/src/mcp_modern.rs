//! `src/lib/mcp/modern.ts`; unit `shared:lib/mcp#4`, note `shared-lib_mcp-4.md`.
//!
//! MCP 2026-07-28 beside the versions with a handshake, on the same address. A request of the new revision names its version in
//! `params._meta` and repeats version, method and name in headers, which the server must compare with the body. The routes answer with
//! their older handler and restate the answer with [`modernize`]. Nothing here reads a clock or asks anybody.

use axum::http::HeaderMap;
use eno_base::mcp_read_capped::header_text;
use js_compat::{base64, text::trim, value::to_text};
use serde_json::{Map, Value, json};

/// The revision in which every request stands alone.
pub const MODERN_VERSION: &str = "2026-07-28";
/// Those `initialize` negotiates, newest first.
pub const LEGACY_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Newest first.
pub const ALL_VERSIONS: [&str; 5] = [
    MODERN_VERSION,
    LEGACY_VERSIONS[0],
    LEGACY_VERSIONS[1],
    LEGACY_VERSIONS[2],
    LEGACY_VERSIONS[3],
];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

const HEADER_MISMATCH: i32 = -32020;
const UNSUPPORTED_PROTOCOL_VERSION: i32 = -32022;

/// How long a client may keep a list or a read. They change only with a deploy.
pub const LIST_TTL_MS: u32 = 900_000;

/// The methods whose answer carries [`LIST_TTL_MS`].
const CACHEABLE: [&str; 7] = [
    "server/discover",
    "tools/list",
    "resources/list",
    "resources/templates/list",
    "resources/read",
    "skills/list",
    "skills/get",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Era<'a> {
    /// `meta_version`: a version of the handshake named in `_meta`. The header must still agree ([`legacy_meta_mismatch`]).
    Legacy {
        meta_version: Option<&'a str>,
    },
    Modern {
        version: &'a str,
    },
    /// Answered with [`unsupported_version_error`], so that the client can try again.
    Unsupported {
        requested: &'a str,
    },
    /// The version in `_meta` is not text: there is nothing to compare the header with.
    Malformed,
}

/// Which era serves this message. A notification and `initialize` are always legacy, whatever they carry.
#[must_use]
pub fn era_of(msg: &Value) -> Era<'_> {
    let legacy = Era::Legacy { meta_version: None };
    let is_notification = msg.get("id").is_none_or(Value::is_null);
    if is_notification || msg.get("method").and_then(Value::as_str) == Some("initialize") {
        return legacy;
    }
    match version_field(msg) {
        None => legacy,
        Some(Value::String(version)) if version == MODERN_VERSION => Era::Modern { version },
        Some(Value::String(version)) if LEGACY_VERSIONS.contains(&version.as_str()) => {
            let meta_version = Some(version.as_str());
            Era::Legacy { meta_version }
        }
        Some(Value::String(requested)) => Era::Unsupported { requested },
        Some(_) => Era::Malformed,
    }
}

/// The version a message names in `params._meta`, also a notification.
#[must_use]
pub fn meta_version(msg: &Value) -> Option<&str> {
    version_field(msg)?.as_str()
}

/// None when the key is absent; null when somebody wrote null.
fn version_field(msg: &Value) -> Option<&Value> {
    msg.get("params")?.get("_meta")?.get(META_VERSION)
}

/// A version of the handshake in `_meta`: the header must equal it, but may be missing, because the oldest versions had none.
#[must_use]
pub fn legacy_meta_mismatch(headers: &HeaderMap, version: &str) -> Option<String> {
    let sent = header_text(headers, "mcp-protocol-version")?;
    (trim(&sent) != version).then(|| disagree("MCP-Protocol-Version", &sent, version))
}

/// What the headers of a modern request must repeat: the version, the method and, for the three methods that have one, the name.
/// `None` when they agree with the body, else the sentence for [`header_mismatch_error`].
#[must_use]
pub fn header_mismatch(headers: &HeaderMap, msg: &Value, version: &str) -> Option<String> {
    let Some(sent) = header_text(headers, "mcp-protocol-version") else {
        return Some(missing("MCP-Protocol-Version"));
    };
    if trim(&sent) != version {
        return Some(disagree("MCP-Protocol-Version", &sent, version));
    }
    let Some(sent) = header_text(headers, "mcp-method") else {
        return Some(missing("Mcp-Method"));
    };
    let method = msg.get("method");
    if !is_header_safe(&sent) || method.and_then(Value::as_str) != Some(trim(&sent)) {
        let method = clip(&to_text(method));
        return Some(disagree("Mcp-Method", &sent, &method));
    }
    let field = match trim(&sent) {
        "tools/call" | "prompts/get" => "name",
        "resources/read" => "uri",
        _ => return None,
    };
    let Some(sent) = header_text(headers, "mcp-name") else {
        return Some(missing("Mcp-Name"));
    };
    let Some(name) = decode_header_value(trim(&sent)) else {
        return Some("Header mismatch: Mcp-Name header value is malformed".to_owned());
    };
    let body = msg.get("params").and_then(|params| params.get(field));
    let agrees = body.and_then(Value::as_str) == Some(&name);
    (!agrees).then(|| disagree("Mcp-Name", &name, &clip(&to_text(body))))
}

fn missing(header: &str) -> String {
    format!("Header mismatch: {header} header is missing")
}

fn disagree(header: &str, sent: &str, body: &str) -> String {
    let sent = clip(sent);
    format!("Header mismatch: {header} header value '{sent}' does not match body value '{body}'")
}

/// The first 80 characters, as JavaScript counts them, with a question mark for each that is not plain ASCII. The mark for the cut is an
/// ellipsis in TypeScript and comes out as a question mark too.
fn clip(s: &str) -> String {
    let mut units = s.encode_utf16();
    let plain = |unit| match u8::try_from(unit) {
        Ok(byte @ b' '..=b'~') => char::from(byte),
        _ => '?',
    };
    let mut clipped: String = units.by_ref().take(80).map(plain).collect();
    if units.next().is_some() {
        clipped.push('?');
    }
    clipped
}

/// Visible ASCII, space and tab.
fn is_header_safe(value: &str) -> bool {
    value.bytes().all(|b| matches!(b, b' '..=b'~' | b'\t'))
}

/// `=?base64?…?=` decoded, anything else as it was sent. `None` for characters a header may not carry and for Base64 that is not the one
/// spelling of its bytes: a stricter server on the way could read another name from it.
#[must_use]
pub fn decode_header_value(raw: &str) -> Option<String> {
    if !is_header_safe(raw) {
        return None;
    }
    let Some(encoded) = base64_part(raw) else {
        return Some(raw.to_owned());
    };
    let bytes = base64::decode_lenient(encoded);
    if base64::encode(&bytes) != encoded {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// `/^=\?base64\?([A-Za-z0-9+/]*={0,2})\?=$/`
fn base64_part(raw: &str) -> Option<&str> {
    let part = raw.strip_prefix("=?base64?")?.strip_suffix("?=")?;
    let digits = part.trim_end_matches('=');
    let is_digit = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/');
    (part.len() - digits.len() <= 2 && digits.bytes().all(is_digit)).then_some(part)
}

/// Lists the versions to try again with.
#[must_use]
pub fn unsupported_version_error(id: Option<&Value>, requested: &str) -> Value {
    let data = json!({ "supported": ALL_VERSIONS, "requested": requested });
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": UNSUPPORTED_PROTOCOL_VERSION, "message": "Unsupported protocol version", "data": data },
    })
}

#[must_use]
pub fn header_mismatch_error(id: Option<&Value>, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": HEADER_MISMATCH, "message": message } })
}

/// Answered "Method not found" to a modern request.
#[must_use]
pub fn is_removed_in_modern(method: &str) -> bool {
    matches!(method, "ping" | "logging/setLevel")
}

/// The extensions `server/discover` states: the cards of the tools and the skills, both without settings.
#[must_use]
pub fn modern_extensions() -> Value {
    json!({ "io.modelcontextprotocol/ui": {}, "io.modelcontextprotocol/skills": {} })
}

/// The answer of an older handler as the new revision states it: `resultType`, the server's identity in `_meta` beside what is already
/// there and, for a list or a read, how long to keep it. "public", because the lists differ by address and never by caller. An error stays
/// as it is.
#[must_use]
pub fn modernize(method: &str, mut response: Value, server_info: &Value) -> Value {
    let Some(result) = response.get_mut("result").and_then(Value::as_object_mut) else {
        return response;
    };
    let mut set = |key: &str, value: Value| result.insert(key.to_owned(), value);
    set("resultType", json!("complete"));
    if CACHEABLE.contains(&method) {
        set("ttlMs", json!(LIST_TTL_MS));
        set("cacheScope", json!("public"));
    }
    let meta = result.entry("_meta").or_insert(Value::Null);
    if !meta.is_object() {
        *meta = Value::Object(Map::new());
    }
    if let Some(meta) = meta.as_object_mut() {
        meta.insert(META_SERVER_INFO.to_owned(), server_info.clone());
    }
    response
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::collections::HashMap;

    use axum::http::{HeaderMap, HeaderName, HeaderValue};
    use js_compat::json::{parse, stringify};

    use super::*;
    use crate::mcp_server_card_auth::bearer_card_header;
    use crate::mcp_tool_types::{ToolAnnotations, tool_access};

    fn text(value: &Value) -> &str {
        value.as_str().unwrap()
    }

    fn headers(pairs: &Value) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for pair in pairs.as_array().unwrap() {
            let bytes: Vec<u8> = text(&pair[1])
                .chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap())
                .collect();
            let name = HeaderName::from_bytes(text(&pair[0]).as_bytes()).unwrap();
            headers.append(name, HeaderValue::from_bytes(&bytes).unwrap());
        }
        headers
    }

    fn era(msg: &Value) -> Value {
        match era_of(msg) {
            Era::Legacy { meta_version: None } => json!({ "kind": "legacy" }),
            Era::Legacy { meta_version } => {
                json!({ "kind": "legacy", "metaVersion": meta_version })
            }
            Era::Modern { version } => json!({ "kind": "modern", "version": version }),
            Era::Unsupported { requested } => {
                json!({ "kind": "unsupported", "requested": requested })
            }
            Era::Malformed => json!({ "kind": "malformed" }),
        }
    }

    /// Every case is a function's name, its arguments and what the TypeScript made of them (oracle/x.ts). JSON whose spelling or order
    /// counts is text.
    #[test]
    fn everything_is_as_in_the_typescript() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib_mcp-4.json")).unwrap();
        let info = &fixture["info"];
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for case in fixture["cases"].as_array().unwrap() {
            let c = case.as_array().unwrap();
            let kind = text(&c[0]);
            *seen.entry(kind).or_default() += 1;
            match kind {
                "decode" => assert_eq!(json!(decode_header_value(text(&c[1]))), c[2], "{case}"),
                "era" => {
                    let msg = parse(text(&c[1])).unwrap();
                    assert_eq!(era(&msg), c[2], "{case}");
                    assert_eq!(json!(meta_version(&msg)), c[3], "{case}");
                }
                "legacy" => {
                    let got = legacy_meta_mismatch(&headers(&c[1]), text(&c[2]));
                    assert_eq!(json!(got), c[3], "{case}");
                }
                "headers" => {
                    let msg = parse(text(&c[2])).unwrap();
                    let got = header_mismatch(&headers(&c[1]), &msg, text(&c[3]));
                    assert_eq!(json!(got), c[4], "{case}");
                }
                "modernize" => {
                    let once = modernize(text(&c[1]), parse(text(&c[2])).unwrap(), info);
                    assert_eq!(stringify(&once).unwrap(), text(&c[3]), "{case}");
                    let twice = modernize(text(&c[1]), once, info);
                    assert_eq!(stringify(&twice).unwrap(), text(&c[4]), "{case}");
                }
                "refusals" => {
                    let id = c[1].as_str().map(|id| parse(id).unwrap());
                    let version = unsupported_version_error(id.as_ref(), text(&c[2]));
                    assert_eq!(stringify(&version).unwrap(), text(&c[3]), "{case}");
                    let header = header_mismatch_error(id.as_ref(), text(&c[2]));
                    assert_eq!(stringify(&header).unwrap(), text(&c[4]), "{case}");
                }
                "removed" => assert_eq!(json!(is_removed_in_modern(text(&c[1]))), c[2], "{case}"),
                "access" => {
                    let hints: ToolAnnotations = serde_json::from_str(text(&c[1])).unwrap();
                    assert_eq!(tool_access(&hints).as_str(), text(&c[2]), "{case}");
                    assert_eq!(stringify(&hints).unwrap(), text(&c[1]));
                }
                "card" => {
                    let card = bearer_card_header(text(&c[1]), text(&c[2]));
                    assert_eq!(stringify(&card).unwrap(), text(&c[3]), "{case}");
                }
                _ => panic!("no such function: {kind}"),
            }
        }
        assert_eq!(seen.len(), 9);
    }

    #[test]
    fn the_constants_are_those_of_the_typescript() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib_mcp-4.json")).unwrap();
        let ours = json!({
            "modern": MODERN_VERSION,
            "legacy": LEGACY_VERSIONS,
            "all": ALL_VERSIONS,
            "metaVersion": META_VERSION,
            "metaServerInfo": META_SERVER_INFO,
            "mismatch": HEADER_MISMATCH,
            "unsupported": UNSUPPORTED_PROTOCOL_VERSION,
            "ttl": LIST_TTL_MS,
            "extensions": stringify(&modern_extensions()).unwrap(),
        });
        assert_eq!(ours, fixture["constants"]);
    }
}
