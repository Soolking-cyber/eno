//! `src/lib/help-center.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! The marketplace's topics only (decision 1). `isHelpTopic` has no caller and `splitIntoColumns` is the browser's.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::edition::Edition;

#[derive(Clone, Debug, PartialEq)]
pub struct HelpTopic {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
    pub description: String,
    pub description_vi: String,
    pub icon: String,
    pub editions: Vec<Edition>,
}

#[derive(Default, Deserialize)]
struct Exported {
    topics: Vec<Row>,
    withheld: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    slug: String,
    name: String,
    name_vi: String,
    description: String,
    description_vi: String,
    icon: String,
    editions: Vec<String>,
}

/// The exported file. The test below fails if it does not parse.
fn exported() -> Exported {
    serde_json::from_str(include_str!("../../../contract/help-topics.json")).unwrap_or_default()
}

static TOPICS: LazyLock<Vec<HelpTopic>> = LazyLock::new(|| {
    exported()
        .topics
        .into_iter()
        .map(|r| HelpTopic {
            slug: r.slug,
            name: r.name,
            name_vi: r.name_vi,
            description: r.description,
            description_vi: r.description_vi,
            icon: r.icon,
            editions: r
                .editions
                .iter()
                .filter_map(|e| match e.as_str() {
                    "marketplace" => Some(Edition::Marketplace),
                    "services" => Some(Edition::Services),
                    _ => None,
                })
                .collect(),
        })
        .collect()
});

static SLUGS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| help_topics().iter().map(|t| t.slug.as_str()).collect());

static WITHHELD: LazyLock<Vec<String>> = LazyLock::new(|| exported().withheld);

static WITHHELD_SLUGS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| WITHHELD.iter().map(String::as_str).collect());

/// `HELP_TOPICS`.
#[must_use]
pub fn help_topics() -> &'static [HelpTopic] {
    &TOPICS
}

#[must_use]
pub fn help_topic_slugs() -> &'static [&'static str] {
    &SLUGS
}

#[must_use]
pub fn withheld_help_topic_slugs() -> &'static [&'static str] {
    &WITHHELD_SLUGS
}

#[must_use]
pub fn help_topic(s: &str) -> Option<&'static HelpTopic> {
    help_topics().iter().find(|t| t.slug == s)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        assert_eq!(
            help_topic_slugs(),
            [
                "help-getting-started",
                "help-buying",
                "help-selling",
                "help-trust-safety",
                "help-account",
                "vietnam-travel"
            ]
        );
        assert_eq!(withheld_help_topic_slugs(), ["eno-service-help"]);
        assert_eq!(help_topics().len(), 6);
        for t in help_topics() {
            assert_eq!(help_topic(&t.slug), Some(t));
            assert_eq!(t.editions, [Edition::Marketplace, Edition::Services]);
        }
        assert_eq!(help_topic("eno-service-help"), None);
        assert_eq!(help_topic("constructor"), None);
        assert_eq!(help_topics()[1].name_vi, "Mua hàng & trả giá");
    }
}
