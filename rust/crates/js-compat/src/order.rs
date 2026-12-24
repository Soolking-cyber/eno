//! Sorting as JavaScript sorts. Use the stable `sort_by`, never `sort_unstable_by`: `Array.prototype.sort` is stable.

use std::cmp::Ordering;

use icu_collator::options::CollatorOptions;
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale_core::locale;

/// The order of a bare `list.sort()`: UTF-16 units, so an emoji comes before U+FFEE.
#[must_use]
pub fn compare_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Which `localeCompare` a call site means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collation {
    /// `a.localeCompare(b)` and `a.localeCompare(b, 'en')`.
    Default,
    /// `a.localeCompare(b, 'vi')`.
    Vietnamese,
    /// `a.localeCompare(b, 'en', { numeric: true })`.
    Numeric,
}

/// `localeCompare`. Building one reads tables; keep it for a whole sort.
pub struct LocaleOrder(CollatorBorrowed<'static>);

impl LocaleOrder {
    /// `None` only if the compiled collation tables lack the language, which the tests rule out.
    #[must_use]
    pub fn new(collation: Collation) -> Option<Self> {
        let language = if collation == Collation::Vietnamese {
            locale!("vi")
        } else {
            locale!("en")
        };
        let mut preferences = CollatorPreferences::from(language);
        if collation == Collation::Numeric {
            preferences.numeric_ordering = Some(CollationNumericOrdering::True);
        }
        Collator::try_new(preferences, CollatorOptions::default())
            .ok()
            .map(Self)
    }

    /// `a.localeCompare(b)`.
    #[must_use]
    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        self.0.compare(a, b)
    }
}
