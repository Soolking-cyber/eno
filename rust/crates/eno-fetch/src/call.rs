use std::fmt;

use bytes::Bytes;
use js_compat::{json, url::stringify_query};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT},
};
use serde::Serialize;
use url::Url;

use crate::Failure;

/// What a 3xx with an address means for a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redirects {
    /// At most this many. A POST becomes a GET as in a browser, and a key stays with the server it was meant for.
    Follow(usize),
    /// `redirect: 'manual'`: the 3xx is the answer.
    HandBack,
    /// `redirect: 'error'`.
    Fail,
}

/// As `fetch` counts them.
const FETCH: Redirects = Redirects::Follow(20);

/// One question to a server: `fetch(url, init)`.
#[derive(Clone)]
pub struct Call {
    method: Method,
    url: String,
    headers: HeaderMap,
    own_secrets: Vec<HeaderName>,
    body: Option<Bytes>,
    redirects: Redirects,
    /// Something above could not be written. It shows when the call is sent, so that a chain needs no `?` in the middle.
    bad: bool,
}

/// Neither the address nor a header value: both can hold a key.
impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("bytes", &self.body.as_ref().map(Bytes::len))
            .finish_non_exhaustive()
    }
}

/// A call that can be sent.
pub(crate) struct Question {
    pub(crate) method: Method,
    pub(crate) url: Url,
    pub(crate) headers: HeaderMap,
    pub(crate) own_secrets: Vec<HeaderName>,
    pub(crate) body: Option<Bytes>,
}

/// One part of a `multipart/form-data` body.
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    /// With one the part is a file, and its type is written too.
    pub file: Option<(String, String)>,
    pub bytes: Bytes,
}

impl Part {
    pub fn text(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            file: None,
            bytes: Bytes::from(value.into()),
        }
    }

    pub fn file(
        name: impl Into<String>,
        file_name: impl Into<String>,
        kind: impl Into<String>,
        bytes: impl Into<Bytes>,
    ) -> Self {
        Self {
            name: name.into(),
            file: Some((file_name.into(), kind.into())),
            bytes: bytes.into(),
        }
    }
}

impl Call {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: HeaderMap::new(),
            own_secrets: Vec::new(),
            body: None,
            redirects: FETCH,
            bad: false,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::GET, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::POST, url)
    }

    /// Replaces an earlier value of that name.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        match (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            (Ok(name), Ok(value)) => {
                self.headers.insert(name, value);
            }
            _ => self.bad = true,
        }
        self
    }

    /// A header that holds a key: it is never printed and never follows a redirect to another server.
    #[must_use]
    pub fn secret(mut self, name: &str, value: impl AsRef<[u8]>) -> Self {
        match (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_bytes(value.as_ref()),
        ) {
            (Ok(name), Ok(mut value)) => {
                value.set_sensitive(true);
                self.own_secrets.push(name.clone());
                self.headers.insert(name, value);
            }
            _ => self.bad = true,
        }
        self
    }

    /// `Authorization: Bearer <token>`
    #[must_use]
    pub fn bearer(self, token: &str) -> Self {
        self.secret("authorization", format!("Bearer {token}"))
    }

    #[must_use]
    pub fn agent(self, name: &str) -> Self {
        self.header(USER_AGENT.as_str(), name)
    }

    /// `body: JSON.stringify(value)` with `content-type: application/json`.
    #[must_use]
    pub fn json<T: Serialize + ?Sized>(self, value: &T) -> Self {
        match json::stringify(value) {
            Ok(text) => self.body("application/json", text),
            Err(_) => Self { bad: true, ..self },
        }
    }

    /// `body: new URLSearchParams(fields)`, with the content type `fetch` gives it.
    #[must_use]
    pub fn form(self, fields: &[(&str, &str)]) -> Self {
        self.body(
            "application/x-www-form-urlencoded;charset=UTF-8",
            stringify_query(fields),
        )
    }

    /// `body: FormData`. `boundary` separates the parts: random letters and digits, which none of the parts may contain.
    #[must_use]
    pub fn multipart(self, boundary: &str, parts: &[Part]) -> Self {
        let plain = boundary.bytes().all(|b| b.is_ascii_alphanumeric());
        let clash = |bytes: &[u8]| {
            bytes
                .windows(boundary.len().max(1))
                .any(|w| w == boundary.as_bytes())
        };
        if !plain
            || !(16..=70).contains(&boundary.len())
            || parts.iter().any(|part| clash(&part.bytes))
        {
            return Self { bad: true, ..self };
        }
        let mut body = Vec::new();
        for part in parts {
            let name = quoted(&part.name);
            let head = match &part.file {
                None => format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n"
                ),
                Some((file, kind)) if !kind.contains(['\r', '\n']) => format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{}\"\r\nContent-Type: {kind}\r\n\r\n",
                    quoted(file)
                ),
                Some(_) => return Self { bad: true, ..self },
            };
            body.extend_from_slice(head.as_bytes());
            body.extend_from_slice(&part.bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        self.body(&format!("multipart/form-data; boundary={boundary}"), body)
    }

    /// Any other body. A content type set by hand afterwards wins.
    #[must_use]
    pub fn body(mut self, kind: &str, bytes: impl Into<Bytes>) -> Self {
        self.body = Some(bytes.into());
        self.header(CONTENT_TYPE.as_str(), kind)
    }

    /// As `fetch` does it unless this says otherwise: at most 20 are followed.
    #[must_use]
    pub fn redirects(mut self, redirects: Redirects) -> Self {
        self.redirects = redirects;
        self
    }

    pub(crate) fn into_question(self) -> Result<(Question, Redirects), Failure> {
        if self.bad {
            return Err(Failure::BadCall);
        }
        let url = Url::parse(&self.url).map_err(|_| Failure::Refused)?;
        let question = Question {
            method: self.method,
            url,
            headers: self.headers,
            own_secrets: self.own_secrets,
            body: self.body,
        };
        Ok((question, self.redirects))
    }
}

/// A name inside quotes, as browsers write it.
fn quoted(name: &str) -> String {
    name.replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace('"', "%22")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(call: Call) -> (String, String) {
        let (question, _) = call.into_question().unwrap();
        let kind = question.headers[CONTENT_TYPE].to_str().unwrap().to_owned();
        let body = question.body.unwrap();
        (kind, String::from_utf8(body.to_vec()).unwrap())
    }

    #[test]
    fn a_body_is_written_as_fetch_writes_it() {
        let to = "https://example.com/";
        assert_eq!(
            text(Call::post(to).json(&json!({ "b": 1.0, "a": "ế" }))),
            ("application/json".into(), r#"{"b":1,"a":"ế"}"#.into())
        );
        assert_eq!(
            text(Call::post(to).form(&[("a b", "c&d"), ("e", "é~*")])),
            (
                "application/x-www-form-urlencoded;charset=UTF-8".into(),
                "a+b=c%26d&e=%C3%A9%7E*".into()
            )
        );
        let boundary = "eno1234567890abcdef";
        let parts = [
            Part::text("k", "v"),
            Part::file("f", "a\"b.png", "image/png", &b"\x01"[..]),
        ];
        assert_eq!(
            text(Call::post(to).multipart(boundary, &parts)).1,
            "--eno1234567890abcdef\r\nContent-Disposition: form-data; name=\"k\"\r\n\r\nv\r\n--eno1234567890abcdef\r\n\
             Content-Disposition: form-data; name=\"f\"; filename=\"a%22b.png\"\r\nContent-Type: image/png\r\n\r\n\u{1}\r\n--eno1234567890abcdef--\r\n"
        );
    }

    #[test]
    fn a_call_that_cannot_be_written_is_never_sent() {
        let to = "https://example.com/";
        let boundary = "eno1234567890abcdef";
        for call in [
            Call::get(to).header("x-a", "b\r\nx-c: d"),
            Call::get(to).header("x a", "b"),
            Call::get(to).bearer("a\nb"),
            Call::post(to).multipart("short", &[]),
            Call::post(to).multipart(boundary, &[Part::text("k", boundary)]),
            Call::post(to).multipart(boundary, &[Part::file("k", "f", "a\r\nb: c", "")]),
        ] {
            assert_eq!(call.into_question().err(), Some(Failure::BadCall));
        }
    }

    #[test]
    fn a_key_is_not_printed() {
        let call = Call::get("https://example.com/?key=word").bearer("word");
        assert!(!format!("{call:?} {:?}", call.headers).contains("word"));
    }
}
