//! One request in, one decision out, in the order Next takes them: `next.config.ts` redirects, `proxy()`, rewrites.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regress::Regex;
use url::Url;

use crate::{
    Secret,
    contract::{self, AppCors, EdgePin, LinkJunk, PathRule, RouteRule, WriteOrigin},
    host::{Hosts, Underscore},
    ip::{ClientIp, forwarded},
    rules::{Asked, ProxyMatcher, Rule, fill, header, pattern},
};

/// The routes outside `/api` that are rewritten to and that this service has: `/auth.md`, `/pricing.md`, `/agents.md`, `/index.md` and
/// the llms.txt family. The Markdown spellings of `/`, `/privacy` and `/terms` are not here: their address is a page's too.
const DOCUMENTS: [&str; 7] = [
    "/md/agents",
    "/md/auth",
    "/md/index",
    "/md/llms-full",
    "/md/llms-guides",
    "/md/llms-teach",
    "/md/pricing",
];
/// The destination of the rewrite of `src/lib/indexnow-key.ts`, as `rust/contract/http.json` has it.
const INDEXNOW_KEY_FILE: &str = "/api/indexnow-key?k=:key";

/// What differs between servers. Both values must be the ones the Next container has.
#[derive(Debug, Default)]
pub struct Settings {
    /// `EDGE_SECRET`. Without it every caller counts as having come through Cloudflare.
    pub edge_secret: Option<Secret>,
    /// `NEXT_PUBLIC_APP_REVIEW_GATES`, as written there.
    pub app_review_gates: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Next answers these itself, before any header rule: they carry no security headers.
    NextConfig,
    Proxy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub by: By,
    pub status: StatusCode,
    /// `location` included.
    pub headers: HeaderMap,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Go on to the route at `target`: the path as a browser would send it, after the rewrites, with its query.
    Allow {
        target: String,
        headers: HeaderMap,
    },
    Answer(Answer),
    /// A page, or a file made for one. Only Next can answer it.
    NotHere,
}

struct Redirect {
    rule: Rule,
    destination: String,
    status: StatusCode,
}

struct Rewrite {
    rule: Rule,
    destination: String,
}

struct SecurityHeaders {
    rule: Rule,
    headers: Vec<(HeaderName, HeaderValue)>,
}

struct Cors {
    origins: HashSet<String>,
    preflight: StatusCode,
    headers: Vec<(HeaderName, HeaderValue)>,
}

struct IosGates {
    pass: HashSet<String>,
    /// The paths of the gates that are on.
    refused: Vec<String>,
    status: StatusCode,
    body: String,
}

pub struct Guard {
    edge_secret: Option<Secret>,
    edge: EdgePin,
    off_edge: ClientIp,
    writes: WriteOrigin,
    cors: Cors,
    ios: IosGates,
    hosts: Hosts,
    site_files: Regex,
    junk: LinkJunk,
    matcher: ProxyMatcher,
    redirects: Vec<Redirect>,
    rewrites: Vec<Rewrite>,
    markdown: Vec<Rewrite>,
    security: Vec<SecurityHeaders>,
}

impl Guard {
    /// Fails if an exported file does not say what this code expects of it. The server must not start then.
    pub fn new(settings: Settings) -> Result<Self, String> {
        let guard = contract::guard()?;
        let http = contract::http()?;
        let cors = Cors::new(guard.app_cors)?;
        let mut before = rewrites(http.rewrites.before_files)?;
        before.extend(rewrites(http.rewrites.after_files)?);
        Ok(Self {
            edge_secret: settings.edge_secret,
            edge: guard.edge_pin,
            off_edge: ClientIp(guard.client_ip.off_edge_key.into()),
            writes: guard.write_origin,
            cors,
            ios: IosGates::new(guard.ios_gates, &settings.app_review_gates)?,
            hosts: Hosts::new(guard.hosts, contract::reserved_handles()?)?,
            site_files: pattern(&guard.site_files)?,
            junk: guard.link_junk,
            matcher: ProxyMatcher::new(guard.proxy_matcher_regexes)?,
            redirects: redirects(http.redirects)?,
            rewrites: before,
            markdown: rewrites(http.rewrites.fallback)?,
            security: security(http.headers)?,
        })
    }

    #[must_use]
    pub fn decide(&self, method: &Method, path_and_query: &str, headers: &HeaderMap) -> Decision {
        if let Some(clean) = without_repeated_slashes(path_and_query) {
            return config_redirect(StatusCode::PERMANENT_REDIRECT, &clean);
        }
        let Some(url) = parse(path_and_query) else {
            return Decision::NotHere;
        };
        let host = header(headers, "host").filter(|host| !host.is_empty());
        let asked = Asked {
            path: url.path(),
            query: url.query(),
            host: host.as_deref(),
            headers,
        };
        let search = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        let again = regrouped(asked.query, Spelling::Node);
        if let Some(path) = asked.path.strip_suffix('/').filter(|path| !path.is_empty()) {
            return config_redirect(StatusCode::PERMANENT_REDIRECT, &format!("{path}{again}"));
        }
        for redirect in &self.redirects {
            if let Some(params) = redirect.rule.matches(&asked) {
                let to = fill(&redirect.destination, &params);
                return config_redirect(redirect.status, &format!("{to}{again}"));
            }
        }
        let mut extra = HeaderMap::new();
        if self.matcher.reaches(&asked) {
            match self.proxy(method, &asked) {
                Decision::Allow { headers, .. } => extra = headers,
                decided => return decided,
            }
        }
        for rewrite in &self.rewrites {
            if let Some(params) = rewrite.rule.matches(&asked) {
                // A document Rust may serve is rewritten to one fixed address, under `/api` or one of [`DOCUMENTS`]. The rest
                // lead to pages and their Markdown, or build a new query, which is Next's work.
                let to = &rewrite.destination;
                // The IndexNow key file, `/<key>.txt`: the one rewrite with a query of its own that Rust answers. The key is
                // letters, digits and `-`, and takes the place of the visitor's query, which its route never reads.
                if to == INDEXNOW_KEY_FILE {
                    return Decision::Allow {
                        target: fill(to, &params),
                        headers: extra,
                    };
                }
                return if (to.starts_with("/api/") || DOCUMENTS.contains(&to.as_str()))
                    && !to.contains([':', '?'])
                {
                    Decision::Allow {
                        target: format!("{to}{search}"),
                        headers: extra,
                    }
                } else {
                    Decision::NotHere
                };
            }
        }
        Decision::Allow {
            target: format!("{}{search}", asked.path),
            headers: extra,
        }
    }

    /// `proxy()`. The target of its `Allow` is not used: the rewrites come after it.
    fn proxy(&self, method: &Method, asked: &Asked<'_>) -> Decision {
        let origin = header(asked.headers, "origin").filter(|origin| !origin.is_empty());
        let mut cors = HeaderMap::new();
        if let Some(origin) = &origin {
            self.cors.add(origin, &mut cors);
        }
        let forbidden = |cors: HeaderMap| answer(StatusCode::FORBIDDEN, cors, "Forbidden");
        let allow = |headers: HeaderMap| Decision::Allow {
            target: String::new(),
            headers,
        };

        if origin
            .as_deref()
            .is_some_and(|origin| self.refused_origin(method, asked, origin))
        {
            return forbidden(cors);
        }
        if self.ios.refuses(method, asked) {
            set(&mut cors, header::CONTENT_TYPE, crate::JSON_CONTENT_TYPE);
            return answer(self.ios.status, cors, &self.ios.body);
        }

        let api = asked.path == self.edge.path_prefix
            || asked
                .path
                .strip_prefix(&self.edge.path_prefix)
                .is_some_and(|rest| rest.starts_with('/'));
        let read = method == Method::GET || method == Method::HEAD;
        let search = regrouped(asked.query, Spelling::Form);
        if read
            && !api
            && let Some(clean) = self.without_junk(asked.path)
        {
            return redirect(
                StatusCode::MOVED_PERMANENTLY,
                &format!("{clean}{search}"),
                "private, max-age=86400",
                cors,
            );
        }
        let underscore = self.hosts.underscore(asked.host);
        if underscore.is_none() && self.site_files.find(asked.path).is_some() {
            if read && (self.hosts.is_shop(asked.host) || self.hosts.is_ucp(asked.host)) {
                let to = format!("{}{}{search}", self.hosts.apex(), asked.path);
                return redirect(
                    StatusCode::MOVED_PERMANENTLY,
                    &to,
                    "private, no-store",
                    HeaderMap::new(),
                );
            }
            return allow(HeaderMap::new());
        }
        match underscore {
            Some(Underscore::Shop(label)) => {
                let to = format!("{}{}{search}", self.hosts.shop_origin(&label), asked.path);
                return redirect(StatusCode::PERMANENT_REDIRECT, &to, "", cors);
            }
            Some(Underscore::Nothing) if api => {
                set(
                    &mut cors,
                    HeaderName::from_static("x-robots-tag"),
                    "noindex",
                );
                return answer(StatusCode::NOT_FOUND, cors, "Not Found");
            }
            _ => {}
        }
        if !api {
            return Decision::NotHere;
        }
        if method == Method::OPTIONS
            && origin.is_some_and(|origin| self.cors.origins.contains(&origin))
        {
            return answer(self.cors.preflight, cors, "");
        }
        if self.edge_exempt(asked.path) || self.through_edge(asked.headers) {
            allow(cors)
        } else {
            forbidden(cors)
        }
    }

    /// A write from a page that is not the site's own. Without an `Origin` the caller is no browser and brings its own proof.
    fn refused_origin(&self, method: &Method, asked: &Asked<'_>, origin: &str) -> bool {
        let is = |list: &[String], value: &str| list.iter().any(|x| x == value);
        let post = method == Method::POST;
        is(&self.writes.methods, method.as_str())
            && !self.cors.origins.contains(origin)
            && !(post && is(&self.writes.any_origin_post, asked.path))
            && !self.is_loopback(asked.host, origin)
            && !(post
                && is(&self.writes.own_subdomain_post, asked.path)
                && self.own_page(asked.host, origin))
            && !is(&self.writes.browser_origins, origin)
    }

    /// A developer's browser writing to a server on the same machine. Both sides must be loopback names.
    fn is_loopback(&self, host: Option<&str>, origin: &str) -> bool {
        let local = |url: &str| {
            Url::parse(url).is_ok_and(|url| {
                url.host_str()
                    .is_some_and(|name| self.writes.loopback_hosts.iter().any(|l| l == name))
            })
        };
        local(origin) && host.is_some_and(|host| local(&format!("http://{host}")))
    }

    /// A page on a shop's, the teacher or the UCP host, posting to that same host.
    fn own_page(&self, host: Option<&str>, origin: &str) -> bool {
        let known =
            self.hosts.is_teacher(host) || self.hosts.is_ucp(host) || self.hosts.is_shop(host);
        let host = host.unwrap_or_default().to_ascii_lowercase();
        let name = host.strip_suffix(":443").unwrap_or(&host);
        known && origin.strip_prefix("https://") == Some(name)
    }

    fn edge_exempt(&self, path: &str) -> bool {
        self.edge.exempt.iter().any(|rule| match rule {
            PathRule::Exact(exact) => path == exact,
            PathRule::Prefix(prefix) => path.starts_with(prefix),
        })
    }

    fn through_edge(&self, headers: &HeaderMap) -> bool {
        let Some(secret) = &self.edge_secret else {
            return true;
        };
        let mut sent = headers.get_all(&self.edge.header).iter();
        matches!((sent.next(), sent.next()), (Some(value), None) if secret.is(value.as_bytes()))
    }

    pub(crate) fn edge_header(&self) -> &str {
        &self.edge.header
    }

    #[must_use]
    pub fn client_ip(&self, headers: &HeaderMap) -> ClientIp {
        if self.through_edge(headers) {
            ClientIp(Arc::from(forwarded(headers)))
        } else {
            self.off_edge.clone()
        }
    }

    /// Next's Markdown "not found", for a caller that asks for Markdown at an address nothing answers. A group that moves a
    /// whole prefix must ask this before it answers 404 itself.
    #[must_use]
    pub fn markdown_not_found(&self, path_and_query: &str, headers: &HeaderMap) -> Option<&str> {
        let url = parse(path_and_query)?;
        let host = header(headers, "host");
        let asked = Asked {
            path: url.path(),
            query: url.query(),
            host: host.as_deref(),
            headers,
        };
        let rewrite = self
            .markdown
            .iter()
            .find(|r| r.rule.matches(&asked).is_some())?;
        Some(&rewrite.destination)
    }

    /// The headers `next.config.ts` puts on a path. When two rules set one header, the last wins.
    #[must_use]
    pub fn security_headers(&self, path_and_query: &str, headers: &HeaderMap) -> HeaderMap {
        let mut out = HeaderMap::new();
        let Some(url) = parse(path_and_query) else {
            return out;
        };
        let host = header(headers, "host");
        let asked = Asked {
            path: url.path(),
            query: url.query(),
            host: host.as_deref(),
            headers,
        };
        for rule in self
            .security
            .iter()
            .filter(|r| r.rule.matches(&asked).is_some())
        {
            for (name, value) in &rule.headers {
                out.insert(name, value.clone());
            }
        }
        out
    }

    /// The path without the punctuation a chat app took into a link, or None if it has none (`src/lib/link-junk.ts`).
    fn without_junk(&self, path: &str) -> Option<String> {
        let mut rest = path;
        loop {
            let raw = rest.strip_suffix(self.junk.raw.as_slice());
            let shorter = raw.or_else(|| {
                self.junk.encoded.iter().find_map(|mark| {
                    let at = rest.len().checked_sub(mark.len())?;
                    let tail = rest.get(at..)?;
                    tail.eq_ignore_ascii_case(mark).then(|| &rest[..at])
                })
            });
            match shorter {
                Some(shorter) => rest = shorter,
                None => break,
            }
        }
        (rest.len() < path.len()).then(|| {
            format!(
                "/{}",
                rest.trim_end_matches('/').trim_start_matches(['/', '\\'])
            )
        })
    }
}

impl Cors {
    fn new(rule: AppCors) -> Result<Self, String> {
        Ok(Self {
            origins: rule.origins.into_iter().collect(),
            preflight: status(rule.preflight_status)?,
            headers: rule
                .headers
                .iter()
                .map(|(k, v)| pair(k, v))
                .collect::<Result<_, _>>()?,
        })
    }

    fn add(&self, origin: &str, headers: &mut HeaderMap) {
        if self.origins.contains(origin) {
            set(headers, header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
            headers.extend(self.headers.iter().cloned());
        }
    }
}

impl IosGates {
    fn new(rule: contract::IosGates, gates: &str) -> Result<Self, String> {
        let on: HashSet<String> = gates
            .split(',')
            .map(|gate| gate.trim().to_lowercase())
            .filter(|gate| !gate.is_empty())
            .collect();
        // The Next build refuses these too: a typo would open the gate it was meant to close.
        if let Some(unknown) = on.iter().find(|gate| !rule.known.contains(gate)) {
            return Err(format!(
                "NEXT_PUBLIC_APP_REVIEW_GATES names no such gate: {unknown}"
            ));
        }
        Ok(Self {
            pass: rule.pass_methods.into_iter().collect(),
            refused: rule
                .refuses
                .into_iter()
                .filter(|(gate, _)| on.contains(gate))
                .flat_map(|(_, paths)| paths)
                .collect(),
            status: status(rule.refusal.status)?,
            body: rule.refusal.body.to_string(),
        })
    }

    fn refuses(&self, method: &Method, asked: &Asked<'_>) -> bool {
        let under = |path: &String| {
            asked
                .path
                .strip_prefix(path.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if self.pass.contains(method.as_str()) || !self.refused.iter().any(under) {
            return false;
        }
        let agent = header(asked.headers, "user-agent").unwrap_or_default();
        agent.contains("EnoNativeApp/") && !agent.to_ascii_lowercase().contains("android")
    }
}

fn redirects(rules: Vec<RouteRule>) -> Result<Vec<Redirect>, String> {
    let mut out = Vec::new();
    for rule in rules {
        let status = if rule.permanent {
            StatusCode::PERMANENT_REDIRECT
        } else {
            StatusCode::TEMPORARY_REDIRECT
        };
        if let Some(matched) = Rule::new(rule.matched)? {
            out.push(Redirect {
                rule: matched,
                destination: rule.destination,
                status,
            });
        }
    }
    Ok(out)
}

fn rewrites(rules: Vec<RouteRule>) -> Result<Vec<Rewrite>, String> {
    let mut out = Vec::new();
    for rule in rules {
        if let Some(matched) = Rule::new(rule.matched)? {
            out.push(Rewrite {
                rule: matched,
                destination: rule.destination,
            });
        }
    }
    Ok(out)
}

fn security(rules: Vec<contract::HeaderRule>) -> Result<Vec<SecurityHeaders>, String> {
    let mut out = Vec::new();
    for rule in rules {
        let headers = rule
            .headers
            .iter()
            .map(|h| pair(&h.key, &h.value))
            .collect::<Result<_, _>>()?;
        if let Some(rule) = Rule::new(rule.matched)? {
            out.push(SecurityHeaders { rule, headers });
        }
    }
    Ok(out)
}

fn pair(name: &str, value: &str) -> Result<(HeaderName, HeaderValue), String> {
    let bad = |error: &dyn std::fmt::Display| format!("header {name}: {error}");
    Ok((
        HeaderName::try_from(name).map_err(|e| bad(&e))?,
        HeaderValue::try_from(value).map_err(|e| bad(&e))?,
    ))
}

fn status(code: u16) -> Result<StatusCode, String> {
    StatusCode::from_u16(code).map_err(|error| format!("{code}: {error}"))
}

fn set(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    // What a request brought in cannot fail here: it was a header value or a parsed address before.
    if let Ok(value) = HeaderValue::try_from(value) {
        headers.insert(name, value);
    }
}

fn answer(status: StatusCode, headers: HeaderMap, body: &str) -> Decision {
    Decision::Answer(Answer {
        by: By::Proxy,
        status,
        headers,
        body: body.to_owned(),
    })
}

fn redirect(status: StatusCode, to: &str, cache: &str, mut headers: HeaderMap) -> Decision {
    set(&mut headers, header::LOCATION, to);
    if !cache.is_empty() {
        set(&mut headers, header::CACHE_CONTROL, cache);
    }
    answer(status, headers, "")
}

fn config_redirect(status: StatusCode, to: &str) -> Decision {
    let mut headers = HeaderMap::new();
    set(&mut headers, header::LOCATION, to);
    Decision::Answer(Answer {
        by: By::NextConfig,
        status,
        headers,
        body: String::new(),
    })
}

/// The address as a browser would normalise it: `%2e%2e` resolved, unsafe characters encoded. The host is not looked at.
fn parse(path_and_query: &str) -> Option<Url> {
    path_and_query
        .starts_with('/')
        .then(|| Url::parse(&format!("http://eno{path_and_query}")).ok())?
}

fn without_repeated_slashes(path_and_query: &str) -> Option<String> {
    let (path, query) = match path_and_query.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path_and_query, None),
    };
    if !path.contains("//") && !path.contains('\\') {
        return None;
    }
    let mut out = String::with_capacity(path_and_query.len());
    for c in path.chars().map(|c| if c == '\\' { '/' } else { c }) {
        if c != '/' || !out.ends_with('/') {
            out.push(c);
        }
    }
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        out.push('?');
        out.push_str(query);
    }
    Some(out)
}

/// Next parses the query into an object before it redirects and before it calls the proxy, and then writes it again: a repeated name
/// is grouped, and names that are whole numbers come first. The two places write it differently.
#[derive(Clone, Copy)]
enum Spelling {
    /// `node:querystring`, for the redirects of `next.config.ts`: a space is `%20`.
    Node,
    /// `URLSearchParams`, for the proxy: a space is `+`.
    Form,
}

/// What `querystring.stringify` leaves as it is, besides letters and digits.
const NODE_ESCAPES: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn regrouped(query: Option<&str>, spelling: Spelling) -> String {
    let decode = |part: &str| {
        percent_decode_str(&part.replace('+', " "))
            .decode_utf8_lossy()
            .into_owned()
    };
    let encode = |part: &str| match spelling {
        Spelling::Node => utf8_percent_encode(part, NODE_ESCAPES).to_string(),
        Spelling::Form => form_urlencoded::byte_serialize(part.as_bytes()).collect(),
    };
    let mut names: Vec<(String, Vec<String>)> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    // querystring reads 1,000 pairs and drops the rest.
    let pairs = query.unwrap_or_default().split('&');
    for pair in pairs.filter(|pair| !pair.is_empty()).take(1000) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = decode(name);
        let at = *known.entry(name.clone()).or_insert(names.len());
        if at == names.len() {
            names.push((name, Vec::new()));
        }
        names[at].1.push(decode(value));
    }
    let index = |name: &str| {
        let number = name.parse::<u32>().ok()?;
        (number < u32::MAX && number.to_string() == name).then_some(number)
    };
    names.sort_by_key(|(name, _)| index(name).map_or((1, 0), |n| (0, n)));
    let mut out = String::new();
    for (name, values) in &names {
        for value in values {
            out.push(if out.is_empty() { '?' } else { '&' });
            out.push_str(&encode(name));
            out.push('=');
            out.push_str(&encode(value));
        }
    }
    out
}
