use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// The part of `assertSafeUrl` (`src/lib/ssrf.ts`) that needs no name server: https, no login, and an address in numbers must be public.
/// The parser has already turned every other spelling (`0x7f.1`, `[::ffff:7f00:1]`) into plain numbers.
pub(crate) fn allowed(url: &Url) -> bool {
    let host = match url.host() {
        Some(Host::Domain(name)) => !name.is_empty(),
        Some(Host::Ipv4(ip)) => public_v4(ip),
        Some(Host::Ipv6(ip)) => public_v6(ip),
        None => false,
    };
    host && url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

/// Whether an address belongs to the open internet: the ranges of `src/lib/ssrf.ts`. Everything a machine or a provider uses for itself
/// does not: loopback, private and link-local ranges (cloud metadata lives there), shared and reserved space. IPv6 is allow-first.
/// Stricter than TypeScript in one point: an IPv4 address written as IPv6 (`::ffff:8.8.8.8`) is never public.
#[must_use]
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        // The relays of 6to4, long retired.
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (18..20).contains(&b)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let v4 = |high: u16, low: u16| {
        let ([a, b], [c, d]) = (high.to_be_bytes(), low.to_be_bytes());
        public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match (a, b) {
        // NAT64: a gateway dials the IPv4 address inside it for us.
        (0x64, 0xff9b) => [c, d, e, f] == [0; 4] && v4(g, h),
        // 2001::/23 is for protocols (Teredo and others), then documentation and 6to4.
        (0x2001, 0..0x200 | 0x0db8) | (0x2002, _) => false,
        // 3fff::/20, documentation.
        (0x3fff, 0..0x1000) => false,
        // Beyond 2000::/3 nothing is given out to the public.
        _ => a & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_the_open_internet_counts_as_public() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.18.0.4",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "192.0.0.8",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "203.0.113.7",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "fd12::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:8.8.8.8",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
            "2002:808:808::",
            "192.88.99.1",
            "192.0.2.1",
            "198.51.100.9",
            "198.19.255.255",
            "2001::1",
            "2001:1ff::1",
            "3fff:fff::1",
            "100::1",
            "100:0:0:1::1",
            "5f00::1",
            "fec0::1",
            "64:ff9b:1::808:808",
            "64:ff9b::a9fe:a9fe",
            "::8.8.8.8",
            "::ffff:0:8.8.8.8",
            "2001:db8::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "184.104.179.129",
            "172.15.0.1",
            "100.128.0.1",
            "2606:4700::1111",
            "2001:200::1",
            "2001:4860:4860::8888",
            "3fff:1000::1",
            "198.20.0.1",
            "192.88.98.1",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn an_address_is_judged_however_it_is_written() {
        for url in [
            "http://example.com/",
            "ftp://example.com/",
            "https://name@example.com/",
            "https://:word@example.com/",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://0x7f.1/",
            "https://017700000001/",
            "https://[::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://169.254.169.254/latest/meta-data/",
            "data:text/plain,hi",
        ] {
            assert!(!allowed(&url.parse().unwrap()), "{url}");
        }
        for url in [
            "https://example.com:8443/x",
            "https://8.8.8.8/",
            "https://[2606:4700::1111]/",
        ] {
            assert!(allowed(&url.parse().unwrap()), "{url}");
        }
    }
}
