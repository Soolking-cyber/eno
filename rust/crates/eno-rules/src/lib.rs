//! Rules where one wrong character costs money, evidence or somebody's safety. Values go in and values come out: no other crate, no
//! async, clock, database, regex or macro of our own, so that a proof tool can read the same files the server runs. `tests/plain.rs`
//! keeps it that way.
//!
//! What a rule needs from outside, the caller brings: the time in milliseconds since 1970, text already decomposed, a hash.

pub mod audit;
pub mod identity;
pub mod price_drop;
pub mod sdp;
pub mod vietqr;
