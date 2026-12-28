//! `encodeURIComponent` and `URLSearchParams`.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');
const WHOLE: &AsciiSet = &COMPONENT
    .remove(b';')
    .remove(b'/')
    .remove(b'?')
    .remove(b':')
    .remove(b'@')
    .remove(b'&')
    .remove(b'=')
    .remove(b'+')
    .remove(b'$')
    .remove(b',')
    .remove(b'#');

/// `encodeURIComponent(s)`.
#[must_use]
pub fn encode_component(s: &str) -> String {
    utf8_percent_encode(s, COMPONENT).to_string()
}

/// `encodeURI(s)`.
#[must_use]
pub fn encode_uri(s: &str) -> String {
    utf8_percent_encode(s, WHOLE).to_string()
}

/// `decodeURIComponent(s)`; `None` where JavaScript throws a `URIError`.
#[must_use]
pub fn decode_component(s: &str) -> Option<String> {
    let whole = s.split('%').skip(1).all(|after| {
        after
            .as_bytes()
            .get(..2)
            .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
    });
    if !whole {
        return None;
    }
    percent_decode_str(s)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}

/// `new URLSearchParams(pairs).toString()`.
#[must_use]
pub fn stringify_query<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// `[...new URLSearchParams(query)]`; one leading `?` is dropped.
#[must_use]
pub fn parse_query(query: &str) -> Vec<(String, String)> {
    form_urlencoded::parse(query.strip_prefix('?').unwrap_or(query).as_bytes())
        .into_owned()
        .collect()
}

/// `new URLSearchParams(query)`: the names in their order, a name as often as it came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Query(Vec<(String, String)>);

impl Query {
    /// As [`parse_query`].
    #[must_use]
    pub fn parse(query: &str) -> Self {
        Self(parse_query(query))
    }

    /// The first value, `''` for a name without one.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter().find(|pair| pair.0 == name).map(|pair| pair.1)
    }

    /// `getAll(name)`
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let pairs = self.iter().filter(move |pair| pair.0 == name);
        pairs.map(|pair| pair.1)
    }

    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, value)| (&**name, &**value))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn append(&mut self, name: &str, value: &str) {
        self.0.push((name.to_owned(), value.to_owned()));
    }

    /// The first of that name gets the value and keeps its place, the others go; a new name goes to the end.
    pub fn set(&mut self, name: &str, value: &str) {
        let mut found = false;
        self.0.retain_mut(|pair| {
            if pair.0 != name {
                return true;
            }
            if found {
                return false;
            }
            value.clone_into(&mut pair.1);
            found = true;
            true
        });
        if !found {
            self.append(name, value);
        }
    }

    pub fn delete(&mut self, name: &str) {
        self.0.retain(|pair| pair.0 != name);
    }

    /// `sort()`: by name in UTF-16 order, equal names in their order.
    pub fn sort(&mut self) {
        self.0
            .sort_by(|a, b| crate::order::compare_utf16(&a.0, &b.0));
    }
}

impl From<Vec<(String, String)>> for Query {
    fn from(pairs: Vec<(String, String)>) -> Self {
        Self(pairs)
    }
}

/// `toString()`, without a `?`.
impl std::fmt::Display for Query {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&stringify_query(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expected texts are Bun's.
    #[test]
    fn a_query_is_changed_as_javascript_changes_it() {
        let mut query = Query::parse("?b=1&a=2&b=3&c&%F0%9F%98%80=x&%EF%BD%9E=y&d=1+2%2");
        assert_eq!(query.get("b"), Some("1"));
        assert_eq!(query.all("b").collect::<Vec<_>>(), ["1", "3"]);
        assert_eq!((query.get("c"), query.get("e")), (Some(""), None));
        assert_eq!(query.get("d"), Some("1 2%2"));
        query.set("b", "é");
        query.set("new", "1");
        query.delete("a");
        let text = "b=%C3%A9&c=&%F0%9F%98%80=x&%EF%BD%9E=y&d=1+2%252&new=1";
        assert_eq!(query.to_string(), text);
        query.sort();
        let text = "b=%C3%A9&c=&d=1+2%252&new=1&%F0%9F%98%80=x&%EF%BD%9E=y";
        assert_eq!(query.to_string(), text);
        assert!(!query.has("a") && !query.is_empty() && Query::default().is_empty());
    }
}
