//! `src/lib/tools/content.generated.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! The specs (`src/content/tools/<slug>.json`) by slug, as exported into `rust/contract/tools-content.json`.

use serde_json::{Map, Value};
use std::sync::LazyLock;

static TOOL_CONTENT: LazyLock<Result<Map<String, Value>, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/tools-content.json"))
        .map_err(|e| format!("tools: rust/contract/tools-content.json cannot be read: {e}"))
});

/// `TOOL_CONTENT`, in the generated file's order.
pub fn tool_content() -> Result<&'static Map<String, Value>, String> {
    TOOL_CONTENT.as_ref().map_err(Clone::clone)
}
