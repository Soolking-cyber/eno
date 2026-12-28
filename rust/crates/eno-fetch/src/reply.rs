use std::{fmt, time::Duration};

use bytes::Bytes;
use reqwest::{Response, header::HeaderMap};
use serde_json::Value;
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    time::{Instant, timeout_at},
};
use url::Url;

use crate::Failure;

/// The head of an answer has arrived. Its body is read by one of the methods that take `self`; dropping it closes the connection.
pub struct Reply {
    response: Response,
    url: Url,
    deadline: Instant,
    left: usize,
}

/// Not the address: a key can be in it.
impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl Reply {
    pub(crate) fn new(response: Response, url: Url, deadline: Instant, most: usize) -> Self {
        Self {
            response,
            url,
            deadline,
            left: most,
        }
    }

    /// With a smaller bound for the body than the call named.
    pub(crate) fn at_most(self, bytes: usize) -> Self {
        Self {
            left: self.left.min(bytes),
            ..self
        }
    }

    #[must_use]
    pub fn status(&self) -> u16 {
        self.response.status().as_u16()
    }

    /// `response.ok`
    #[must_use]
    pub fn ok(&self) -> bool {
        self.response.status().is_success()
    }

    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        self.response.headers()
    }

    /// `response.headers.get(name)`. None also for a value that is not plain text; of several, the first.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers().get(name)?.to_str().ok()
    }

    /// `response.url`: where the last redirect led.
    #[must_use]
    pub fn url(&self) -> &str {
        self.url.as_str()
    }

    /// The next piece of the body, `None` at its end. For an answer that is passed on while it arrives: `idle` is the longest silence.
    /// The time and the size given with the call hold as well.
    pub async fn chunk(&mut self, idle: Duration) -> Result<Option<Bytes>, Failure> {
        let until = self.deadline.min(Instant::now() + idle);
        self.next(until).await
    }

    async fn next(&mut self, until: Instant) -> Result<Option<Bytes>, Failure> {
        match timeout_at(until, self.response.chunk()).await {
            Err(_) => Err(Failure::Timeout),
            Ok(Err(_)) => Err(Failure::Cut),
            Ok(Ok(None)) => Ok(None),
            Ok(Ok(Some(chunk))) => {
                self.left = self
                    .left
                    .checked_sub(chunk.len())
                    .ok_or(Failure::TooLarge)?;
                Ok(Some(chunk))
            }
        }
    }

    pub async fn bytes(mut self) -> Result<Vec<u8>, Failure> {
        // A body that names its size is refused before any of it is read.
        if self
            .response
            .content_length()
            .is_some_and(|size| usize::try_from(size).map_or(true, |size| size > self.left))
        {
            return Err(Failure::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = self.next(self.deadline).await? {
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// The first bytes of a body, as many as the call allows; the rest is not read. For a page where only the head matters.
    pub async fn first_bytes(mut self) -> Result<Vec<u8>, Failure> {
        let mut body = Vec::new();
        while self.left > 0 {
            match timeout_at(self.deadline, self.response.chunk()).await {
                Err(_) => return Err(Failure::Timeout),
                Ok(Err(_)) => return Err(Failure::Cut),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(chunk))) => {
                    let take = chunk.len().min(self.left);
                    body.extend_from_slice(&chunk[..take]);
                    self.left -= take;
                }
            }
        }
        Ok(body)
    }

    /// The body as `response.text()` reads it: a byte-order mark is dropped, a broken byte becomes U+FFFD.
    pub async fn text(self) -> Result<String, Failure> {
        self.bytes().await.map(|body| decode(&body))
    }

    /// [`Reply::first_bytes`] as text. A letter cut in half at the end becomes U+FFFD.
    pub async fn first_text(self) -> Result<String, Failure> {
        self.first_bytes().await.map(|body| decode(&body))
    }

    /// `response.json()`
    pub async fn json(self) -> Result<Value, Failure> {
        let text = self.text().await?;
        js_compat::json::parse(&text).map_err(|_| Failure::NotJson)
    }

    /// Writes the body as it arrives and returns its size. After an error `to` holds a part of it: the caller removes the file.
    pub async fn save(mut self, to: &mut (impl AsyncWrite + Unpin)) -> Result<u64, Failure> {
        let mut size = 0;
        while let Some(chunk) = self.next(self.deadline).await? {
            to.write_all(&chunk).await.map_err(|_| Failure::NotStored)?;
            size += chunk.len() as u64;
        }
        to.flush().await.map_err(|_| Failure::NotStored)?;
        Ok(size)
    }
}

fn decode(body: &[u8]) -> String {
    let body = body
        .strip_prefix(b"\xef\xbb\xbf".as_slice())
        .unwrap_or(body);
    String::from_utf8_lossy(body).into_owned()
}
