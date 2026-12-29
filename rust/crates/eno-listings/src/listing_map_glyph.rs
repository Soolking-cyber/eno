//! `src/lib/listing-map-glyph.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! The pictogram of a map pin. The drawing paths, the labels and `glyphCountLabel` are the browser's and stay in TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MapGlyph {
    Apartment,
    House,
    Office,
    Room,
    Land,
    Vehicle,
    Other,
}

/// An allow-list of whole slugs, never a prefix match.
#[must_use]
pub fn map_glyph_for(subcategory: Option<&str>) -> MapGlyph {
    match subcategory {
        Some("apartment-rental" | "apartment") => MapGlyph::Apartment,
        Some("house-rental" | "house") => MapGlyph::House,
        Some("room-rental" | "hotel-short-stay" | "homestay-serviced") => MapGlyph::Room,
        Some("office-rental" | "office-retail") => MapGlyph::Office,
        Some("land") => MapGlyph::Land,
        Some("motorbike-rental" | "car-rental" | "bicycle-rental" | "ebike-rental") => {
            MapGlyph::Vehicle
        }
        _ => MapGlyph::Other,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_the_typescript() {
        let cases = include_str!("../tests/fixtures/area-listings-4-glyph.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let glyph = map_glyph_for(case[0].as_str());
            assert_eq!(serde_json::to_value(glyph).unwrap(), case[1], "{line}");
            n += 1;
        }
        assert!(n > 20);
    }
}
