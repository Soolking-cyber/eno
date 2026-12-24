//! The twins of `src/lib/client-ip.ts` and `src/lib/ip-key.ts`.

use std::sync::Arc;

use axum::http::HeaderMap;

use crate::rules::header;

/// The visitor's address, put on every request the guard lets through. `off-edge` when nothing proves it came through
/// Cloudflare: one shared key, so going around the edge never buys a fresh limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientIp(pub Arc<str>);

/// Only for a request that came through the edge: anyone else can write these headers.
pub(crate) fn forwarded(headers: &HeaderMap) -> String {
    for name in ["cf-connecting-ip", "x-real-ip"] {
        if let Some(value) = header(headers, name).filter(|v| !v.is_empty()) {
            return value.trim().to_owned();
        }
    }
    let list = header(headers, "x-forwarded-for").unwrap_or_default();
    match list.split(',').next().map(str::trim) {
        Some(first) if !first.is_empty() => first.to_owned(),
        _ => "anon".to_owned(),
    }
}

/// The key a limit by address uses: IPv4 as it is, IPv6 by its /64, which one subscriber holds whole.
#[must_use]
pub fn rate_key_for_ip(ip: &str) -> String {
    if ip.contains(':') {
        format!("v6:{}", prefix_64(ip))
    } else {
        ip.to_owned()
    }
}

fn prefix_64(ip: &str) -> String {
    let ip = ip.strip_prefix('[').unwrap_or(ip);
    let ip = ip.strip_suffix(']').unwrap_or(ip);
    let ip = ip.split('%').next().unwrap_or_default();
    let groups = |side: &'_ str| -> Vec<String> {
        side.split(':')
            .filter(|_| !side.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut sides = ip.split("::");
    let mut all = groups(sides.next().unwrap_or_default());
    if let Some(tail) = sides.next().map(groups) {
        let zeros = 8usize.saturating_sub(all.len() + tail.len());
        all.extend(std::iter::repeat_n("0".to_owned(), zeros));
        all.extend(tail);
    }
    let short = all
        .iter()
        .take(4)
        .map(|group| match group.trim_start_matches('0') {
            "" => "0",
            rest => rest,
        });
    short.collect::<Vec<_>>().join(":")
}
