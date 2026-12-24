//! The twin of `src/lib/storefront-host.ts`: what a host name under eno.vn stands for.

use std::collections::HashSet;

use regress::Regex;

use crate::{contract::HostRules, rules::pattern};

pub(crate) struct Hosts {
    base: String,
    ucp: String,
    teacher: String,
    infrastructure: HashSet<String>,
    reserved: HashSet<String>,
    handle: Regex,
}

/// A host with an underscore is never the site. A shop's is its name without them; any other is nothing.
pub(crate) enum Underscore {
    Shop(String),
    Nothing,
}

impl Hosts {
    pub fn new(rules: HostRules, reserved: HashSet<String>) -> Result<Self, String> {
        Ok(Self {
            ucp: format!("{}.{}", rules.named.ucp, rules.base),
            teacher: format!("{}.{}", rules.named.teacher, rules.base),
            base: rules.base,
            infrastructure: rules.infrastructure_labels,
            handle: pattern(&rules.handle_pattern)?,
            reserved,
        })
    }

    pub fn is_ucp(&self, host: Option<&str>) -> bool {
        host.is_some_and(|host| without_numeric_port(host) == self.ucp)
    }

    pub fn is_teacher(&self, host: Option<&str>) -> bool {
        host.is_some_and(|host| without_numeric_port(host) == self.teacher)
    }

    /// The label of a shop's host. Only the name's shape is known here, not whether the shop exists.
    pub fn is_shop(&self, host: Option<&str>) -> bool {
        let Some(host) = host.map(name_of) else {
            return false;
        };
        self.label(&host)
            .is_some_and(|label| self.is_shop_label(label))
    }

    pub fn underscore(&self, host: Option<&str>) -> Option<Underscore> {
        let host = host.map(name_of).filter(|host| host.contains('_'))?;
        let label = self.label(&host).map(|label| label.replace('_', ""));
        Some(match label {
            Some(label) if self.is_shop_label(&label) => Underscore::Shop(label),
            _ => Underscore::Nothing,
        })
    }

    pub fn shop_origin(&self, label: &str) -> String {
        format!("https://{label}.{}", self.base)
    }

    pub fn apex(&self) -> String {
        format!("https://{}", self.base)
    }

    /// The one label in front of the base.
    fn label<'a>(&self, host: &'a str) -> Option<&'a str> {
        let label = host.strip_suffix(self.base.as_str())?.strip_suffix('.')?;
        (!label.is_empty() && !label.contains('.')).then_some(label)
    }

    fn is_shop_label(&self, label: &str) -> bool {
        let plain = label.replace(['-', '_'], "");
        let hostname = !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        label.len() <= 63
            && hostname
            && self.handle.find(label).is_some()
            && !self.infrastructure.contains(label)
            && !self.reserved.contains(label)
            && !self.reserved.contains(&plain)
    }
}

fn name_of(host: &str) -> String {
    let host = host.trim();
    let name = if host.starts_with('[') {
        host.find(']').map_or(host, |end| &host[..=end])
    } else {
        host.rfind(':').map_or(host, |colon| &host[..colon])
    };
    name.to_ascii_lowercase()
}

fn without_numeric_port(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            name.to_owned()
        }
        _ => host,
    }
}
