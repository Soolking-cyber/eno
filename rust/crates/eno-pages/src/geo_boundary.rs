//! `src/lib/geo-boundary.ts`; unit `area:geo#1`, note `area-geo-1.md`.
//!
//! Nothing is written here on purpose. The pilot ported this file with its server-side callers, `/api/geo/boundary`, `/boundaries`
//! and `/ward-areas`, in `eno-geo`, and it is reused, not written a second time. The browser keeps the TypeScript `outlineArea`.
//!
//! | TypeScript | `eno-geo` |
//! |---|---|
//! | `pickBoundary` | `outline::pick` |
//! | `districtQueryAliases` | `Patterns::district_aliases` |
//! | `districtQueryCandidates` | `Patterns::district_candidates` |
//! | `simplifyRing`, `simplifyGeometry` | `outline::simplify_ring`, `outline::simplify` |
//! | `countPoints` | `outline::count_points` (the log only) |
//! | `boundaryCacheKey` | `names::cache_key` |
//! | `outlineArea` | `outline::area_of` |
//! | `BoundaryKind` | `names::Kind` |
