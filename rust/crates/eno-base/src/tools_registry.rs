//! `src/lib/tools/registry.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! The generated tools in the order they were carried, as exported into `rust/contract/tools-registry.json`.

use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolEntry {
    pub slug: &'static str,
    pub published: &'static str,
    pub reviewed: &'static str,
    pub reviewed_digest: &'static str,
}

static TOOLS: LazyLock<Result<Vec<ToolEntry>, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/tools-registry.json"))
        .map_err(|e| format!("tools: rust/contract/tools-registry.json cannot be read: {e}"))
});

/// `TOOLS`.
pub fn tools() -> Result<&'static [ToolEntry], String> {
    TOOLS.as_ref().map(Vec::as_slice).map_err(Clone::clone)
}

/// The load-time gate of `content.ts`; call it at boot.
pub fn init_tools() -> Result<(), String> {
    crate::tools_content::checked().map(|_| ())
}
