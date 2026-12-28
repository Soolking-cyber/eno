//! `src/lib/sharp-lazy.ts`; unit `shared:lib#52`, note `shared-lib-52.md`.
//!
//! `getSharp` has no counterpart: Rust never loads `sharp`. Pictures go to the photo process (decisions 11 and 52), and its callers must
//! keep what the TypeScript file is for: a broken image library fails the one feature that needs it, never the start of the service
//! nor a request without a picture.

#![warn(unused, clippy::all, clippy::todo)]
