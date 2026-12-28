//! `src/lib/ip-key.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.
//!
//! `eno_guard::rate_key_for_ip` is the pilot's copy of the second function; its prefix is private.

/// The first four hextets of an IPv6 address, `::` expanded. No check that it is an address.
pub fn ipv6_prefix64(a: &str) -> String {
    let addr = a.strip_prefix('[').unwrap_or(a);
    let addr = addr.strip_suffix(']').unwrap_or(addr);
    let addr = addr.split('%').next().unwrap_or_default();
    let groups = |side: &str| -> Vec<String> {
        if side.is_empty() {
            return Vec::new();
        }
        side.split(':').map(str::to_owned).collect()
    };
    // `split('::')` in JavaScript, of which only the first two parts are read.
    let mut parts = addr.split("::");
    let mut full = groups(parts.next().unwrap_or_default());
    if let Some(tail) = parts.next() {
        let tail = groups(tail);
        let zeros = 8usize.saturating_sub(full.len() + tail.len());
        full.extend(std::iter::repeat_n("0".to_owned(), zeros));
        full.extend(tail);
    }
    let short: Vec<&str> = full.iter().take(4).map(|g| without_zeros(g)).collect();
    short.join(":")
}

/// `x.replace(/^0+(?=.)/, '') || '0'`: the last zero stays unless something that `.` matches follows it.
fn without_zeros(group: &str) -> &str {
    let zeros = group.len() - group.trim_start_matches('0').len();
    let dot = |c: char| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let cut = match group[zeros..].chars().next() {
        Some(next) if dot(next) => zeros,
        _ => zeros.saturating_sub(1),
    };
    match &group[cut..] {
        "" => "0",
        rest => rest,
    }
}

/// The key a limit by address uses: IPv4 as it is, IPv6 by its /64.
pub fn rate_key_for_ip(ip: &str) -> String {
    if ip.contains(':') {
        format!("v6:{}", ipv6_prefix64(ip))
    } else {
        ip.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_same_keys_as_typescript() {
        let cases: Vec<(String, String, String)> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-23-ip.json")).unwrap();
        for (input, prefix, key) in cases {
            assert_eq!(ipv6_prefix64(&input), prefix, "{input:?}");
            assert_eq!(rate_key_for_ip(&input), key, "{input:?}");
        }
    }
}
