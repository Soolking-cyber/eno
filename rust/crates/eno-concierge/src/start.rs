//! `src/lib/concierge/start.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.
//!
//! The concierge's one face and one voice. No caller of `OPENING_LINE` in the TypeScript: not ported.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;
use std::time::Duration;

use eno_base::log::log_warn;
use eno_classroom::pace::{NATURAL_VOICE, VoiceStyle};
use eno_classroom::session_voice::{BoxOpts, SessionVoice, VoiceRef};
use eno_classroom::turn_stream::Speaker;
use eno_classroom::voices::{MASCOT_VOICE, Voice};
use eno_core::cx::Cx;
use serde_json::{Map, Value};

use crate::guide_assets::{GUIDE_FACE, GuideFace};
use crate::i18n_index::{SpokenLanguage, lines_for};

/// Soniox's Rina in every language.
static CONCIERGE_VOICE: &Voice = &MASCOT_VOICE;

/// Soniox first; eno's own speech server only for an English or Vietnamese line Soniox cannot say: one attempt there, as a guide's line.
const GUIDE_VOICE: BoxOpts = BoxOpts {
    busy_retry: Some(false),
    guide: true,
    first: false,
};

/// How long a start waits for the opening's voice.
const OPENING_WAIT: Duration = Duration::from_millis(2_500);

fn style_for(lang: SpokenLanguage) -> VoiceStyle {
    let language = (lang != SpokenLanguage::En).then(|| lang.code().to_owned());
    VoiceStyle {
        language,
        ..NATURAL_VOICE
    }
}

#[must_use]
pub fn opening_line(lang: SpokenLanguage) -> &'static str {
    &lines_for(lang).opening
}

/// The guide's voice for one turn's sentences; None when neither service is set up.
#[must_use]
pub fn concierge_speaker(v: &SessionVoice, lang: SpokenLanguage) -> Option<Arc<dyn Speaker>> {
    let style = Arc::new(move || style_for(lang));
    v.speaker_for(VoiceRef::Voice(CONCIERGE_VOICE), style, GUIDE_VOICE)
}

/// The face the window draws.
#[must_use]
pub fn concierge_face() -> &'static GuideFace {
    &GUIDE_FACE
}

/// Starts making the opening's voice; returns at once. Must run inside the async runtime.
pub fn warm_opening(v: &SessionVoice, lang: SpokenLanguage) {
    v.warm_line(
        opening_line(lang),
        VoiceRef::Voice(CONCIERGE_VOICE),
        &style_for(lang),
        GUIDE_VOICE,
    );
}

/// The opening line's voice in base64, or None when none could be made in time.
pub async fn opening_audio(_cx: &Cx, v: &SessionVoice, lang: SpokenLanguage) -> Option<String> {
    audio(v, lang).await
}

async fn audio(v: &SessionVoice, lang: SpokenLanguage) -> Option<String> {
    let style = style_for(lang);
    let voice = VoiceRef::Voice(CONCIERGE_VOICE);
    let line = v.speak_line(opening_line(lang), voice, &style, OPENING_WAIT, GUIDE_VOICE);
    line.await
        .inspect_err(|e| {
            let ctx = Map::from_iter([("status".to_owned(), Value::from(e.status))]);
            log_warn("[concierge] opening voice failed", ctx);
        })
        .ok()
}

#[cfg(test)]
#[path = "start_tests.rs"]
mod tests;
