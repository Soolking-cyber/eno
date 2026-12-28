//! `src/lib/mt-local.ts`: the client of the translator on our own server (`infra/vn-node/mt-server`). What it answers passes
//! [`gate_translation`] first: a refused text comes back as `None`, so that the caller can pay for that one alone.
//!
//! One [`MtLocal`] for the process, made from `MT_LOCAL_URL` and `MT_CHAT_URL`.
//!
//! Unlike TypeScript, a redirect to another server is not followed and an answer over 16 MiB is refused. Both count as no answer.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::{Duration, Instant};

use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp};
use serde::Serialize;
use serde_json::Value;

use crate::mt_gate::{MtReject, gate_translation};

/// How long a caller in the background waits. The largest chunk behind an import takes some minutes, and a caller who gives up does not
/// stop the server.
pub const LONG_TIMEOUT_MS: i64 = 600_000;
/// How long a caller waits for whom a person waits.
pub const INTERACTIVE_TIMEOUT_MS: i64 = 15_000;

/// The most the chat server gets of a caller's time: a hung one must leave some for the other.
const LANE_TIMEOUT: Duration = Duration::from_secs(4);
const LEAST_LEFT: Duration = Duration::from_secs(1);
const MOST_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMtResult {
    /// One for each text: the translation, or `None` where the gate refused it.
    pub values: Vec<Option<String>>,
    /// How many were refused, by reason, in the order they came up.
    pub rejects: Vec<(MtReject, u64)>,
}

#[derive(Clone, Debug)]
struct Server {
    url: String,
    /// `None` when the configured address is none: every call then fails, as a `fetch` of it would.
    fetch: Option<Fetch>,
}

impl Server {
    fn new(base: &str) -> Self {
        let fetch = Fetch::inside(HangUp::Fails, &[base])
            .inspect_err(|error| tracing::error!(%error, "[mt-local] address"))
            .ok();
        Self {
            // Bun, too, asks for `/translate` where the address ends in a slash.
            url: format!("{}/translate", base.trim_end_matches('/')),
            fetch,
        }
    }
}

/// Cheap to clone.
#[derive(Clone, Debug)]
pub struct MtLocal {
    shared: Option<Server>,
    /// A second server for people who are waiting: the shared one works through one queue, and an import can fill it.
    chat: Option<Server>,
}

/// `body: JSON.stringify({ texts, source, target })`
#[derive(Serialize)]
struct Question<'a> {
    texts: &'a [String],
    source: &'a str,
    target: &'a str,
}

fn set(url: Option<&str>) -> Option<&str> {
    url.filter(|url| !url.is_empty())
}

impl MtLocal {
    /// `MT_LOCAL_URL` and `MT_CHAT_URL`. The second alone counts for nothing.
    #[must_use]
    pub fn new(shared: Option<&str>, chat: Option<&str>) -> Self {
        let shared = set(shared);
        let chat = set(chat).filter(|chat| shared.is_some_and(|shared| shared != *chat));
        Self {
            shared: shared.map(Server::new),
            chat: chat.map(Server::new),
        }
    }

    /// `localMtConfigured`
    #[must_use]
    pub fn configured(&self) -> bool {
        self.shared.is_some()
    }

    /// `localTranslate`: `None` for the whole chunk only when no server gave a usable answer in time. `interactive` asks the chat server
    /// first, `short_ok` is that of [`gate_translation`].
    pub async fn translate(
        &self,
        texts: &[String],
        source: &str,
        target: &str,
        timeout_ms: i64,
        interactive: bool,
        short_ok: bool,
    ) -> Option<LocalMtResult> {
        let shared = self.shared.as_ref()?;
        if texts.is_empty() {
            return None;
        }
        let ask = async |server: &Server, time: Duration| {
            let answered = answers(server, texts, source, target, time).await?;
            judged(texts, answered, source, target, short_ok).await
        };
        let mut left = Duration::from_millis(u64::try_from(timeout_ms).unwrap_or(0));
        if let Some(chat) = self.chat.as_ref().filter(|_| interactive) {
            let started = Instant::now();
            if let Some(answer) = ask(chat, LANE_TIMEOUT.min(left / 2)).await {
                return Some(answer);
            }
            left = left.saturating_sub(started.elapsed());
            if left < LEAST_LEFT {
                return None;
            }
        }
        ask(shared, left).await
    }
}

/// What the server made of each text, unjudged. A list of another length is not used: its answers would be stored with the wrong texts.
async fn answers(
    server: &Server,
    texts: &[String],
    source: &str,
    target: &str,
    time: Duration,
) -> Option<Vec<Value>> {
    let question = Question {
        texts,
        source,
        target,
    };
    let asked = async {
        let fetch = server.fetch.as_ref().ok_or(Failure::BadCall)?;
        let call = Call::post(&server.url).json(&question);
        let reply = fetch.send(call, Bounds::new(time, MOST_BYTES)).await?;
        if !reply.ok() {
            tracing::error!(status = reply.status(), "[mt-local] HTTP");
            return Ok(None);
        }
        reply.json().await.map(Some)
    };
    let mut body = match asked.await {
        Ok(body) => body?,
        Err(error) => {
            let error: Failure = error;
            tracing::error!(%error, "[mt-local] request failed");
            return None;
        }
    };
    let list = match body.get_mut("translations").map(Value::take) {
        Some(Value::Array(list)) => Ok(list),
        other => Err(other),
    };
    let got = match list {
        Ok(list) if list.len() == texts.len() => return Some(list),
        Ok(list) => list.len().to_string(),
        Err(other) => type_of(other.as_ref()).to_owned(),
    };
    tracing::error!(got, wanted = texts.len(), "[mt-local] misaligned response");
    None
}

/// `typeof`
fn type_of(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::String(_)) => "string",
        Some(Value::Number(_)) => "number",
        Some(Value::Bool(_)) => "boolean",
        Some(_) => "object",
    }
}

/// The gate on every answer, away from the threads that serve requests: a chunk can hold 28,000 letters.
async fn judged(
    texts: &[String],
    answers: Vec<Value>,
    source: &str,
    target: &str,
    short_ok: bool,
) -> Option<LocalMtResult> {
    let (texts, source, target) = (texts.to_vec(), source.to_owned(), target.to_owned());
    let judge = move || {
        let mut rejects: Vec<(MtReject, u64)> = Vec::new();
        let mut gate = |(text, answer): (String, Value)| {
            let answer = match answer {
                Value::String(answer) => answer,
                _ => String::new(),
            };
            let Some(reason) =
                gate_translation(&text, &answer, Some(&target), Some(&source), short_ok)
            else {
                return Some(answer);
            };
            match rejects.iter_mut().find(|(known, _)| *known == reason) {
                Some((_, count)) => *count += 1,
                None => rejects.push((reason, 1)),
            }
            None
        };
        let values = texts.into_iter().zip(answers).map(&mut gate).collect();
        LocalMtResult { values, rejects }
    };
    tokio::task::spawn_blocking(judge)
        .await
        .inspect_err(|error| tracing::error!(%error, "[mt-local] gate"))
        .ok()
}

#[cfg(test)]
#[path = "mt_local_tests.rs"]
mod tests;
