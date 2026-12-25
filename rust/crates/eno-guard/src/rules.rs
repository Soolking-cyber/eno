//! The patterns of `next.config.ts` and of the proxy's matcher, as the export compiled them.

use axum::http::HeaderMap;
use regress::Regex;

use crate::contract::{Has, Matched, Matcher, Pattern};

pub(crate) fn regex(source: &str, flags: &str) -> Result<Regex, String> {
    Regex::with_flags(source, flags).map_err(|error| format!("pattern {source}: {error}"))
}

pub(crate) fn pattern(p: &Pattern) -> Result<Regex, String> {
    regex(&p.source, &p.flags)
}

/// A header as `Headers.get` gives it: repeated ones joined, so that two `Origin`s match nothing.
pub(crate) fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let text = |bytes: &[u8]| bytes.iter().map(|&b| char::from(b)).collect::<String>();
    let mut joined = text(values.next()?.as_bytes());
    for value in values {
        joined.push_str(", ");
        joined.push_str(&text(value.as_bytes()));
    }
    Some(joined)
}

pub(crate) struct Asked<'a> {
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub host: Option<&'a str>,
    pub headers: &'a HeaderMap,
}

enum Condition {
    Host(Regex),
    Header(String, Regex),
    Query(String),
}

impl Condition {
    fn new(has: Has) -> Result<Self, String> {
        let whole = |value: &str| regex(&format!("^{value}$"), "");
        Ok(match has {
            Has::Host { value } => Self::Host(whole(&value)?),
            Has::Header { key, value } => Self::Header(key, whole(&value)?),
            Has::Query { key } => Self::Query(key),
        })
    }

    fn holds(&self, asked: &Asked<'_>) -> bool {
        match self {
            Self::Host(regex) => {
                let host = asked.host.unwrap_or_default().to_ascii_lowercase();
                let name = host.split(':').next().unwrap_or_default();
                !name.is_empty() && regex.find(name).is_some()
            }
            Self::Header(key, regex) => header(asked.headers, key)
                .is_some_and(|v| !v.is_empty() && regex.find(&v).is_some()),
            Self::Query(key) => form_urlencoded::parse(asked.query.unwrap_or_default().as_bytes())
                .any(|(name, value)| name == *key && !value.is_empty()),
        }
    }
}

enum PathPattern {
    /// A source without parameters is a plain path, compared as Next does: without regard to case.
    Plain(String),
    Regex(Regex, Vec<String>),
}

pub(crate) struct Rule {
    path: PathPattern,
    has: Vec<Condition>,
    missing: Vec<Condition>,
}

/// The parameters a path gave, by name.
type Params = Vec<(String, String)>;

impl Rule {
    /// None for a rule over a list of pages.
    pub fn new(rule: Matched) -> Result<Option<Self>, String> {
        let Some(source) = rule.regex else {
            return Ok(None);
        };
        let conditions = |list: Vec<Has>| -> Result<Vec<_>, String> {
            list.into_iter().map(Condition::new).collect()
        };
        Ok(Some(Self {
            path: if rule.params.is_empty() {
                PathPattern::Plain(rule.source)
            } else {
                PathPattern::Regex(regex(&source, "i")?, rule.params)
            },
            has: conditions(rule.has)?,
            missing: conditions(rule.missing)?,
        }))
    }

    pub fn matches(&self, asked: &Asked<'_>) -> Option<Params> {
        let params = match &self.path {
            PathPattern::Plain(path) => path.eq_ignore_ascii_case(asked.path).then(Vec::new)?,
            PathPattern::Regex(regex, names) => {
                let found = regex.find(asked.path)?;
                let value = |i: usize| found.group(i + 1).map_or("", |range| &asked.path[range]);
                names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (name.clone(), value(i).to_owned()))
                    .collect()
            }
        };
        (self.has.iter().all(|c| c.holds(asked)) && !self.missing.iter().any(|c| c.holds(asked)))
            .then_some(params)
    }
}

/// `https://eno.vn/:path*` with the parameters put in. An empty one takes its slash with it, as in path-to-regexp. In one pass:
/// a path that itself holds `:path` is only text.
pub(crate) fn fill(destination: &str, params: &Params) -> String {
    let mut out = String::new();
    let mut rest = destination;
    while let Some((before, after)) = rest.split_once(':') {
        out.push_str(before);
        let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        let (name, tail) = after.split_at(end.unwrap_or(after.len()));
        rest = match params.iter().find(|(known, _)| known == name) {
            Some((_, value)) => {
                if value.is_empty() && out.ends_with('/') {
                    out.pop();
                }
                out.push_str(value);
                tail.strip_prefix('*').unwrap_or(tail)
            }
            None => {
                out.push(':');
                after
            }
        };
    }
    out + rest
}

pub(crate) struct ProxyMatcher(Vec<(Regex, Vec<Condition>)>);

impl ProxyMatcher {
    pub fn new(matchers: Vec<Matcher>) -> Result<Self, String> {
        let one = |m: Matcher| {
            let has: Result<_, String> = m.has.into_iter().map(Condition::new).collect();
            Ok((regex(&m.regex, "")?, has?))
        };
        matchers
            .into_iter()
            .map(one)
            .collect::<Result<_, String>>()
            .map(Self)
    }

    /// Does this request pass through `proxy()` at all?
    pub fn reaches(&self, asked: &Asked<'_>) -> bool {
        self.0.iter().any(|(regex, has)| {
            has.iter().all(|c| c.holds(asked)) && regex.find(asked.path).is_some()
        })
    }
}
