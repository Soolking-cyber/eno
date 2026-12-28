//! `src/lib/mcp/read-capped.ts`; unit `shared:lib/mcp#4`, note `shared-lib_mcp-4.md`.

use std::{future::poll_fn, pin::Pin};

use axum::body::{Body, HttpBody};
use axum::http::HeaderMap;
use js_compat::number;

/// `headers.get(name)`: one character for each byte, a repeated header joined with ", ".
#[must_use]
pub fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    let values: Vec<String> = headers
        .get_all(name)
        .iter()
        .map(|value| {
            let bytes = value.as_bytes().trim_ascii();
            bytes.iter().map(|&byte| char::from(byte)).collect()
        })
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

/// The body as text, or `None` once it passes `max` bytes, whatever Content-Length says. The rest of a body that is too large is never
/// read. Broken UTF-8 becomes U+FFFD and one byte-order mark is dropped.
///
/// # Errors
/// When the connection broke before the body ended.
pub async fn read_capped(
    headers: &HeaderMap,
    mut body: Body,
    max: usize,
) -> Result<Option<String>, axum::Error> {
    if declares_more(headers, max) {
        return Ok(None);
    }
    let mut read = Capped::new(max);
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        if let Ok(chunk) = frame?.into_data()
            && !read.take(&chunk)
        {
            return Ok(None);
        }
    }
    Ok(Some(read.into_text()))
}

fn declares_more(headers: &HeaderMap, max: usize) -> bool {
    let declared =
        header_text(headers, "content-length").map_or(0.0, |text| number::from_text(&text));
    declared.is_finite() && declared > max as f64
}

struct Capped {
    bytes: Vec<u8>,
    max: usize,
}

impl Capped {
    fn new(max: usize) -> Self {
        let bytes = Vec::new();
        Self { bytes, max }
    }

    /// False when the chunk does not fit any more.
    fn take(&mut self, chunk: &[u8]) -> bool {
        let fits = chunk.len() <= self.max - self.bytes.len();
        if fits {
            self.bytes.extend_from_slice(chunk);
        }
        fits
    }

    fn into_text(self) -> String {
        let bytes = self.bytes.strip_prefix(b"\xef\xbb\xbf");
        String::from_utf8_lossy(bytes.unwrap_or(&self.bytes)).into_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    /// Content-Length headers, chunks (a character is a byte), limit, answer, chunks read, whether the rest was cancelled.
    type Case = (Vec<String>, Vec<String>, usize, Option<String>, usize, bool);

    fn bytes(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn a_body_is_read_as_the_typescript_reads_it() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib_mcp-4.json")).unwrap();
        assert!(cases.len() > 300);
        for (lengths, chunks, max, answer, pulled, cancelled) in cases {
            let mut headers = HeaderMap::new();
            for length in &lengths {
                let value = HeaderValue::from_bytes(&bytes(length)).unwrap();
                headers.append("content-length", value);
            }
            let refused = declares_more(&headers, max);
            assert_eq!(
                refused,
                answer.is_none() && !cancelled,
                "{lengths:?} against {max}"
            );
            if !refused {
                let mut read = Capped::new(max);
                let fit = chunks.iter().take_while(|c| read.take(&bytes(c))).count();
                assert_eq!(fit + usize::from(cancelled), pulled, "{chunks:?}, {max}");
                let text = (fit == chunks.len()).then(|| read.into_text());
                assert_eq!(text, answer, "{chunks:?}, {max}");
            }
            let body = Body::from(bytes(&chunks.concat()));
            let text = read_capped(&headers, body, max).await.unwrap();
            assert_eq!(text, answer, "{lengths:?}, {chunks:?}, {max}");
        }
    }

    #[test]
    fn a_header_is_read_as_javascript_reads_it() {
        let mut headers = HeaderMap::new();
        assert_eq!(header_text(&headers, "mcp-name"), None);
        headers.append("mcp-name", HeaderValue::from_bytes(b" \xe9\t").unwrap());
        assert_eq!(header_text(&headers, "mcp-name").as_deref(), Some("\u{e9}"));
        headers.append("mcp-name", HeaderValue::from_static(""));
        assert_eq!(
            header_text(&headers, "mcp-name").as_deref(),
            Some("\u{e9}, ")
        );
    }
}
