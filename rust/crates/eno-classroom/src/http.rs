//! `src/lib/classroom/http.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{extract::Request, http::HeaderMap};
use eno_guard::{ApiError, code, read_bytes};
use serde_json::{Map, Value};

/// The JSON object in a body of at most `most` bytes.
///
/// # Errors
/// 413 `payload_too_large`; 400 `bad_request` for anything but an object. A byte-order mark is refused too, which `eno_guard::read_json`
/// would drop: `JSON.parse` does not take it.
pub async fn read_capped(request: Request, most: usize) -> Result<Map<String, Value>, ApiError> {
    let bytes = read_bytes(request, most).await;
    let bytes = bytes.map_err(|fault| fault.or(code!("bad_request")))?;
    if bytes.starts_with(b"\xef\xbb\xbf") {
        return Err(ApiError::bad_request());
    }
    match js_compat::json::parse_bytes(&bytes) {
        Ok(Value::Object(body)) => Ok(body),
        _ => Err(ApiError::bad_request()),
    }
}

/// `req.headers.get(name)`: the lines of one name joined, each byte a character.
pub(crate) fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    let lines = headers.get_all(name).iter();
    let mut lines = lines.map(|line| line.as_bytes().iter().copied().map(char::from));
    let mut text: String = lines.next()?.collect();
    for line in lines {
        text.push_str(", ");
        text.extend(line);
    }
    Some(text)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::Body;

    use super::*;

    #[tokio::test]
    async fn bodies_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/area-classroom-2-pure.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] != "readCapped" {
                continue;
            }
            let bytes = js_compat::base64::decode_lenient(case[1].as_str().unwrap());
            let most = usize::try_from(case[2].as_u64().unwrap()).unwrap();
            let request = Request::new(Body::from(bytes));
            let ours = match read_capped(request, most).await {
                Ok(body) => serde_json::json!({ "ok": body }),
                Err(error) => serde_json::json!({ "status": error.status.as_u16() }),
            };
            // As text: 1000 and 1000.0 are one number.
            let as_text = |value| js_compat::json::stringify(value).unwrap();
            assert_eq!(as_text(&ours), as_text(&case[3]), "{line}");
            seen += 1;
        }
        assert!(seen > 25, "{seen}");
        let named = Request::builder().header("content-length", "9");
        let named = named.body(Body::from("{}")).unwrap();
        assert_eq!(read_capped(named, 8).await, Err(ApiError::too_large()));
    }

    #[test]
    fn a_name_sent_twice_is_one_text() {
        let mut headers = HeaderMap::new();
        assert_eq!(header_text(&headers, "x-turn-id"), None);
        headers.append("x-turn-id", "a".parse().unwrap());
        assert_eq!(header_text(&headers, "x-turn-id").as_deref(), Some("a"));
        let odd = axum::http::HeaderValue::from_bytes(b"\xe9").unwrap();
        headers.append("x-turn-id", odd);
        let both = header_text(&headers, "x-turn-id");
        assert_eq!(both.as_deref(), Some("a, \u{e9}"));
    }
}
