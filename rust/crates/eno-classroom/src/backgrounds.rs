//! `src/lib/classroom/backgrounds.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Background {}

pub const DEFAULT_BACKGROUND: &str = "classroom";

/// Signed from the TypeScript: the note does not name it.
pub fn background_image(b: &Background) -> Option<String> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn background_thumb(b: &Background) -> Option<String> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn is_background(v: &Value) -> bool {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn uploaded_room_url(id: &str, size: &str) -> Value {
    todo!()
}
