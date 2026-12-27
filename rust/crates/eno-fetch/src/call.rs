use std::fmt;

use js_compat::{json, url::stringify_query};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT},
};
use serde::Serialize;

use crate::Failure;

/// One question to a server: `fetch(url, init)`. So far a POST, which is all that asks for one.
///
/// Redirects are the client's own (see [`crate::Fetch`]). A public client follows them, and the library drops `Authorization`
/// on the way to another host but not a key in a header of its own; a client for our own addresses follows none.
#[derive(Clone)]
pub struct Call {
    pub(crate) method: Method,
    pub(crate) url: String,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Option<Vec<u8>>,
    /// Something above could not be written. It shows when the call is sent, so that a chain needs no `?` in the middle.
    bad: bool,
}

/// Neither the address nor a header value: both can hold a key.
impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("bytes", &self.body.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

impl Call {
    pub fn post(url: impl Into<String>) -> Self {
        Self {
            method: Method::POST,
            url: url.into(),
            headers: HeaderMap::new(),
            body: None,
            bad: false,
        }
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

    /// A header that holds a key: it is never printed.
    #[must_use]
    pub fn secret(mut self, name: &str, value: impl AsRef<[u8]>) -> Self {
        match (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_bytes(value.as_ref()),
        ) {
            (Ok(name), Ok(mut value)) => {
                value.set_sensitive(true);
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

    /// Any other body. A content type set by hand afterwards wins.
    #[must_use]
    pub fn body(mut self, kind: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.body = Some(bytes.into());
        self.header(CONTENT_TYPE.as_str(), kind)
    }

    pub(crate) fn checked(self) -> Result<Self, Failure> {
        if self.bad {
            Err(Failure::BadCall)
        } else {
            Ok(self)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(call: Call) -> (String, String) {
        let call = call.checked().unwrap();
        let kind = call.headers[CONTENT_TYPE].to_str().unwrap().to_owned();
        (kind, String::from_utf8(call.body.unwrap()).unwrap())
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
    }

    #[test]
    fn a_call_that_cannot_be_written_is_never_sent() {
        let to = "https://example.com/";
        for call in [
            Call::post(to).header("x-a", "b\r\nx-c: d"),
            Call::post(to).header("x a", "b"),
            Call::post(to).bearer("a\nb"),
        ] {
            assert_eq!(call.checked().err(), Some(Failure::BadCall));
        }
    }

    #[test]
    fn a_key_is_not_printed() {
        let call = Call::post("https://example.com/?key=word")
            .bearer("word")
            .secret("x-key", "word");
        assert!(!format!("{call:?} {:?}", call.headers).contains("word"));
    }
}
