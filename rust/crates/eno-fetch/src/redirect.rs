//! The Fetch standard's redirect, as `safeFetch` (`src/lib/ssrf.ts`) and Bun's `fetch` follow it.

use reqwest::{
    Method, StatusCode,
    header::{
        AUTHORIZATION, CONTENT_ENCODING, CONTENT_LANGUAGE, CONTENT_LOCATION, CONTENT_TYPE, COOKIE,
        HeaderMap, LOCATION, PROXY_AUTHORIZATION,
    },
};
use url::Url;

use crate::{Failure, call::Question};

pub(crate) fn is_one(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

/// Where the answer sends us, if it does.
pub(crate) fn next(
    status: StatusCode,
    headers: &HeaderMap,
    from: &Url,
) -> Result<Option<Url>, Failure> {
    if !is_one(status) {
        return Ok(None);
    }
    let Some(to) = headers.get(LOCATION) else {
        // `fetch` hands such an answer back.
        return Ok(None);
    };
    let to = String::from_utf8_lossy(to.as_bytes());
    from.join(&to).map(Some).map_err(|_| Failure::Redirected)
}

impl Question {
    pub(crate) fn redirected(mut self, status: StatusCode, to: Url) -> Self {
        let becomes_get = match status.as_u16() {
            301 | 302 => self.method == Method::POST,
            303 => !matches!(self.method, Method::GET | Method::HEAD),
            _ => false,
        };
        if becomes_get {
            self.method = Method::GET;
            self.body = None;
            for name in [
                CONTENT_TYPE,
                CONTENT_ENCODING,
                CONTENT_LANGUAGE,
                CONTENT_LOCATION,
            ] {
                self.headers.remove(name);
            }
        }
        if to.origin() != self.url.origin() {
            for name in [AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION] {
                self.headers.remove(name);
            }
            // Keys the standard does not know, because each service names its own.
            for name in self.own_secrets.drain(..) {
                self.headers.remove(name);
            }
        }
        self.url = to;
        self
    }
}
