//! What the app asks of language models and of its own translation server, and the daily and nightly translation jobs.
//!
//! `src/lib/import-i18n.ts` is not ported: only the property importers and their scripts call it, and they stay TypeScript.

pub mod ai_retry;
pub mod claude_first;
pub mod gemini;
pub mod i18n_gemini_translate;
pub mod i18n_mt_saved;
pub mod import_photo_check;
pub mod import_photo_mark;
pub mod mt_gate;
pub mod mt_job;
pub mod mt_job_words;
pub mod mt_local;
pub mod routes;
pub mod translate;
