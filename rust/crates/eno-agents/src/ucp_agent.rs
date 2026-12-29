//! `src/lib/ucp/agent.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.
//!
//! Who is calling: the `UCP-Agent` header and the platform's profile. The profile identifies, it does not authenticate.
//! An outbound fetch per unknown address is a lever, so it is the guarded client's, follows no redirect, is bounded in time
//! and size, is cached, and one address may cause only a few new fetches a minute.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::HeaderMap;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::read_capped::read_capped;
use eno_core::cx::{Cx, Error};
use eno_db::Window;
use eno_fetch::{Bounds, Call, Redirects};
use js_compat::text::{is_space, utf16_len};
use js_compat::value::{to_text, truthy};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::ucp_catalog::UcpRequestError;

pub const UCP_CHECKOUT: &str = "dev.ucp.shopping.checkout";
pub const CHECKOUT_VERSION: &str = "2026-08-25";

const CACHE_SEC: u64 = 3600;
const FAIL_CACHE_SEC: u64 = 60;
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROFILE: usize = 64 * 1024;
pub const PROFILE_FETCHES_PER_MIN: i32 = 10;
const PROFILE_FETCHES_ALL_PER_MIN: i32 = 120;
/// What the TypeScript transport sends when the caller names none.
const AGENT: &str = "undici";

const UNREACHABLE: &str = "profile_unreachable";
const MALFORMED: &str = "profile_malformed";
const INCOMPATIBLE: &str = "capabilities_incompatible";

const NO_PROFILE: &str = "Name your platform's UCP profile, an https:// address: the UCP-Agent header (profile=\"https://…\"), or meta[\"ucp-agent\"].profile over MCP.";

#[derive(Clone, Debug, PartialEq)]
pub enum AgentCheck {
    Ok {
        profile: String,
    },
    Refused {
        code: &'static str,
        content: String,
        status: u16,
    },
    RateLimited {
        content: String,
        reset_sec: i32,
    },
}

#[derive(Debug)]
pub enum CatalogError {
    Request(UcpRequestError),
    Internal(Error),
}

/// A platform profile address as given (the header's, or MCP's `meta["ucp-agent"].profile`), normalised; `None` when it
/// is not https. A caller whose value is no string passes nothing.
#[must_use]
pub fn platform_profile_url(raw: &str) -> Option<String> {
    if raw.is_empty() || utf16_len(raw) > 2048 {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let login = !url.username().is_empty() || url.password().is_some_and(|p| !p.is_empty());
    if url.scheme() != "https" || login {
        return None;
    }
    Some(url.into())
}

/// `\s*profile\s*=\s*"([^"]{1,2048})"` at the start of `text`.
fn profile_member(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(is_space).strip_prefix("profile")?;
    let rest = rest.trim_start_matches(is_space).strip_prefix('=')?;
    let rest = rest.trim_start_matches(is_space).strip_prefix('"')?;
    let value = &rest[..rest.find('"')?];
    (1..=2048).contains(&utf16_len(value)).then_some(value)
}

/// The profile address in a `UCP-Agent` header (`profile="https://…"`), or `None` when there is none or it is not https.
/// Only the first member that reads is tried.
#[must_use]
pub fn agent_profile_url(header: Option<&str>) -> Option<String> {
    let header = header?;
    let starts = std::iter::once(0).chain(header.match_indices(',').map(|(at, _)| at + 1));
    let mut members = starts.filter_map(|at| profile_member(&header[at..]));
    members.next().and_then(platform_profile_url)
}

/// `req.headers.get('ucp-agent')`: repeated headers joined, the bytes read as latin-1.
fn agent_header(headers: &HeaderMap) -> Option<String> {
    let values: Vec<String> = headers
        .get_all("ucp-agent")
        .iter()
        .map(|v| v.as_bytes().iter().map(|&b| char::from(b)).collect())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

/// Read and check the calling platform. `ip` bounds the new profiles one address can make this server fetch.
pub async fn check_agent(cx: &Cx, headers: &HeaderMap, ip: &str) -> AgentCheck {
    let url = agent_profile_url(agent_header(headers).as_deref());
    check_profile(cx, url.as_deref(), ip).await
}

/// Does this platform profile support eno.vn's checkout version?
fn supports_checkout(doc: &Value) -> bool {
    doc.get("ucp")
        .and_then(|u| u.get("capabilities"))
        .and_then(|c| c.get(UCP_CHECKOUT))
        .and_then(Value::as_array)
        .is_some_and(|entries| {
            entries
                .iter()
                .any(|e| e.get("version").and_then(Value::as_str) == Some(CHECKOUT_VERSION))
        })
}

/// What the cache holds, the same as the TypeScript server writes: `{"ok":true}` or `{"ok":false,"code","reason"}`.
fn refused(code: &str, reason: &str) -> Value {
    json!({ "ok": false, "code": code, "reason": reason })
}

fn cache_key(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    format!("ucp:agent:{}", js_compat::base64::encode_url(&digest))
}

/// The profile's verdict from the bytes of its body.
fn judge(body: &[u8]) -> Value {
    let Ok(doc) = js_compat::json::parse(&String::from_utf8_lossy(body)) else {
        return refused(MALFORMED, "the profile is not JSON");
    };
    if !matches!(doc.get("ucp"), Some(Value::Object(_) | Value::Array(_))) {
        return refused(MALFORMED, "the profile has no `ucp` object");
    }
    if supports_checkout(&doc) {
        json!({ "ok": true })
    } else {
        refused(
            INCOMPATIBLE,
            &format!("the profile does not list {UCP_CHECKOUT} at version {CHECKOUT_VERSION}"),
        )
    }
}

fn log(op: &str, error: impl std::fmt::Display) {
    let info = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(info, Map::from_iter([("op".to_owned(), op.into())]));
}

async fn fetch_profile(cx: &Cx, url: &str) -> Value {
    let call = Call::get(url)
        .header("accept", "application/json")
        .header("accept-language", "*")
        .header("sec-fetch-mode", "cors")
        .agent(AGENT)
        .redirects(Redirects::HandBack);
    let failed = |error: eno_fetch::Failure| {
        log("ucp.agent.fetch", error);
        refused(UNREACHABLE, "the profile could not be fetched")
    };
    let reply = match cx
        .fetch
        .send(call, Bounds::new(FETCH_TIMEOUT, MAX_PROFILE))
        .await
    {
        Ok(reply) => reply,
        Err(error) => return failed(error),
    };
    if reply.status() != 200 {
        let reason = format!(
            "the profile answered HTTP {} (redirects are not followed)",
            reply.status()
        );
        return refused(UNREACHABLE, &reason);
    }
    match read_capped(reply, MAX_PROFILE).await {
        Ok(Some(body)) => judge(&body),
        Ok(None) => refused(
            MALFORMED,
            &format!("the profile is larger than {MAX_PROFILE} bytes"),
        ),
        Err(error) => failed(error),
    }
}

/// The answer for a cached or fresh verdict.
fn verdict(url: &str, hit: &Value) -> AgentCheck {
    if truthy(hit.get("ok")) {
        return AgentCheck::Ok {
            profile: url.to_owned(),
        };
    }
    // A failure cached by older code carries no code; it lives 60 s.
    let (code, status) = match hit.get("code").and_then(Value::as_str) {
        Some(MALFORMED) => (MALFORMED, 422),
        Some(INCOMPATIBLE) => (INCOMPATIBLE, 200),
        _ => (UNREACHABLE, 424),
    };
    let reason = to_text(hit.get("reason"));
    AgentCheck::Refused {
        code,
        content: format!("Checkout needs {UCP_CHECKOUT} {CHECKOUT_VERSION}: {reason}."),
        status,
    }
}

/// The same check for a profile address already read (the MCP binding names it in the arguments, not in a header).
pub async fn check_profile(cx: &Cx, url: Option<&str>, ip: &str) -> AgentCheck {
    let Some(url) = url.filter(|url| !url.is_empty()) else {
        return AgentCheck::Refused {
            code: "invalid_profile_url",
            content: NO_PROFILE.to_owned(),
            status: 400,
        };
    };
    let key = cache_key(url);
    // A failed read is a miss.
    let cached = cx.db.kv().get::<Value>(&key).await.ok().flatten();
    if let Some(hit) = cached.filter(|hit| truthy(Some(hit))) {
        return verdict(url, &hit);
    }
    // Per address and overall; the address first, so a refused one never spends the shared budget.
    let minute = Window::minutes(1);
    let mut limit = cx
        .db
        .rate_limit("ucp-agent-fetch", ip, PROFILE_FETCHES_PER_MIN, minute)
        .await;
    if limit.success {
        limit = cx
            .db
            .rate_limit(
                "ucp-agent-fetch-all",
                "all",
                PROFILE_FETCHES_ALL_PER_MIN,
                minute,
            )
            .await;
    }
    if !limit.success {
        return AgentCheck::RateLimited {
            content: "Too many new platform profiles; retry shortly.".to_owned(),
            reset_sec: limit.reset_sec,
        };
    }
    let hit = fetch_profile(cx, url).await;
    let keep = if truthy(hit.get("ok")) {
        CACHE_SEC
    } else {
        FAIL_CACHE_SEC
    };
    let kept = cx
        .db
        .kv()
        .set(&key, &hit, Some(Duration::from_secs(keep)))
        .await;
    if let Err(error) = kept {
        log("ucp.agent.cache", error);
    }
    verdict(url, &hit)
}

#[cfg(test)]
#[path = "ucp_agent_tests.rs"]
mod tests;
