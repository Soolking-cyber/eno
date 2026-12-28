//! `src/lib/teachers/import-limits.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! What a teacher may upload to fill in the form. The route holds the first and the last, `import_file.rs` the second.

#![warn(unused, clippy::all, clippy::todo)]

/// 8 MiB.
pub const IMPORT_MAX_BYTES: usize = 8 * 1024 * 1024;
/// A longer PDF is a portfolio or a book, no CV.
pub const IMPORT_MAX_PDF_PAGES: usize = 15;
/// Of a Word file's text, in UTF-16 units.
pub const IMPORT_MAX_TEXT_CHARS: usize = 60_000;
