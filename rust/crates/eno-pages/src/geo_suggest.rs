//! `src/lib/geo-suggest.ts`; unit `area:geocode#1`, note `area-geocode-1.md`.
//!
//! Nothing is written here on purpose. The pilot ported this file with its only server-side caller,
//! `GET /api/geocode/suggest`, in `eno-geo/src/suggest.rs`, and decided it is reused, not written a second time:
//!
//! | TypeScript | `eno-geo` |
//! |---|---|
//! | `photonBase` | `Services::real` |
//! | `toSuggestion`, `toSuggestions` | `suggest::place`, `suggest::places` |
//! | `photonUrl` | `suggest::ask` |
//! | `PlaceSuggestion` | `suggest::Place` (the browser reads the TypeScript type) |
