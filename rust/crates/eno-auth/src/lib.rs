//! Skeleton of the area auth: types and signatures, bodies `todo!()`. One file for each file of the TypeScript app, and one unit owns each
//! file (`fleet/assign.json`); this file belongs to nobody. The line below goes when the last `todo!()` of the crate is gone.
#![allow(unused, clippy::all, clippy::todo)]

pub mod apple_siwa;
pub mod auth_finish;
pub mod auth_landing;
pub mod auth_pkce;
pub mod carry;
pub mod emails_facebook_connected;
pub mod emails_facebook_disconnect_code;
pub mod emails_sign_in_code;
pub mod emails_sign_in_link;
pub mod facebook;
pub mod facebook_connect;
pub mod google_oauth;
pub mod handoff;
pub mod handoff_client;
pub mod link_signature;
pub mod native_auth;
pub mod routes;
pub mod session_jar;
pub mod turnstile_verify;
