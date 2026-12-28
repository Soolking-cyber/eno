//! `src/lib/native-auth.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! All but one constant of that file runs in the browser. Here is also what the routes under `/auth` share: the visit, where it may lead,
//! the cookie of a transaction and the answers.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
};

use axum::{
    extract::Request,
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, HOST, LOCATION, SET_COOKIE},
    },
    response::{IntoResponse, Response},
};
use eno_core::cx::Config;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ClientIp, bare_500};
use eno_session::auth_origin::{
    is_loopback_host, loopback_origin, server_auth_uses_request_origin,
};
use js_compat::{
    date::utc_fields,
    json,
    url::{Query, decode_component, encode_component},
};
use serde_json::Value;
use url::Url;

use crate::{auth_finish::auth_redirect, facebook_connect::read_cookie};

/// Where the callback hands a sign-in back to the app: the app's own scheme.
pub const NATIVE_OAUTH_REDIRECT: &str = "enovn://auth-callback";

/// `NEXT_PUBLIC_APP_URL` is no address. TypeScript throws on it in the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadAppUrl;

/// Where `/auth/callback` and `/auth/confirm` lead, which is not where the other routes do: see [`session_origin`].
#[derive(Clone, Debug)]
pub struct AuthConfig {
    development: bool,
    own_machine: bool,
    app_url: String,
}

impl AuthConfig {
    /// Reads `NODE_ENV`, `LOCAL_AUTH` and `NEXT_PUBLIC_APP_URL`.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let app_url = config.get("NEXT_PUBLIC_APP_URL");
        Self {
            development: config.get("NODE_ENV") == Some("development"),
            own_machine: server_auth_uses_request_origin(config),
            app_url: app_url.unwrap_or("https://eno.vn").to_owned(),
        }
    }

    pub(crate) const fn secure_cookies(&self) -> bool {
        !self.development
    }
}

/// ⛔ The configured address, whatever host the visitor names: the cookies of the session are that host's. Not
/// [`crate::google_oauth::AuthOrigin`], which follows a list of hosts.
pub fn session_origin(
    headers: &HeaderMap,
    url: &Url,
    cfg: &AuthConfig,
) -> Result<String, BadAppUrl> {
    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    if let Some(host) = host.filter(|host| cfg.own_machine && is_loopback_host(Some(host))) {
        return Ok(loopback_origin(host));
    }
    if cfg.development {
        return Ok(url.origin().ascii_serialization());
    }
    let app = Url::parse(&cfg.app_url).map_err(|_| BadAppUrl)?;
    Ok(app.origin().ascii_serialization())
}

/// The texts in the JSON object of a transaction's cookie. Empty when there is none: `null` is JSON too, and a visitor can write anything.
#[must_use]
pub fn read_tx(headers: &HeaderMap, name: &str) -> HashMap<String, String> {
    let value = read_cookie(headers, name).and_then(|raw| decode_component(&raw));
    let value = value.and_then(|text| json::parse(&text).ok());
    let Some(Value::Object(fields)) = value else {
        return HashMap::new();
    };
    let texts = fields.into_iter().filter_map(|(name, value)| match value {
        Value::String(text) => Some((name, text)),
        _ => None,
    });
    texts.collect()
}

/// A request to one of the routes, without its body.
pub(crate) struct Visit {
    pub(crate) headers: HeaderMap,
    pub(crate) query: Query,
    /// `request.url`: only a server on a developer's machine leads there.
    pub(crate) url: String,
    pub(crate) address: IpAddr,
}

impl Visit {
    pub(crate) fn new(request: &Request) -> Self {
        let host = request.headers().get(HOST);
        let host = host.and_then(|host| host.to_str().ok());
        let visitor = request.extensions().get::<ClientIp>();
        Self {
            headers: request.headers().clone(),
            query: Query::parse(request.uri().query().unwrap_or_default()),
            url: format!("http://{}{}", host.unwrap_or("localhost"), request.uri()),
            address: visitor
                .and_then(|ClientIp(ip)| ip.parse().ok())
                .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
        }
    }

    /// The first value of that name. An empty one counts as none.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.query.get(name).filter(|value| !value.is_empty())
    }

    /// [`session_origin`]
    pub(crate) fn origin(&self, cfg: &AuthConfig) -> Result<String, BadAppUrl> {
        let url = Url::parse(&self.url).map_err(|_| BadAppUrl)?;
        session_origin(&self.headers, &url, cfg)
    }
}

/// ⛔ A visitor who leaves must not stop a route between the exchange of a code and what has to follow it.
pub(crate) async fn to_its_end(
    db: &Db,
    work: impl Future<Output = Response> + Send + 'static,
) -> Response {
    let work = async move { Ok::<_, DbError>(work.await) };
    db.run_to_end(work).await.unwrap_or_else(|_| bare_500())
}

/// `authRedirect(to)`, and the bare 500 of a throw where `to` is no address.
pub(crate) fn redirect(to: &str) -> Response {
    auth_redirect(to).unwrap_or_else(|_| bare_500())
}

/// Into the app. By hand, because a redirect to a scheme of its own is no `NextResponse.redirect`.
pub(crate) fn into_app(to: &str) -> Response {
    let Ok(to) = HeaderValue::from_str(to) else {
        return bare_500();
    };
    let never_kept = HeaderValue::from_static("private, no-store, max-age=0");
    let headers = [(LOCATION, to), (CACHE_CONTROL, never_kept)];
    (StatusCode::FOUND, headers).into_response()
}

/// `Set-Cookie` as Next writes it. `more`: the attributes after `Max-Age`, each with its `; ` in front.
pub(crate) fn cookie_line(
    name: &str,
    value: &str,
    max_age: i64,
    more: &str,
) -> Option<HeaderValue> {
    let expires = if max_age == 0 {
        String::new()
    } else {
        format!(
            "; Expires={}",
            http_date(DbTime::now().millis() + max_age * 1000)
        )
    };
    let value = encode_component(value);
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/{expires}; Max-Age={max_age}{more}"
    ))
    .ok()
}

/// `toUTCString()`
pub(crate) fn http_date(ms: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    #[allow(clippy::cast_precision_loss)] // a time in milliseconds is far below 2^53
    let Some(at) = utc_fields(ms as f64) else {
        return String::new();
    };
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        DAYS[usize::from(at.weekday) % 7],
        at.day,
        MONTHS[usize::from(at.month) % 12],
        at.year,
        at.hour,
        at.minute,
        at.second
    )
}

/// The httpOnly cookie of a sign-in under way. ⚠️ Lax: the visitor comes back from another site.
pub(crate) fn keep_cookie(
    answer: &mut Response,
    name: &str,
    value: &str,
    max_age: i64,
    secure: bool,
) {
    let secure = if secure { "; Secure" } else { "" };
    let more = format!("{secure}; HttpOnly; SameSite=lax");
    if let Some(line) = cookie_line(name, value, max_age, &more) {
        answer.headers_mut().append(SET_COOKIE, line);
    }
}

pub(crate) fn clear_cookie(answer: &mut Response, name: &str) {
    if let Some(line) = cookie_line(name, "", 0, "") {
        answer.headers_mut().append(SET_COOKIE, line);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_as_in_a_cookie() {
        for (ms, expected) in [
            (0, "Thu, 01 Jan 1970 00:00:00 GMT"),
            (951_782_400_000, "Tue, 29 Feb 2000 00:00:00 GMT"),
            (1_798_761_599_999, "Thu, 31 Dec 2026 23:59:59 GMT"),
        ] {
            assert_eq!(http_date(ms), expected);
        }
    }

    #[test]
    fn a_transaction_is_an_object_with_texts() {
        for (cookie, expected) in [
            ("a=1; t=%7B%22s%22%3A%22S%22%2C%22n%22%3A5%7D", Some("S")),
            ("t=%7B%22s%22%3A%22S%22%7D; t=x", Some("S")),
            ("t=x; t=%7B%22s%22%3A%22S%22%7D", None),
            ("t=null", None),
            ("t=%5B%22s%22%5D", None),
            ("t=%7Bnot-json", None),
            ("t=%", None),
            ("t=", None),
            ("tt=%7B%22s%22%3A%22S%22%7D", None),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("cookie", cookie.parse().unwrap());
            let tx = read_tx(&headers, "t");
            assert_eq!(tx.get("s").map(String::as_str), expected, "{cookie}");
            assert!(!tx.contains_key("n"));
        }
        assert!(read_tx(&HeaderMap::new(), "t").is_empty());
    }

    #[test]
    fn the_origin_is_never_the_visitors() {
        let origin = |settings: &[(&str, &str)], host: &str| {
            let settings = settings.iter().map(|&(k, v)| (k.to_owned(), v.to_owned()));
            let mut headers = HeaderMap::new();
            headers.insert(HOST, host.parse().unwrap());
            let url = Url::parse("http://request.test:8/x").unwrap();
            session_origin(&headers, &url, &AuthConfig::new(&Config::new(settings)))
        };
        let ok = |origin: &str| Ok(origin.to_owned());
        let app = ("NEXT_PUBLIC_APP_URL", "https://shop.example:444/x?y");
        let local = ("LOCAL_AUTH", "1");
        let development = ("NODE_ENV", "development");
        assert_eq!(origin(&[], "evil.example"), ok("https://eno.vn"));
        assert_eq!(origin(&[], "localhost:3000"), ok("https://eno.vn"));
        assert_eq!(origin(&[app], "www.eno.vn"), ok("https://shop.example:444"));
        assert_eq!(
            origin(&[app, local], "127.0.0.1:3"),
            ok("http://127.0.0.1:3")
        );
        assert_eq!(origin(&[app, local], "a.b"), ok("https://shop.example:444"));
        assert_eq!(origin(&[development], "a.b"), ok("http://request.test:8"));
        let quoted = ("NEXT_PUBLIC_APP_URL", "\"https://eno.vn\"");
        assert_eq!(origin(&[quoted], "eno.vn"), Err(BadAppUrl));
    }
}
