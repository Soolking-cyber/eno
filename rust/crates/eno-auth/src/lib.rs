//! Signing in: codes and links by mail, Google, Facebook, Apple, the hand-off to the apps. One file for each file of the TypeScript app.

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
