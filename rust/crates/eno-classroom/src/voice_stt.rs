//! `src/lib/classroom/voice-stt.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.

use eno_core::cx::Cx;

use crate::soniox::{SonioxConfig, SonioxError};

/// The words of a whole recording (PCM16, mono). Signed from the TypeScript; the body is this file's unit's to write.
pub async fn transcribe_pcm(
    cx: &Cx,
    cfg: &SonioxConfig,
    pcm: &[u8],
    rate: u32,
) -> Result<String, SonioxError> {
    todo!()
}
