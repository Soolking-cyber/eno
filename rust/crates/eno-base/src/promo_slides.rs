//! `src/lib/promo-slides.ts`; unit `area:native#1`, note `area-native-1.md`.
//!
//! The slides of the home banner, from `contract/promo-slides.json`. The TypeScript file stays the source, because the page draws them;
//! the export leaves out what only the page reads (headline, colours, icon, the pictures for desktops).
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PromoSlide {
    pub key: String,
    pub href: String,
    /// `None` for a slide that is words over a colour.
    pub art: Option<PromoArt>,
}

/// A picture with the message in it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromoArt {
    pub mobile: String,
    pub alt: String,
    pub alt_vi: String,
    /// The advertiser; `None` where the message is eno's own.
    pub partner: Option<String>,
}

/// In the order they are shown. Empty only if the built-in file is broken, which the test rules out.
pub static PROMO_SLIDES: LazyLock<Vec<PromoSlide>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/promo-slides.json")).unwrap_or_default()
});

#[cfg(test)]
mod tests {
    use super::*;

    /// As `promo-slides.test.ts` asks of the TypeScript: whoever paid for a picture is named, in both texts too.
    #[test]
    fn the_exported_file_is_read_and_names_every_advertiser() {
        assert!(!PROMO_SLIDES.is_empty());
        for slide in PROMO_SLIDES.iter() {
            assert!(slide.href.starts_with('/'), "{}", slide.key);
            let Some(art) = &slide.art else { continue };
            if let Some(partner) = &art.partner {
                assert!(!partner.trim().is_empty(), "{}", slide.key);
                assert!(art.alt.contains(partner), "{}", slide.key);
                assert!(art.alt_vi.contains(partner), "{}", slide.key);
            }
        }
    }
}
