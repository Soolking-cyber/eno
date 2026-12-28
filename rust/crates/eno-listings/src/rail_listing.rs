//! `src/lib/core/rail-listing.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::types::SerializedListing;
use serde::{Serialize, Serializer, ser::Error as _};
use serde_json::Value;

/// A listing of a home rail: the whole listing but for its two descriptions, which no card reads. In JSON the two keys are absent, and every
/// other one stands where it stood. ⚠️ Not the shape of `serialize_listing_card`, which adds fields that change what a card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RailListing(SerializedListing);

#[must_use]
pub fn rail_listing(l: SerializedListing) -> RailListing {
    RailListing(SerializedListing {
        description: String::new(),
        description_vi: None,
        ..l
    })
}

/// The descriptions read as empty.
impl std::ops::Deref for RailListing {
    type Target = SerializedListing;
    fn deref(&self) -> &SerializedListing {
        &self.0
    }
}

impl Serialize for RailListing {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut listing = serde_json::to_value(&self.0).map_err(S::Error::custom)?;
        if let Value::Object(keys) = &mut listing {
            keys.shift_remove("description");
            keys.shift_remove("descriptionVi");
        }
        listing.serialize(serializer)
    }
}

#[cfg(test)]
#[path = "rail_listing_tests.rs"]
mod tests;
