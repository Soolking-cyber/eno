//! `src/lib/auth-origin.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! Where a sign-in may come back to on a developer's own machine. Everywhere else it is the configured address, never the one the
//! request names.
//!
//! ⛔ A caller may use [`loopback_origin`] only when both [`server_auth_uses_request_origin`] and [`is_loopback_host`] say yes.

#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::Config;
use js_compat::text::to_lower_case;

/// `host` is the raw `Host` header, with a port or without.
#[must_use]
pub fn is_loopback_host(host: Option<&str>) -> bool {
    let host = host.unwrap_or_default();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let name = name.strip_prefix('[').unwrap_or(name);
    let name = name.strip_suffix(']').unwrap_or(name);
    matches!(&*to_lower_case(name), "localhost" | "127.0.0.1" | "::1")
}

/// Always `http`: a server on one's own machine has no certificate.
#[must_use]
pub fn loopback_origin(host: &str) -> String {
    format!("http://{host}")
}

/// `NODE_ENV` is `development` or `LOCAL_AUTH` is `1`. Neither is set on the live server.
#[must_use]
pub fn server_auth_uses_request_origin(config: &Config) -> bool {
    config.get("NODE_ENV") == Some("development") || config.get("LOCAL_AUTH") == Some("1")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// `[function, input, answer]` from `oracle/pure.ts`.
    #[test]
    fn answers_as_typescript() {
        let text = include_str!("../tests/fixtures/shared-lib-6-origin.jsonl");
        for line in text.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let given = &case[1];
            let answer = match case[0].as_str().unwrap() {
                "host" => {
                    let host = given.as_str();
                    json!([
                        is_loopback_host(host),
                        loopback_origin(host.unwrap_or_default())
                    ])
                }
                _ => {
                    let names = ["NODE_ENV", "LOCAL_AUTH"].into_iter().enumerate();
                    let values = names.filter_map(|(i, name)| {
                        Some((name.to_owned(), given[i].as_str()?.to_owned()))
                    });
                    json!(server_auth_uses_request_origin(&Config::new(values)))
                }
            };
            assert_eq!(answer, case[2], "{given}");
        }
        assert!(text.lines().count() >= 100);
    }
}
