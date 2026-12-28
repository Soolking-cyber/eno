//! A regex of the TypeScript run on UTF-16 units, as JavaScript runs one without the `u` flag: `.`, `{0,40}` and every index count units.

use std::borrow::Cow;
use std::sync::OnceLock;

use regress::{Match, Regex};

/// Text as JavaScript counts it.
pub type Units = [u16];

#[cfg(test)]
thread_local! {
    /// The units handed to the patterns: the work of a text, told without a clock.
    pub static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

const SPACE: u16 = b' ' as u16;

/// Compiled on first use. A test compiles every one, so the branch for a broken pattern (it matches nothing) is never taken.
pub struct Pattern {
    source: Cow<'static, str>,
    flags: &'static str,
    made: OnceLock<Option<Regex>>,
}

impl Pattern {
    pub const fn new(source: &'static str) -> Self {
        Self::with_flags(source, "")
    }

    pub const fn with_flags(source: &'static str, flags: &'static str) -> Self {
        Self {
            source: Cow::Borrowed(source),
            flags,
            made: OnceLock::new(),
        }
    }

    pub fn built(source: String) -> Self {
        Self {
            source: Cow::Owned(source),
            flags: "",
            made: OnceLock::new(),
        }
    }

    fn regex(&self) -> Option<&Regex> {
        let made = self.made.get_or_init(|| {
            Regex::with_flags(&self.source, self.flags)
                .inspect_err(|error| tracing::error!(%error, "[job-dms] pattern"))
                .ok()
        });
        made.as_ref()
    }

    #[cfg(test)]
    pub fn compiles(&self) -> bool {
        self.regex().is_some()
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// `t.matchAll(re)`.
    pub fn all<'t>(&'t self, t: &'t Units) -> impl Iterator<Item = Match> + 't {
        #[cfg(test)]
        READ.with(|read| read.set(read.get() + t.len()));
        self.regex()
            .into_iter()
            .flat_map(move |regex| regex.find_from_ucs2(t, 0))
    }

    /// The matches of a pattern with the flag `u`: a surrogate pair is one character.
    pub fn count_characters(&self, t: &Units) -> usize {
        self.regex()
            .map_or(0, |regex| regex.find_from_utf16(t, 0).count())
    }

    /// `re.exec(t)`.
    pub fn first(&self, t: &Units) -> Option<Match> {
        self.all(t).next()
    }

    /// `re.test(t)`.
    pub fn test(&self, t: &Units) -> bool {
        self.first(t).is_some()
    }

    /// `t.replace(re, m => with(m))`, for every match.
    pub fn replace(&self, t: &Units, mut with: impl FnMut(&Units) -> Vec<u16>) -> Vec<u16> {
        let mut out = Vec::with_capacity(t.len());
        let mut from = 0;
        for m in self.all(t) {
            out.extend_from_slice(cut(t, from, m.start()));
            out.extend(with(cut(t, m.start(), m.end())));
            from = m.end();
        }
        out.extend_from_slice(cut(t, from, t.len()));
        out
    }

    /// `t.replace(re, ' ')`, for every match.
    pub fn blank(&self, t: &Units) -> Vec<u16> {
        self.replace(t, |_| vec![SPACE])
    }
}

pub fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `t.slice(from, to)` for indexes from 0 up.
pub fn cut(t: &Units, from: usize, to: usize) -> &Units {
    t.get(from..to.min(t.len())).unwrap_or_default()
}

/// The `n` units before `at`.
pub fn before(t: &Units, at: usize, n: usize) -> &Units {
    cut(t, at.saturating_sub(n), at)
}

/// The `n` units from `at` on.
pub fn after(t: &Units, at: usize, n: usize) -> &Units {
    cut(t, at, at.saturating_add(n))
}

/// The words of group `i`, `None` when it took no part.
pub fn group(t: &Units, m: &Match, i: usize) -> Option<String> {
    m.group(i)
        .map(|r| String::from_utf16_lossy(cut(t, r.start, r.end)))
}

/// A space on either end.
pub fn padded(t: &Units) -> Vec<u16> {
    let mut out = Vec::with_capacity(t.len() + 2);
    out.push(SPACE);
    out.extend_from_slice(t);
    out.push(SPACE);
    out
}
