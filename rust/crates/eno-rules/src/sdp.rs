//! `src/lib/calls/sdp-guard.ts`: what a call description may say, and how a candidate is written again before it is passed on. Why each
//! rule exists stands in the TypeScript file; the phones run that one, and theirs is the check that counts.
//!
//! What the browser alone uses (`sdpFingerprint`, `prepareRemoteSdp`, `normalizeLocalSdp`) stays there. Never trim a description: one
//! without its last line break is refused.

use std::collections::BTreeSet;
use std::net::IpAddr;

/// `SDP_MAX_BYTES`, in UTF-8.
pub const MOST_BYTES: usize = 65_536;
const MOST_PROBLEMS: usize = 32;
const LONGEST_MID: usize = 64;
/// In UTF-16; a real one has about 150.
const LONGEST_CANDIDATE: usize = 1024;
const SHORTEST_PREFIX_V4: u32 = 8;
const SHORTEST_PREFIX_V6: u32 = 16;

/// `SdpGuardErrorCode`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    TooLarge,
    Malformed,
    NoMedia,
    SessionFingerprint,
    FingerprintCount,
    FingerprintInvalid,
    FingerprintAlgorithm,
    FingerprintMismatch,
    BundleCount,
    BundleInvalid,
    BundleMembership,
    MidInvalid,
    SetupInvalid,
}

/// Never the text of a line: it can hold addresses and passwords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Problem {
    pub fault: Fault,
    /// From 0.
    pub section: Option<usize>,
    /// From 1.
    pub line: Option<usize>,
}

/// The relay addresses of the one provider of a call: addresses and prefixes. An entry that is neither lets nothing through, nor does a
/// prefix that is too wide or has bits after its end.
#[derive(Clone, Debug, Default)]
pub struct Relays(Vec<Prefix>);

#[derive(Clone, Copy, Debug)]
struct Prefix {
    v4: bool,
    net: u128,
    /// The bits that may differ.
    host: u128,
}

impl Relays {
    #[must_use]
    pub fn new<'a>(entries: impl IntoIterator<Item = &'a str>) -> Self {
        Self(entries.into_iter().filter_map(Prefix::read).collect())
    }

    /// An IPv4 address written as IPv6 (`::ffff:a.b.c.d`) is an IPv6 address here, as it is to the other phone.
    fn hold(&self, ip: IpAddr) -> bool {
        let bits = bits(ip);
        self.0
            .iter()
            .any(|prefix| prefix.v4 == ip.is_ipv4() && bits & !prefix.host == prefix.net)
    }

    /// Whether an address of a `c=` or `a=rtcp` line may stay.
    fn harmless(&self, address: &str) -> bool {
        address
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_unspecified() || self.hold(ip))
    }
}

impl Prefix {
    fn read(entry: &str) -> Option<Self> {
        let entry = entry.trim_matches(is_js_space);
        let (address, length) = match entry.split_once('/') {
            Some((address, length)) => (address, Some(number(length, 3, 128)?)),
            None => (entry, None),
        };
        let ip: IpAddr = address.parse().ok()?;
        let (width, shortest) = if ip.is_ipv4() {
            (32, SHORTEST_PREFIX_V4)
        } else {
            (128, SHORTEST_PREFIX_V6)
        };
        let length = length.unwrap_or(width);
        if !(shortest..=width).contains(&length) {
            return None;
        }
        let host = (1_u128 << (width - length)) - 1;
        let net = bits(ip);
        (net & host == 0).then_some(Self {
            v4: ip.is_ipv4(),
            net,
            host,
        })
    }
}

fn bits(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(ip) => u128::from(ip.to_bits()),
        IpAddr::V6(ip) => ip.to_bits(),
    }
}

/// What `trim()` of JavaScript takes away.
fn is_js_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// Digits only, zeros in front allowed.
fn number(text: &str, most_digits: usize, most: u32) -> Option<u32> {
    if text.len() > most_digits || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| *n <= most)
}

/// The text of each line and its ending, which is empty for a last line without one. A CR elsewhere belongs to the text.
fn lines(sdp: &str) -> impl Iterator<Item = (&str, &str)> {
    sdp.split_inclusive('\n').map(|line| {
        let text = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        (text, &line[text.len()..])
    })
}

/// A control character, a separator or a space other than the ASCII one: some parser ends a line or a word there and libwebrtc does not.
fn is_ambiguous(c: char) -> bool {
    c.is_control() || (c != ' ' && c.is_whitespace()) || matches!(c, '\u{180e}' | '\u{feff}')
}

/// A line that libwebrtc and every other parser read the same way: `<small letter>=<value>`, ASCII except in the free text of `s=` and
/// `i=`, and no `a=name::`.
fn is_well_formed(text: &str) -> bool {
    let [kind @ b'a'..=b'z', b'=', first, ..] = text.as_bytes() else {
        return false;
    };
    if *first == b' ' && *kind != b's' {
        return false;
    }
    let free = matches!(kind, b's' | b'i');
    if text
        .chars()
        .any(|c| is_ambiguous(c) || (!free && !c.is_ascii()))
    {
        return false;
    }
    attribute(text).is_none_or(|(_, rest)| !rest.starts_with("::"))
}

/// The name of an `a=` line and the rest, which begins with a colon or a space or is empty.
fn attribute(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix("a=")?;
    Some(text.split_at(text.find([':', ' ']).unwrap_or(text.len())))
}

/// RFC 8866, `token`.
fn is_token(text: &str) -> bool {
    (1..=LONGEST_MID).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\"(),/:;<=>?@[\\]".contains(&b))
}

/// The sha-256 digest of an `a=fingerprint` line.
fn digest(rest: &str) -> Result<&str, Fault> {
    let (algorithm, digest) = rest
        .strip_prefix(':')
        .and_then(|value| value.split_once(' '))
        .filter(|(_, digest)| !digest.contains(' '))
        .ok_or(Fault::FingerprintInvalid)?;
    if !algorithm.eq_ignore_ascii_case("sha-256") {
        let named = (1..=16).contains(&algorithm.len())
            && algorithm
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        return Err(if named {
            Fault::FingerprintAlgorithm
        } else {
            Fault::FingerprintInvalid
        });
    }
    let good = digest.len() == 32 * 3 - 1
        && digest.bytes().enumerate().all(|(at, b)| {
            if at % 3 == 2 {
                b == b':'
            } else {
                b.is_ascii_hexdigit()
            }
        });
    if good {
        Ok(digest)
    } else {
        Err(Fault::FingerprintInvalid)
    }
}

/// One `m=` line and what stands under it.
#[derive(Default)]
struct Section<'a> {
    /// With their lines.
    digests: Vec<(Result<&'a str, Fault>, usize)>,
    /// `None` is one that is no token.
    mids: Vec<Option<&'a str>>,
}

struct Bundle<'a> {
    section: Option<usize>,
    line: usize,
    /// Spelled as libwebrtc wants it. Another spelling is a group to some parsers, so it counts too.
    exact: bool,
    mids: Vec<&'a str>,
}

impl<'a> Bundle<'a> {
    /// The value of an `a=group` line, when the group is a bundle.
    fn read(value: &'a str, section: Option<usize>, line: usize) -> Option<Self> {
        let mut fields = value.trim_start_matches(' ').split(' ');
        fields
            .next()
            .filter(|name| name.eq_ignore_ascii_case("BUNDLE"))?;
        Some(Self {
            section,
            line,
            exact: value.starts_with("BUNDLE"),
            mids: fields.collect(),
        })
    }
}

#[derive(Default)]
struct Report(Vec<Problem>);

impl Report {
    fn add(&mut self, fault: Fault, section: Option<usize>, line: Option<usize>) {
        if self.0.len() < MOST_PROBLEMS {
            self.0.push(Problem {
                fault,
                section,
                line,
            });
        }
    }
}

/// `validateRemoteSdp`: every problem, up to a cap. An empty list is a good description.
#[must_use]
pub fn problems(sdp: &str, most_bytes: usize) -> Vec<Problem> {
    let mut report = Report::default();
    if sdp.len() > most_bytes {
        report.add(Fault::TooLarge, None, None);
    } else if sdp.is_empty() {
        report.add(Fault::Malformed, None, None);
    } else {
        inspect(sdp, &mut report);
    }
    report.0
}

fn inspect(sdp: &str, report: &mut Report) {
    // The whole text first: whether reading it line by line means the same to every parser.
    let ambiguous = lines(sdp)
        .position(|(text, _)| text.contains(is_ambiguous))
        .map(|at| at + 1);
    if ambiguous.is_some() {
        report.add(Fault::Malformed, None, ambiguous);
    }
    if !sdp.ends_with('\n') {
        // TypeScript stops counting at the first ambiguous character.
        let line = ambiguous.unwrap_or_else(|| lines(sdp).count());
        report.add(Fault::Malformed, None, Some(line));
    }
    if lines(sdp).next().is_none_or(|(text, _)| text != "v=0") {
        report.add(Fault::Malformed, None, Some(1));
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut bundles: Vec<Bundle> = Vec::new();
    // In this section, or above the first.
    let mut has_setup = false;
    for (at, (text, _)) in lines(sdp).enumerate() {
        let line = Some(at + 1);
        if text.starts_with("m=") {
            sections.push(Section::default());
            has_setup = false;
        }
        let section = sections.len().checked_sub(1);
        if !is_well_formed(text) {
            report.add(Fault::Malformed, section, line);
            continue;
        }
        let Some((name, rest)) = attribute(text) else {
            continue;
        };
        // libwebrtc ignores such a name, a parser that does not look at the case obeys it.
        if name.bytes().any(|b| b.is_ascii_uppercase()) {
            report.add(Fault::Malformed, section, line);
        }
        let value = rest.strip_prefix(':');
        match name.to_ascii_lowercase().as_str() {
            "fingerprint" => match sections.last_mut() {
                Some(section) => section.digests.push((digest(rest), at + 1)),
                None => report.add(Fault::SessionFingerprint, None, line),
            },
            "group" => match value {
                Some(value) => bundles.extend(Bundle::read(value, section, at + 1)),
                None => report.add(Fault::Malformed, section, line),
            },
            "mid" => match sections.last_mut() {
                Some(section) => section.mids.push(value.filter(|mid| is_token(mid))),
                None => report.add(Fault::MidInvalid, None, line),
            },
            "setup" => {
                let known = matches!(value, Some("actpass" | "active" | "passive"));
                if has_setup || !known {
                    report.add(Fault::SetupInvalid, section, line);
                }
                has_setup = true;
            }
            _ => {}
        }
    }

    if sections.is_empty() {
        report.add(Fault::NoMedia, None, None);
    }
    one_certificate(&sections, report);
    one_bundle(&sections, &bundles, report);
}

/// Exactly one sha-256 fingerprint in each section, and the same everywhere.
fn one_certificate(sections: &[Section], report: &mut Report) {
    let mut certificate: Option<&str> = None;
    let mut mismatch = false;
    for (at, section) in sections.iter().enumerate() {
        if section.digests.len() != 1 {
            let second = section.digests.get(1).map(|(_, line)| *line);
            report.add(Fault::FingerprintCount, Some(at), second);
        }
        for (digest, line) in &section.digests {
            match digest {
                Ok(digest) => {
                    mismatch |= !certificate
                        .get_or_insert(digest)
                        .eq_ignore_ascii_case(digest);
                }
                Err(fault) => report.add(*fault, Some(at), Some(*line)),
            }
        }
    }
    if mismatch {
        report.add(Fault::FingerprintMismatch, None, None);
    }
}

/// Exactly one valid mid in each section, none twice, and one group at the top that names exactly these.
fn one_bundle(sections: &[Section], bundles: &[Bundle], report: &mut Report) {
    let mut owned = BTreeSet::new();
    let mut mids = Vec::with_capacity(sections.len());
    for (at, section) in sections.iter().enumerate() {
        let mid = match section.mids.as_slice() {
            [mid] => *mid,
            _ => None,
        };
        if !mid.is_some_and(|mid| owned.insert(mid)) {
            report.add(Fault::MidInvalid, Some(at), None);
        }
        mids.push(mid);
    }

    let [group] = bundles else {
        let second = bundles.get(1).map(|group| group.line);
        report.add(Fault::BundleCount, None, second);
        return;
    };
    let mut listed = BTreeSet::new();
    let mut strangers = 0;
    let mut bad = group.section.is_some() || !group.exact;
    for mid in &group.mids {
        let new = listed.insert(*mid);
        bad |= !new || !is_token(mid);
        strangers += usize::from(new && !owned.contains(mid));
    }
    if bad {
        report.add(Fault::BundleInvalid, group.section, Some(group.line));
    }
    for (at, mid) in mids.iter().enumerate() {
        if !mid.is_some_and(|mid| listed.contains(mid)) {
            report.add(Fault::BundleMembership, Some(at), None);
        }
    }
    for _ in 0..strangers {
        report.add(Fault::BundleMembership, None, Some(group.line));
    }
}

/// `sanitizeCandidateLine`: the line written again from checked fields only, or nothing when it is no relay candidate of this call. The
/// empty text, which ends the candidates, is none either.
#[must_use]
pub fn candidate(line: &str, relays: &Relays) -> Option<String> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.encode_utf16().count() > LONGEST_CANDIDATE
        || line.contains(|c: char| c.is_ascii_control())
    {
        return None;
    }
    let (prefix, body) = match line.strip_prefix("a=") {
        Some(body) => ("a=", body),
        None => ("", line),
    };
    let (name, fields) = body.split_once(':')?;
    if !name.eq_ignore_ascii_case("candidate") {
        return None;
    }
    let fields: Vec<&str> = fields.split(' ').collect();
    let [
        foundation,
        component,
        transport,
        priority,
        address,
        port,
        "typ",
        "relay",
        extensions @ ..,
    ] = fields.as_slice()
    else {
        return None;
    };
    if foundation.len() > 32 || !is_ice(foundation) || !transport.eq_ignore_ascii_case("udp") {
        return None;
    }
    let component = number(component, 3, 256).filter(|n| *n > 0)?;
    let priority = number(priority, 10, u32::MAX)?;
    let port = number(port, 5, 65_535).filter(|n| *n > 0)?;
    let ip: IpAddr = address.parse().ok().filter(|ip| relays.hold(*ip))?;

    // The last good value of a name counts; every other extension is left out.
    let [mut generation, mut network_id, mut network_cost] = [None; 3];
    let mut ufrag = None;
    for [name, value] in extensions.as_chunks().0 {
        match *name {
            "generation" => generation = number(value, 10, u32::MAX).or(generation),
            "ufrag" if (4..=256).contains(&value.len()) && is_ice(value) => ufrag = Some(value),
            "network-id" => network_id = number(value, 5, 65_535).or(network_id),
            "network-cost" => network_cost = number(value, 5, 65_535).or(network_cost),
            _ => {}
        }
    }

    let nowhere = nowhere(ip.is_ipv6());
    let mut out = format!(
        "{prefix}candidate:{foundation} {component} udp {priority} {ip} {port} typ relay raddr {nowhere} rport 0"
    );
    let extensions = [
        ("generation", generation.map(|n| n.to_string())),
        ("ufrag", ufrag.map(ToString::to_string)),
        ("network-id", network_id.map(|n| n.to_string())),
        ("network-cost", network_cost.map(|n| n.to_string())),
    ];
    for (name, value) in extensions {
        if let Some(value) = value {
            out.extend([" ", name, " ", &value]);
        }
    }
    Some(out)
}

/// RFC 8839, `ice-char`.
fn is_ice(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

fn nowhere(v6: bool) -> &'static str {
    if v6 { "::" } else { "0.0.0.0" }
}

/// `sanitizeSdp`: candidates written again or dropped, other addresses blanked, lines dropped that parsers read differently. Everything
/// else stays as it is, line endings too. The result can be longer than the text.
#[must_use]
pub fn sanitize(sdp: &str, relays: &Relays) -> String {
    let mut out = String::with_capacity(sdp.len());
    for (text, ending) in lines(sdp).filter(|(text, _)| is_well_formed(text)) {
        let name = attribute(text).map(|(name, _)| name.to_ascii_lowercase());
        match name.as_deref() {
            Some("candidate") => match candidate(text, relays) {
                Some(candidate) => out.push_str(&candidate),
                None => continue,
            },
            Some("remote-candidates") => continue,
            Some("rtcp") => out.push_str(&rtcp(text, relays)),
            None if text.starts_with("c=") => out.push_str(connection(text, relays)),
            _ => out.push_str(text),
        }
        out.push_str(ending);
    }
    out
}

/// `c=IN IP4|IP6 <address>`. As in TypeScript, an address that may stay is not compared with the family before it.
fn connection<'a>(text: &'a str, relays: &Relays) -> &'a str {
    let v6 = text.strip_prefix("c=IN IP6 ");
    let address = text.strip_prefix("c=IN IP4 ").or(v6);
    if address.is_some_and(|address| relays.harmless(address)) {
        text
    } else if v6.is_some_and(|address| !address.contains(' ')) {
        "c=IN IP6 ::"
    } else {
        "c=IN IP4 0.0.0.0"
    }
}

/// `a=rtcp:<port>`, with or without ` IN IP4|IP6 <address>`.
fn rtcp(text: &str, relays: &Relays) -> String {
    known_rtcp(text, relays).unwrap_or_else(|| "a=rtcp:9 IN IP4 0.0.0.0".to_owned())
}

fn known_rtcp(text: &str, relays: &Relays) -> Option<String> {
    let value = text.strip_prefix("a=rtcp:")?;
    let (port, place) = match value.split_once(' ') {
        Some((port, place)) => (port, Some(place)),
        None => (value, None),
    };
    number(port, 5, u32::MAX)?;
    let Some(place) = place else {
        return Some(text.to_owned());
    };
    let v6 = place.strip_prefix("IN IP6 ");
    let address = place.strip_prefix("IN IP4 ").or(v6)?;
    if address.is_empty() || address.contains(' ') {
        return None;
    }
    if relays.harmless(address) {
        return Some(text.to_owned());
    }
    let family = if v6.is_some() { "IP6" } else { "IP4" };
    let nowhere = nowhere(v6.is_some());
    Some(format!("a=rtcp:{port} IN {family} {nowhere}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The comparison with TypeScript is in `eno-calls`, where a test can read JSON.

    #[test]
    fn the_limit_counts_bytes_and_includes_the_last() {
        let one = |fault| Problem {
            fault,
            section: None,
            line: None,
        };
        let sdp = "v=0\r\ns=é\r\n";
        assert_eq!(sdp.len(), 11);
        let good_size = [one(Fault::NoMedia), one(Fault::BundleCount)];
        assert_eq!(problems(sdp, 11), good_size);
        assert_eq!(problems(sdp, 10), [one(Fault::TooLarge)]);
        let mut long = sdp.to_owned();
        while long.len() + 16 <= MOST_BYTES {
            long.push_str("a=x:0123456789\r\n");
        }
        long.push_str(&format!(
            "s={}\r\n",
            "x".repeat(MOST_BYTES - long.len() - 4)
        ));
        assert_eq!(problems(&long, MOST_BYTES), good_size);
        long.insert(5, ' ');
        assert_eq!(problems(&long, MOST_BYTES), [one(Fault::TooLarge)]);
    }

    #[test]
    fn a_hostile_text_does_not_make_the_report_long() {
        assert_eq!(problems(&"A\n".repeat(30_000), MOST_BYTES).len(), 32);
        let group = format!("v=0\na=group:BUNDLE{}\n", " 0".repeat(30_000));
        assert_eq!(problems(&group, MOST_BYTES).len(), 3);
    }
}
