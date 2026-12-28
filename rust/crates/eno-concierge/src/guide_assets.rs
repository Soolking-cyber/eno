//! `src/lib/concierge/guide-assets.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! The guide's face files. Their stamps change with the bytes, so the addresses come from `rust/contract/concierge-guards.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuideFaceConfig {
    pub model: String,
    pub portrait: String,
}

/// The name `start.rs` knows it by.
pub type GuideFace = GuideFaceConfig;

/// `GUIDE_FACE`.
pub static GUIDE_FACE: LazyLock<GuideFaceConfig> = LazyLock::new(|| {
    crate::i18n_index::contract()
        .map(|c| c.face.clone())
        .unwrap_or_default()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_is_the_exported_one() {
        assert_eq!(
            serde_json::to_string(&*GUIDE_FACE).ok().as_deref(),
            Some(
                r#"{"model":"/avatar/eno-guide-v1.bin?v=41bac85e","portrait":"/avatar/eno-guide-face-v1.webp?v=b6b49f71"}"#
            )
        );
    }
}
