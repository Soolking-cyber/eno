//! `src/lib/home-lanes.ts`; unit `area:category-rails#1`, note `area-category-rails-1.md`.
//!
//! Only what server code reads. The rest of the file is read by React components and the home page, and stays in TypeScript
//! (decision 9).

/// How deep the home page reads each shelf before it drops what already stands above.
pub const HOME_RAIL_DEPTH: usize = 16;
