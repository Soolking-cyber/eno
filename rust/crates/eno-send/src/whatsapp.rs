//! `src/lib/whatsapp.ts`; unit `shared:lib#67`, note `shared-lib-67.md`.
//!
//! Only the way out: a support reply to somebody who wrote to our WhatsApp number. The way in (the signature, the handshake and the
//! reading of Meta's messages) belongs to the services edition, which this deploy no longer serves.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::Cx;
use eno_fetch::{Bounds, Call, Failure, Reply};
use js_compat::{json, value};
use serde_json::Value;

/// Meta's own address and the version of its API.
const GRAPH: &str = "https://graph.facebook.com/v21.0";
/// The answer is a few hundred bytes.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(15), 1 << 20);
/// The longest text WhatsApp takes, in UTF-16 units.
const LONGEST: usize = 4096;
/// Meta's code for a person whose last message is more than 24 hours old: only an approved template may reach them.
const WINDOW_CLOSED: f64 = 131_047.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendResult {
    Sent {
        /// Meta's id of the message, if the answer names one.
        wamid: Option<String>,
    },
    Failed {
        /// `not_configured`, `wa_` and Meta's code or the HTTP status, `TimeoutError` or `TypeError`.
        error: String,
        /// The 24 hours are over: the reply is saved, and WhatsApp will not take it.
        outside_window: bool,
    },
}

fn failed(error: impl Into<String>) -> SendResult {
    SendResult::Failed {
        error: error.into(),
        outside_window: false,
    }
}

/// Sends a text to somebody who wrote to us. `to`: the number with its country and without the `+`, as Meta gave it.
pub async fn send_whatsapp_text(st: &Cx, to: &str, body: &str) -> SendResult {
    send(st, GRAPH, to, body).await
}

async fn send(st: &Cx, graph: &str, to: &str, body: &str) -> SendResult {
    let (Some(token), Some(phone_id)) = (
        st.config.get("WHATSAPP_TOKEN"),
        st.config.get("WHATSAPP_PHONE_ID"),
    ) else {
        return failed("not_configured");
    };
    let Ok(message) = message(to, body) else {
        return failed("TypeError");
    };
    let call = Call::post(format!("{graph}/{phone_id}/messages"))
        .body("application/json", message)
        .bearer(token);
    match st.fetch.send(call, BOUNDS).await {
        Ok(reply) => read(reply).await,
        Err(Failure::Timeout) => failed("TimeoutError"),
        Err(_) => failed("TypeError"),
    }
}

fn message(to: &str, body: &str) -> serde_json::Result<String> {
    // No preview: a card of our own listing in the middle of a support answer reads as an advertisement.
    Ok(format!(
        r#"{{"messaging_product":"whatsapp","recipient_type":"individual","to":{},"type":"text","text":{{"preview_url":false,"body":{}}}}}"#,
        json::stringify(to)?,
        cut(body)?
    ))
}

/// `JSON.stringify(body.slice(0, 4096))`. A character cut in half stays as the escape of its first half, as JavaScript writes it.
fn cut(body: &str) -> serde_json::Result<String> {
    let mut units = 0;
    for (at, c) in body.char_indices() {
        let next = units + c.len_utf16();
        if next > LONGEST {
            let mut text = json::stringify(&body[..at])?;
            if units < LONGEST {
                let half = c.encode_utf16(&mut [0; 2])[0];
                text.truncate(text.len() - 1);
                text.push_str(&format!("\\u{half:04x}\""));
            }
            return Ok(text);
        }
        units = next;
    }
    json::stringify(body)
}

async fn read(reply: Reply) -> SendResult {
    let (sent, status) = (reply.ok(), reply.status());
    let answer = match reply.bytes().await {
        // Bun reads an empty body as null, but not where the status forbids a body.
        Ok(body) if body.is_empty() && !matches!(status, 204 | 205 | 304) => Some(Value::Null),
        // Whatever else cannot be read says nothing. ⛔ Not a failure: Meta has the message.
        Ok(body) => json::parse_bytes(&body).ok(),
        Err(_) => None,
    };
    // Reading a field of null throws in JavaScript, also after a success.
    if answer == Some(Value::Null) {
        return failed("TypeError");
    }
    let answer = answer.unwrap_or_default();
    if sent {
        let messages = &answer["messages"];
        // JavaScript finds "0" in an object too.
        let first = messages.get(0).or_else(|| messages.get("0"));
        let id = first.and_then(|message| message.get("id"));
        return SendResult::Sent {
            wamid: id.and_then(Value::as_str).map(str::to_owned),
        };
    }
    match answer["error"].get("code") {
        None | Some(Value::Null) => failed(format!("wa_{status}")),
        Some(code) => SendResult::Failed {
            error: format!("wa_{}", value::to_text(Some(code))),
            outside_window: code.as_f64() == Some(WINDOW_CLOSED),
        },
    }
}

#[cfg(test)]
#[path = "whatsapp_tests.rs"]
mod tests;
