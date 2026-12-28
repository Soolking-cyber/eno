//! `src/lib/ugc-filter.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::app_review_gates::Gate;
use eno_base::edition::Edition;
use eno_base::severe_abuse_words::{SevereCategory, find_severe_abuse};
use eno_db::{Db, DbTime};
use js_compat::intl::{Zone, iso_day};

/// Which rules for the app stores are on.
pub use eno_base::app_review_gates::Gates as ReviewGates;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UgcSurface {
    Chat,
    Review,
    HelpComment,
    HelpPost,
}

impl UgcSurface {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Review => "review",
            Self::HelpComment => "help-comment",
            Self::HelpPost => "help-post",
        }
    }
}

const fn category_name(c: SevereCategory) -> &'static str {
    match c {
        SevereCategory::Slur => "slur",
        SevereCategory::Minors => "minors",
        SevereCategory::Solicitation => "solicitation",
        SevereCategory::Threat => "threat",
    }
}

pub const UGC_FILTER_COUNTER_PREFIX: &str = "ugc-filter:";
const COUNTER_LIVES: Duration = Duration::from_secs(400 * 24 * 60 * 60);

#[must_use]
pub fn ugc_filter_counter_key(
    day: &str,
    edition: Edition,
    s: UgcSurface,
    c: SevereCategory,
) -> String {
    let (edition, surface, category) = (edition.as_str(), s.as_str(), category_name(c));
    format!("{UGC_FILTER_COUNTER_PREFIX}{day}:{edition}:{surface}:{category}")
}

/// Whether one of the texts holds a severe word. What was refused is counted by day and kind, the text itself is kept nowhere.
pub async fn refuse_objectionable(
    db: &Db,
    gates: &ReviewGates,
    edition: Edition,
    s: UgcSurface,
    texts: &[Option<&str>],
) -> bool {
    if !gates.on(Gate::UgcSafety) {
        return false;
    }
    let Some((_, category)) = texts.iter().find_map(|text| find_severe_abuse(*text)) else {
        return false;
    };
    let day = iso_day(DbTime::now().millis() as f64, Zone::Vietnam).unwrap_or_default();
    let key = ugc_filter_counter_key(&day, edition, s, category);
    if let Err(error) = db.kv().incr_by(&key, 1, Some(COUNTER_LIVES)).await {
        tracing::error!(op = "ugc-filter.count", %error, "a refused text was not counted");
    }
    true
}
