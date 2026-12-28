//! `src/lib/gone-listing-ids.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::OnceLock;

/// `src/data/gone-listing-ids.json`, exported (`rust/contract/gone-listing-ids.json`).
const FILE: &str = include_str!("../../../contract/gone-listing-ids.json");

fn ids() -> &'static HashSet<&'static str> {
    static IDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    // Ids have nothing to unescape, so they are borrowed from the file. The test below reads them all.
    IDS.get_or_init(|| serde_json::from_str(FILE).unwrap_or_default())
}

/// Whether the owner removed this listing for the second-hand focus: the only rows the gone page may serve.
#[must_use]
pub fn is_journaled_gone(id: &str) -> bool {
    ids().contains(id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fmt::Write;

    #[test]
    fn the_ids_are_those_of_the_typescript_code() {
        let list: Vec<&str> = serde_json::from_str(FILE).unwrap();
        assert_eq!(list.len(), 6947);
        assert_eq!(ids().len(), 6947);
        let mut hex = String::new();
        for byte in Sha256::digest(list.join("\n").as_bytes()) {
            write!(hex, "{byte:02x}").unwrap();
        }
        // The value `gone-listing-ids.test.ts` pins.
        assert_eq!(
            hex,
            "4818674ccaeb494e967cbcca4cead6a6c3a24b95340f5e3cf5275b6965b5d5ca"
        );
        assert!(is_journaled_gone("cmtsgclki03wwrvq43xmhw0rk"));
        assert!(is_journaled_gone("cmtzh27h400630jnt4d8uj6a9"));
        for id in [
            "cmtunah980p1h0ipascmxdnwc",
            "cmu54sbkk04e6czq46mk1u4ub",
            "CMTSGCLKI03WWRVQ43XMHW0RK",
            "L1",
            "",
        ] {
            assert!(!is_journaled_gone(id), "{id}");
        }
    }
}
