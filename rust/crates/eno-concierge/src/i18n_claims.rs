//! `src/lib/concierge/i18n/claims.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! The trust claims in every language the guide speaks. The expressions are in `rust/contract/concierge-guards.json`, as `index.ts`
//! compiles them (Traditional Chinese already mapped to Simplified), to be run on text that went through `norm`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use crate::i18n_index::{List, contract};

static TRUST_CLAIMS: LazyLock<Option<List>> =
    LazyLock::new(|| List::from(&contract()?.i18n.trust_claims));

/// `None` when they cannot be read: the caller then lets nothing be said.
pub(crate) fn trust_claims() -> Option<&'static List> {
    TRUST_CLAIMS.as_ref()
}
