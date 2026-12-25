//! The exported files, compiled in. `scripts/contract/export.ts` writes them.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, de::DeserializeOwned};

macro_rules! contract {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contract/",
            $file
        ))
    };
}

pub(crate) fn guard() -> Result<GuardFile, String> {
    parse("guard.json", contract!("guard.json"))
}
pub(crate) fn http() -> Result<HttpFile, String> {
    parse("http.json", contract!("http.json"))
}
pub(crate) fn reserved_handles() -> Result<HashSet<String>, String> {
    parse::<ContentFile>("content-lists.json", contract!("content-lists.json"))
        .map(|file| file.reserved_handles)
}

fn parse<T: DeserializeOwned>(name: &str, text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| format!("rust/contract/{name}: {error}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GuardFile {
    pub write_origin: WriteOrigin,
    pub app_cors: AppCors,
    pub edge_pin: EdgePin,
    pub client_ip: ClientIpRule,
    pub ios_gates: IosGates,
    pub hosts: HostRules,
    pub site_files: Pattern,
    pub link_junk: LinkJunk,
    pub proxy_matcher_regexes: Vec<Matcher>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WriteOrigin {
    pub methods: Vec<String>,
    pub browser_origins: Vec<String>,
    pub loopback_hosts: Vec<String>,
    pub any_origin_post: Vec<String>,
    pub own_subdomain_post: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppCors {
    pub origins: Vec<String>,
    pub preflight_status: u16,
    pub headers: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EdgePin {
    pub header: String,
    pub path_prefix: String,
    pub exempt: Vec<PathRule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "match", content = "path")]
pub(crate) enum PathRule {
    Exact(String),
    Prefix(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClientIpRule {
    pub off_edge_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IosGates {
    pub known: Vec<String>,
    pub pass_methods: Vec<String>,
    pub refuses: HashMap<String, Vec<String>>,
    pub refusal: Refusal,
}

#[derive(Deserialize)]
pub(crate) struct Refusal {
    pub status: u16,
    pub body: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostRules {
    pub base: String,
    pub named: NamedHosts,
    pub infrastructure_labels: HashSet<String>,
    pub handle_pattern: Pattern,
}

#[derive(Deserialize)]
pub(crate) struct NamedHosts {
    pub ucp: String,
    pub teacher: String,
}

#[derive(Deserialize)]
pub(crate) struct Pattern {
    pub source: String,
    pub flags: String,
}

#[derive(Deserialize)]
pub(crate) struct LinkJunk {
    pub raw: Vec<char>,
    pub encoded: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Matcher {
    pub regex: String,
    #[serde(default)]
    pub has: Vec<Has>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub(crate) enum Has {
    Host { value: String },
    Header { key: String, value: String },
    Query { key: String },
}

#[derive(Deserialize)]
pub(crate) struct HttpFile {
    pub headers: Vec<HeaderRule>,
    pub redirects: Vec<RouteRule>,
    pub rewrites: Rewrites,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Rewrites {
    pub before_files: Vec<RouteRule>,
    pub after_files: Vec<RouteRule>,
    pub fallback: Vec<RouteRule>,
}

/// `regex` is absent on a rule over a list of pages: those are Next's own.
#[derive(Deserialize)]
pub(crate) struct Matched {
    pub source: String,
    pub regex: Option<String>,
    #[serde(default)]
    pub params: Vec<String>,
    #[serde(default)]
    pub has: Vec<Has>,
    #[serde(default)]
    pub missing: Vec<Has>,
}

#[derive(Deserialize)]
pub(crate) struct HeaderRule {
    #[serde(flatten)]
    pub matched: Matched,
    pub headers: Vec<Header>,
}

#[derive(Deserialize)]
pub(crate) struct Header {
    pub key: String,
    pub value: String,
}

#[derive(Deserialize)]
pub(crate) struct RouteRule {
    #[serde(flatten)]
    pub matched: Matched,
    pub destination: String,
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContentFile {
    reserved_handles: HashSet<String>,
}
