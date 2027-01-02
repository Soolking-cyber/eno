//! JavaScript's `RegExp` as the mascot's rules use it: the sources are the TypeScript's own, run by `regress` with flags `iu`.
#![warn(unused, clippy::all, clippy::todo)]

use std::ops::Range;

use regress::{Match, Regex};

/// The edge before a whole word; `§E§` in a source.
const EDGE: &str = r"[^\p{L}\p{M}\p{N}]";

/// A compiled pattern. A source that does not compile matches nothing; a test compiles every one.
pub(crate) struct Re(Option<Regex>);

impl Re {
    pub(crate) fn new(source: &str) -> Self {
        Self(Regex::with_flags(&source.replace("§E§", EDGE), "iu").ok())
    }

    #[cfg(test)]
    pub(crate) fn compiled(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn exec(&self, s: &str) -> Option<Match> {
        self.0.as_ref()?.find(s)
    }

    pub(crate) fn test(&self, s: &str) -> bool {
        self.exec(s).is_some()
    }

    /// `String.prototype.search`: a byte offset.
    pub(crate) fn search(&self, s: &str) -> Option<usize> {
        self.exec(s).map(|m| m.range.start)
    }

    /// `replace` with the `g` flag; `with` sees the match and the whole text as it was.
    pub(crate) fn replace_all(
        &self,
        s: &str,
        mut with: impl FnMut(&Match, &str) -> String,
    ) -> String {
        let Some(re) = self.0.as_ref() else {
            return s.to_owned();
        };
        let mut out = String::with_capacity(s.len());
        let mut at = 0;
        for m in re.find_iter(s) {
            out.push_str(s.get(at..m.range.start).unwrap_or_default());
            out.push_str(&with(&m, s));
            at = m.range.end;
        }
        out.push_str(s.get(at..).unwrap_or_default());
        out
    }

    /// `replace(re_g, 'text')`, the text taken as it is.
    pub(crate) fn blank(&self, s: &str, text: &str) -> String {
        self.replace_all(s, |_, _| text.to_owned())
    }

    /// `replace` with the `g` flag and `$1 ` + `text`.
    pub(crate) fn keep_first(&self, s: &str, text: &str) -> String {
        self.replace_all(s, |m, s| format!("{}{text}", group(m, s, 1)))
    }

    /// `replace` without the `g` flag.
    pub(crate) fn replace_one(&self, s: &str, with: impl FnOnce(&Match, &str) -> String) -> String {
        match self.exec(s) {
            Some(m) => format!(
                "{}{}{}",
                s.get(..m.range.start).unwrap_or_default(),
                with(&m, s),
                s.get(m.range.end..).unwrap_or_default()
            ),
            None => s.to_owned(),
        }
    }
}

/// Group `n` of a match, empty when it took no part.
pub(crate) fn group<'a>(m: &Match, s: &'a str, n: usize) -> &'a str {
    m.group(n).and_then(|r| s.get(r)).unwrap_or_default()
}

/// Group `n`, if it took part.
pub(crate) fn matched<'a>(m: &Match, s: &'a str, n: usize) -> Option<&'a str> {
    m.group(n).and_then(|r| s.get(r))
}

/// `s.slice(a, b)` by byte offsets that stand on characters.
pub(crate) fn part(s: &str, range: Range<usize>) -> &str {
    s.get(range).unwrap_or_default()
}
