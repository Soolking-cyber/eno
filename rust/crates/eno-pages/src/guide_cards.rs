//! `src/lib/guide-cards.ts`; unit `area:page-og#1`, note `area-page-og-1.md`.
//!
//! The cards are drawn in TypeScript (`app/og/guide`); here is what a page and that route say about them. Each guide's name and
//! language are not typed here: `rust/contract/page-pictures.json` is exported from the TypeScript, again after every guide carry.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

pub const GUIDE_CARD_BASE: &str = "/og/guide";

/// The names of `TEACH_CARD_ARTICLE` (`lib/teach-guides/share-cards.ts`): 16x9, 4x3 and 1x1, in that order.
pub const ARTICLE_SHAPES: [&str; 3] = ["1200x675", "1200x900", "1200x1200"];

#[derive(Deserialize)]
struct Card {
    slug: String,
    label: String,
    lang: String,
}

/// What this file and `infographics` take from the export.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Exported {
    guide_cards: Vec<Card>,
    /// `OPERATORS.marketplace.nameEn` (`lib/site-legal.ts`).
    pub(crate) operator_name_en: String,
}

fn read() -> serde_json::Result<Exported> {
    serde_json::from_str(include_str!("../../../contract/page-pictures.json"))
}

/// The file is compiled in and a test reads it, so the empty table is never served.
pub(crate) static EXPORTED: LazyLock<Exported> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "page-pictures.json");
        Exported::default()
    })
});

/// What a card says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuideCardText {
    pub series: &'static str,
    pub title: &'static str,
    pub mark: &'static str,
}

fn card(slug: &str) -> Option<&'static Card> {
    EXPORTED.guide_cards.iter().find(|c| c.slug == slug)
}

/// `GUIDE_CARD_SLUGS`: the slugs that have a card, in the order of the two registries.
pub fn guide_card_slugs() -> impl Iterator<Item = &'static str> {
    EXPORTED.guide_cards.iter().map(|c| c.slug.as_str())
}

pub fn guide_card_path(slug: &str, shape: &str) -> String {
    format!("{GUIDE_CARD_BASE}/{slug}/{shape}.png")
}

/// `None` for a slug no registry knows.
pub fn guide_card_text(slug: &str) -> Option<GuideCardText> {
    card(slug).map(|c| GuideCardText {
        series: if c.lang == "vi" {
            "Hướng dẫn"
        } else {
            "Guides"
        },
        title: &c.label,
        mark: "eno.vn",
    })
}

/// The Article JSON-LD `image` a guide hands the page: none for an unknown slug.
pub fn guide_card_paths(slug: &str) -> Vec<String> {
    if card(slug).is_none() {
        return Vec::new();
    }
    ARTICLE_SHAPES
        .iter()
        .map(|shape| guide_card_path(slug, shape))
        .collect()
}

/// `guideCardParams()`: every card the route renders at build, as its `[...card]` segments.
pub fn guide_card_params() -> Vec<[String; 2]> {
    guide_card_slugs()
        .flat_map(|slug| ARTICLE_SHAPES.map(|shape| [slug.to_owned(), format!("{shape}.png")]))
        .collect()
}

/// The route's segments back to a card, `(slug, shape name)`: `None` (a 404) for anything [`guide_card_params`] does not list.
pub fn parse_guide_card(segs: &[&str]) -> Option<(&'static str, &'static str)> {
    let [slug, file] = segs else { return None };
    let slug = card(slug)?.slug.as_str();
    let name = file.strip_suffix(".png")?;
    let shape = ARTICLE_SHAPES.into_iter().find(|shape| *shape == name)?;
    Some((slug, shape))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_export_loads_whole() {
        let exported = read().unwrap();
        assert!(exported.guide_cards.len() >= 49);
        assert!(!exported.operator_name_en.is_empty());
        let mut slugs: Vec<&str> = guide_card_slugs().collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), exported.guide_cards.len());
        assert!(
            exported
                .guide_cards
                .iter()
                .all(|c| c.lang == "en" || c.lang == "vi")
        );
    }
}
