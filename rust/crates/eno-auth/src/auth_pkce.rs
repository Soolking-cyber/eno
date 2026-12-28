//! `src/lib/auth-pkce.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! Nothing for the server: `clearStalePkceCookies` runs in the browser, just before a new sign-in, and stays TypeScript. It removes the
//! verifiers that [`crate::session_jar::SessionJar::exchange_code`] leaves behind, which only ever reads and removes the one without a
//! flow in its name.
