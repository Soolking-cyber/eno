//! `src/app/api/classroom/sessions/[id]/stt-token/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! `POST`: a Soniox key good for one socket of a live session. `GET`: may the session still be heard? The page closes its socket when not.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::log::log_warn;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Limit, code, exports};
use js_compat::text::utf16_truncate;
use regress::Regex;
use serde_json::{Map, Value};

use super::me::{Asked, Door, HOUR, Refusal, never_kept, no_store, not_found, plain};
use crate::{
    http::header_text,
    stt_grant::{stt_allowed, stt_grant},
};

const KEYS: Limit = plain("classroom-stt-token", 60, HOUR);
const CHECKS: Limit = plain("classroom-stt-check", 120, HOUR);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions/{id}/stt-token");
    let post = door.profile(Some(&KEYS), grant);
    let get = door.profile(Some(&CHECKS), check);
    Router::new().route(door.path, exports().get(get).post(post).done())
}

fn unknown() -> ApiError {
    not_found(code!("session_not_found"))
}

async fn grant(mut asked: Asked) -> Result<Response, Refusal> {
    if let Some(why) = why_again(asked.request.headers()) {
        let message = "[classroom] live listening opened again after a failure on the page";
        log_warn(message, why);
    }
    let id = asked.param().await.ok_or(unknown())?;
    let (cx, me) = (asked.cx, asked.me.id);
    let db = cx.db.clone();
    // The key is counted before it is made.
    let granted = db.run_to_end(async move {
        let granted = stt_grant(&cx, &id, me, DbTime::now()).await?;
        Ok::<_, Refusal>(granted)
    });
    Ok(no_store(StatusCode::OK, granted.await?))
}

async fn check(mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await.ok_or(unknown())?;
    stt_allowed(&asked.cx, &id, asked.me.id, DbTime::now()).await?;
    Ok(never_kept(StatusCode::NO_CONTENT.into_response()))
}

/// Why the page's last socket failed, for the log: the one place the server hears of it. Codes only; a header that says more is ignored.
fn why_again(headers: &HeaderMap) -> Option<Map<String, Value>> {
    let why = header_text(headers, "x-live-why")?;
    let is_code = |b: u8| b.is_ascii_alphanumeric() || b"_ .:/()-".contains(&b);
    if !(1..=100).contains(&why.len()) || !why.bytes().all(is_code) {
        return None;
    }
    let device = headers.get("user-agent");
    let device = device.map_or_else(String::new, |ua| {
        device_of(&String::from_utf8_lossy(ua.as_bytes()))
    });
    let detail = [("why", why), ("device", device)];
    let detail = detail.map(|(name, value)| (name.to_owned(), Value::from(value)));
    Some(Map::from_iter(detail))
}

struct Devices {
    system: Regex,
    browser: Regex,
    safari: Regex,
}

/// The patterns are fixed and a test compiles them.
static DEVICES: LazyLock<Option<Devices>> = LazyLock::new(|| {
    let compile = || -> Result<Devices, regress::Error> {
        Ok(Devices {
            system: Regex::new(r"(iPhone OS|CPU OS|Android|Mac OS X|Windows NT) ([\d._]+)")?,
            browser: Regex::new(r"(CriOS|FxiOS|EdgiOS|Edg|Chrome|Firefox)\/(\d+)")?,
            safari: Regex::new(r"Version\/([\d.]+).*Safari")?,
        })
    };
    compile()
        .inspect_err(|error| tracing::error!(%error, "sessions_id_stt_token.rs"))
        .ok()
});

/// The phone's system and browser, coarse (`iPhone OS 18_1 · Safari 18.1`), never the whole user agent.
fn device_of(ua: &str) -> String {
    let Some(d) = DEVICES.as_ref() else {
        return String::new();
    };
    let named = |pattern: &Regex| {
        let found = pattern.find(ua)?;
        Some(format!("{} {}", &ua[found.group(1)?], &ua[found.group(2)?]))
    };
    let safari = || Some(format!("Safari {}", &ua[d.safari.find(ua)?.group(1)?]));
    let in_app = ["FBAN", "FBAV", "Zalo", "Instagram"];
    let in_app = in_app.iter().any(|app| ua.contains(app));
    let parts = [
        named(&d.system),
        named(&d.browser).or_else(safari),
        in_app.then(|| "in-app".to_owned()),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    utf16_truncate(&parts.join(" · "), 80)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_log_line_of_the_typescript() {
        let mut seen = [0; 2];
        for line in include_str!("../../tests/fixtures/area-classroom-2-pure.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] != "why" {
                continue;
            }
            let mut headers = HeaderMap::new();
            for (name, value) in [("x-live-why", &case[1]), ("user-agent", &case[2])] {
                if let Some(value) = value.as_str() {
                    headers.insert(name, value.parse().unwrap());
                }
            }
            let ours = json!(why_again(&headers));
            assert_eq!(ours, case[3], "{line}");
            seen[usize::from(ours.is_null())] += 1;
        }
        assert!(seen[0] > 90 && seen[1] > 8, "{seen:?}");
    }
}
