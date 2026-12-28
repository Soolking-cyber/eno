//! `src/lib/consent-value.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.
//!
//! What a visitor agreed to: `p` personalisation, `a` analytics, `d` advertising. Anything unreadable, expired or absent is a no.
//! `consentModeState` and `OUTCOME_COPY_VERSION` serve only the browser and stay there.

use axum::http::{HeaderMap, header};
use js_compat::{
    text::{trim, trim_start},
    url::decode_component,
};

pub const CONSENT_V2_KEY: &str = "eno-consent-v2";
/// The first version's cookie of one host.
pub const LEGACY_LOCAL_KEY: &str = "eno-cookie-consent";
/// The first version's cookie of the whole domain.
pub const LEGACY_SHARED_KEY: &str = "eno-consent";
pub const CONSENT_VERSION: i64 = 2;
pub const CONSENT_COPY_VERSION: &str = "2026-12-13";
pub const CONSENT_MAX_AGE_S: i64 = 365 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsentFlags {
    pub p: bool,
    pub a: bool,
    pub d: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredConsent {
    pub p: bool,
    pub a: bool,
    pub d: bool,
    /// Seconds since 1970.
    pub ts: u64,
    pub cid: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentSource {
    V2,
    Legacy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentAnswer {
    pub flags: ConsentFlags,
    pub ts: Option<u64>,
    pub cid: Option<String>,
    pub source: ConsentSource,
}

/// `NATIVE_UA_RE.test(user_agent)`: the request comes from eno's own app.
#[must_use]
pub fn is_native_ua(user_agent: &str) -> bool {
    user_agent.contains("EnoNativeApp") || user_agent.contains("EnoNativeTabs")
}

#[must_use]
pub fn is_consent_id(v: &str) -> bool {
    (8..=64).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[must_use]
pub fn serialize_consent(s: &StoredConsent) -> String {
    format!(
        "v2.{}{}{}.{}.{}",
        u8::from(s.p),
        u8::from(s.a),
        u8::from(s.d),
        s.ts,
        s.cid
    )
}

#[must_use]
pub fn parse_consent_v2(raw: Option<&str>) -> Option<StoredConsent> {
    let (flags, rest) = trim(raw?).strip_prefix("v2.")?.split_once('.')?;
    let (ts, cid) = rest.split_once('.')?;
    let bit = |b: u8| match b {
        b'0' => Some(false),
        b'1' => Some(true),
        _ => None,
    };
    let &[p, a, d] = flags.as_bytes() else {
        return None;
    };
    if !is_digits(ts, 12) || !is_consent_id(cid) {
        return None;
    }
    Some(StoredConsent {
        p: bit(p)?,
        a: bit(a)?,
        d: bit(d)?,
        ts: ts.parse().ok().filter(|&ts| ts > 0)?,
        cid: cid.to_owned(),
    })
}

/// `^\d{1,max}$`
fn is_digits(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

#[must_use]
pub fn is_consent_expired(s: &StoredConsent, now_s: i64) -> bool {
    now_s.saturating_sub_unsigned(s.ts) > CONSENT_MAX_AGE_S
}

/// The one reading rule. `None` means the visitor is asked (again); it is never a yes.
///
/// A second-version value that is there but expired or malformed also shuts out the older places: every write stamps a refusal there, and
/// an expired yes must not turn into a lasting no.
#[must_use]
pub fn resolve_consent(
    v2_cookie: Option<&str>,
    v2_local: Option<&str>,
    legacy: &[Option<&str>],
    now_s: i64,
) -> Option<ConsentAnswer> {
    let filled = |raw: &Option<&str>| raw.is_some_and(|raw| !raw.is_empty());
    if let Some(raw) = v2_cookie.filter(|raw| !raw.is_empty()).or(v2_local)
        && !raw.is_empty()
    {
        let stored = parse_consent_v2(Some(raw)).filter(|s| !is_consent_expired(s, now_s))?;
        return Some(ConsentAnswer {
            flags: ConsentFlags {
                p: stored.p,
                a: stored.a,
                d: stored.d,
            },
            ts: Some(stored.ts),
            cid: Some(stored.cid),
            source: ConsentSource::V2,
        });
    }
    match legacy.iter().copied().find(filled)?? {
        "essential" | "accepted" => Some(ConsentAnswer {
            flags: ConsentFlags::default(),
            ts: None,
            cid: None,
            source: ConsentSource::Legacy,
        }),
        _ => None,
    }
}

/// The name in a `Host` header, in lower case; `None` unless it is a plain name with at most a possible port.
fn host_name(host: Option<&str>) -> Option<String> {
    let host = host?;
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let port_ok = port
        .is_none_or(|port| is_digits(port, 5) && port.parse::<u32>().is_ok_and(|n| n <= 65_535));
    let name_ok = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    (port_ok && name_ok).then(|| name.to_ascii_lowercase())
}

fn is_canonical(name: &str) -> bool {
    matches!(
        name,
        "eno.vn" | "www.eno.vn" | "eno.forum" | "www.eno.forum"
    )
}

/// The bare domain or `www` of a live site: the only hosts that may name a signed-in account on a consent record.
#[must_use]
pub fn is_canonical_eno_host(host: Option<&str>) -> bool {
    host_name(host).is_some_and(|name| is_canonical(&name))
}

/// A live site, its storefronts and teacher pages included: one label deep, no more.
#[must_use]
pub fn is_production_eno_host(host: Option<&str>) -> bool {
    host_name(host).is_some_and(|name| {
        is_canonical(&name)
            || name
                .strip_suffix(".eno.vn")
                .or_else(|| name.strip_suffix(".eno.forum"))
                .is_some_and(|label| {
                    (1..=63).contains(&label.len())
                        && !label.contains('.')
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                })
    })
}

/// The first cookie called exactly `name`, decoded; as it stands where it does not decode.
#[must_use]
pub fn cookie_from_header(header: Option<&str>, name: &str) -> Option<String> {
    let value = header?.split(';').enumerate().find_map(|(i, pair)| {
        let pair = if i == 0 { pair } else { trim_start(pair) };
        pair.strip_prefix(name)?.strip_prefix('=')
    })?;
    Some(decode_component(value).unwrap_or_else(|| value.to_owned()))
}

/// What the server may do for this request.
#[must_use]
pub fn server_consent(headers: &HeaderMap, now_ms: i64) -> ConsentFlags {
    server_consent_at(headers, now_ms).0
}

/// [`server_consent`] with the time of the answer, in seconds. In eno's own app analytics and advertising are off whatever is stored.
#[must_use]
pub fn server_consent_at(headers: &HeaderMap, now_ms: i64) -> (ConsentFlags, Option<u64>) {
    // Bytes above 0x7F are latin-1 letters and several cookie headers are one list, as Bun hands them to the TypeScript.
    let latin1 = |bytes: &[u8]| bytes.iter().map(|&b| char::from(b)).collect::<String>();
    let cookies: Vec<String> = headers
        .get_all(header::COOKIE)
        .iter()
        .map(|value| latin1(value.as_bytes()))
        .collect();
    let cookies = cookies.join("; ");
    let cookie = |name| cookie_from_header(Some(&cookies), name);
    let answer = resolve_consent(
        cookie(CONSENT_V2_KEY).as_deref(),
        None,
        &[
            cookie(LEGACY_SHARED_KEY).as_deref(),
            cookie(LEGACY_LOCAL_KEY).as_deref(),
        ],
        now_ms.div_euclid(1000),
    );
    let Some(answer) = answer else {
        return (ConsentFlags::default(), None);
    };
    let native = headers
        .get(header::USER_AGENT)
        .is_some_and(|ua| is_native_ua(&latin1(ua.as_bytes())));
    let flags = ConsentFlags {
        p: answer.flags.p,
        a: answer.flags.a && !native,
        d: answer.flags.d && !native,
    };
    (flags, answer.ts)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::http::HeaderValue;
    use serde_json::{Value, json};

    use super::*;
    use crate::city_short::tests::cases;

    fn stored(s: Option<StoredConsent>) -> Value {
        s.map_or(
            Value::Null,
            |s| json!({"p": s.p, "a": s.a, "d": s.d, "ts": s.ts, "cid": s.cid}),
        )
    }

    fn headers(value: &Value) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [("cookie", &value[0]), ("user-agent", &value[1])] {
            if let Some(text) = value.as_str() {
                let bytes: Vec<u8> = text.chars().map(|c| u8::try_from(c).unwrap()).collect();
                let name = axum::http::HeaderName::from_static(name);
                headers.insert(name, HeaderValue::from_bytes(&bytes).unwrap());
            }
        }
        headers
    }

    #[test]
    fn answers_as_typescript() {
        cases("isConsentId", |a| {
            is_consent_id(a[0].as_str().unwrap()).into()
        });
        cases("parseConsentV2", |a| {
            stored(parse_consent_v2(a[0].as_str()))
        });
        cases("serializeConsent", |a| {
            let s = parse_consent_v2(a[0].as_str()).unwrap();
            serialize_consent(&s).into()
        });
        cases("isConsentExpired", |a| {
            let s = parse_consent_v2(a[0].as_str()).unwrap();
            is_consent_expired(&s, a[1].as_i64().unwrap()).into()
        });
        cases("resolveConsent", |a| {
            let legacy: Vec<_> = a[2].as_array().unwrap().iter().map(Value::as_str).collect();
            let now = a[3].as_i64().unwrap();
            resolve_consent(a[0].as_str(), a[1].as_str(), &legacy, now).map_or(Value::Null, |r| {
                let source = match r.source {
                    ConsentSource::V2 => "v2",
                    ConsentSource::Legacy => "legacy",
                };
                json!({"p": r.flags.p, "a": r.flags.a, "d": r.flags.d, "ts": r.ts, "cid": r.cid, "source": source})
            })
        });
        cases("isCanonicalEnoHost", |a| {
            is_canonical_eno_host(a[0].as_str()).into()
        });
        cases("isProductionEnoHost", |a| {
            is_production_eno_host(a[0].as_str()).into()
        });
        cases("cookieFromHeader", |a| {
            cookie_from_header(a[0].as_str(), a[1].as_str().unwrap()).into()
        });
        cases("serverConsentAt", |a| {
            let (f, ts) = server_consent_at(&headers(&a[0]), a[1].as_i64().unwrap());
            json!({"p": f.p, "a": f.a, "d": f.d, "ts": ts})
        });
        cases("serverConsent", |a| {
            let f = server_consent(&headers(&a[0]), a[1].as_i64().unwrap());
            json!({"p": f.p, "a": f.a, "d": f.d})
        });
    }

    #[test]
    fn the_constants_are_typescripts() {
        cases("consentConstants", |_| {
            json!([
                CONSENT_V2_KEY,
                LEGACY_LOCAL_KEY,
                LEGACY_SHARED_KEY,
                CONSENT_VERSION,
                CONSENT_COPY_VERSION,
                CONSENT_MAX_AGE_S
            ])
        });
    }

    /// Bun's `node:http`, which Next reads: cookie headers joined with "; ", of several user agents the first.
    #[test]
    fn repeated_headers_read_as_bun_reads_them() {
        let yes = "eno-consent-v2=v2.111.1789999940.c0ffee00";
        let mut headers = HeaderMap::new();
        for cookie in ["a=1", yes] {
            headers.append("cookie", HeaderValue::from_static(cookie));
        }
        for ua in ["Mozilla/5.0", "EnoNativeApp/1"] {
            headers.append("user-agent", HeaderValue::from_static(ua));
        }
        let all = ConsentFlags {
            p: true,
            a: true,
            d: true,
        };
        assert_eq!(server_consent(&headers, 1_790_000_000_000), all);
    }
}
