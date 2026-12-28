//! `src/lib/rent-check.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! Only the list of kinds: the rest of the file serves `/hcmc-rent-check`, a page that stays in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

/// What the reader of the rent check picks: an apartment by size (or any size), a whole house, or a room. In the order of the picker.
pub const RENT_CHECK_KINDS: [&str; 7] = [
    "studio",
    "br1",
    "br2",
    "br3plus",
    "apartment",
    "house",
    "room",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rent_index::APARTMENT_BANDS;

    #[test]
    fn the_bands_of_the_rent_index_come_first() {
        assert_eq!(
            RENT_CHECK_KINDS[..4],
            APARTMENT_BANDS.map(|band| band.as_str())
        );
    }
}
