//! `src/lib/hcmc-ward-groups.ts`; unit `area:geo#1`, note `area-geo-1.md`.
//!
//! Nothing is written here on purpose. Its only server-side caller is `GET /api/geo`, which the pilot ported in `eno-geo`, and the
//! headings are not worked out a second time: `scripts/contract/export.ts` runs `groupHcmcWards` and writes `hcmcGroups` into
//! rust/contract/geo.json.
//!
//! | TypeScript | `eno-geo` |
//! |---|---|
//! | `groupHcmcWards` | `Tables::wards_of` |
//! | `hcmcWardGroup` | its answer for each ward of the dataset, in `hcmcGroups`; no other code is ever asked about |
//! | `WardGroup` | `tables::Grouped::group` (the order is that of the list) |
