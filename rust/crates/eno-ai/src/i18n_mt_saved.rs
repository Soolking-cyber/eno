//! `src/lib/i18n/mt-saved.ts`; unit `area:translate#1`, note `area-translate-1.md`.
//!
//! The file is the browser's loader of saved translations (batching, in-memory maps), which stays TypeScript. The server takes
//! one constant from it.

#![warn(unused, clippy::all, clippy::todo)]

/// The most texts one `cachedOnly` request may name.
pub const SAVED_TEXTS_PER_CALL: usize = 200;
