//! `src/lib/classroom/voice-stt.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.

use eno_core::cx::Cx;

use crate::soniox::SonioxConfig;
use eno_core::cx::Error;
use serde_json::Value;

/// Signed from the TypeScript: the note does not name it.
pub async fn transcribe_pcm(
    cx: &Cx,
    cfg: &SonioxConfig,
    pcm: &Value,
    rate: f64,
    open: &Value,
) -> Result<String, Error> {
    todo!()
}
