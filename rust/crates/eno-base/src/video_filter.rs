//! `src/lib/video-filter.ts`; unit `shared:lib#66`, note `shared-lib-66.md`.
//!
//! The "Has video" filter on apartment rentals. A facet of the taxonomy that the server turns into `video IS NOT NULL`
//! (the attribute matcher does that, not this file).

use crate::taxonomy::facets_for;

/// `hasVideo`, not `video`: the teachers category has a `video` facet of its own.
pub const VIDEO_FACET_KEY: &str = "hasVideo";
/// The one option value (`attr_hasVideo=yes`).
pub const VIDEO_FACET_ON: &str = "yes";

/// `videoOffered`: whether the view (category, subcategory) offers the filter. The taxonomy is the one answer.
#[must_use]
pub fn video_offered(category: Option<&str>, subcategory: Option<&str>) -> bool {
    let Some(category) = category.filter(|c| !c.is_empty() && *c != "all") else {
        return false;
    };
    let subcategory = subcategory.filter(|s| !s.is_empty() && *s != "all");
    facets_for(category, subcategory)
        .iter()
        .any(|facet| facet.key == VIDEO_FACET_KEY)
}

/// `videoFilterOn`: whether `attr_hasVideo=<value>` asks for listings with a video.
#[must_use]
pub fn video_filter_on(value: Option<&str>) -> bool {
    value == Some(VIDEO_FACET_ON)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn answers_as_the_typescript() {
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/video.json")).unwrap();
        assert_eq!(recorded["key"], VIDEO_FACET_KEY);
        assert_eq!(recorded["on"], VIDEO_FACET_ON);
        let offered = recorded["offered"].as_array().unwrap();
        assert!(offered.len() > 100);
        for case in offered {
            let got = video_offered(case[0].as_str(), case[1].as_str());
            assert_eq!(Value::Bool(got), case[2], "{case}");
        }
        for case in recorded["filter"].as_array().unwrap() {
            let got = video_filter_on(case[0].as_str());
            assert_eq!(Value::Bool(got), case[1], "{case}");
        }
    }
}
