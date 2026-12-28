//! What the TypeScript server answers today (Bun 1.5, ICU 79, UTC), function by function.
//!
//! Every public function is held to Bun's recorded output by `tests/recorded.rs`; `scripts/fixtures/js-compat` records it.
//! Known, deliberate differences are listed in `README.md`.

pub mod base64;
pub mod date;
pub mod intl;
pub mod json;
pub mod number;
pub mod order;
pub mod segment;
pub mod text;
pub mod url;
pub mod value;
