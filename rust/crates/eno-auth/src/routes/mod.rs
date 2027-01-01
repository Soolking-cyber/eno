//! One file for each route file of the TypeScript app. The server mounts a group when all of its files are ported.

pub mod apple_nonce;
pub mod callback;
pub mod carry;
pub mod carry_take;
pub mod confirm;
pub mod cron_apple_revocations;
pub mod email_link;
pub mod facebook_connect_callback;
pub mod facebook_connect_start;
pub mod google_callback;
pub mod google_start;
pub mod handoff_claim;
pub mod handoff_consent;
pub mod handoff_open;
pub mod handoff_redeem;
pub mod handoff_url;
pub mod native_config;
pub mod native_session;
pub mod otp_channel;
pub mod password;
pub mod providers;
pub mod signed_out;
pub mod verify;

#[cfg(test)]
pub(crate) mod return_tests;
#[cfg(test)]
mod session_routes_tests;
