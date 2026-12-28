//! `src/lib/concierge/start.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.

use eno_core::cx::Cx;

use crate::guide_assets::GuideFace;
use crate::i18n_index::SpokenLanguage;
use eno_classroom::session_voice::SessionVoice;
use std::sync::Arc;

use eno_classroom::turn_stream::Speaker;

pub fn opening_line(lang: SpokenLanguage) -> &'static str {
    todo!()
}

pub fn concierge_speaker(v: &SessionVoice, lang: SpokenLanguage) -> Option<Arc<dyn Speaker>> {
    todo!()
}

pub fn concierge_face() -> &'static GuideFace {
    todo!()
}

pub fn warm_opening(v: &SessionVoice, lang: SpokenLanguage) {
    todo!()
}

pub async fn opening_audio(cx: &Cx, v: &SessionVoice, lang: SpokenLanguage) -> Option<String> {
    todo!()
}
