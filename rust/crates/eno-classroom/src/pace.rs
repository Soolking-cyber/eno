//! `src/lib/classroom/pace.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! Others also import `NATURAL_VOICE`, `VOICE_PACES`.

use crate::limits::AgeBand;
use crate::tutor_ai::PaceOptions;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PaceChange {
    #[serde(rename = "slower")]
    Slower,
    #[serde(rename = "faster")]
    Faster,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoicePace {
    Slowest,
    Gentle,
    Natural,
    Quick,
}

pub fn pace_range(age_band: AgeBand) -> &'static [VoicePace] {
    todo!()
}

pub fn default_pace(age_band: AgeBand, level: &str, teacher_pace: Option<&str>) -> VoicePace {
    todo!()
}

pub fn clamp_pace(value: Option<&str>, age_band: AgeBand, fallback: VoicePace) -> VoicePace {
    todo!()
}

pub fn step_pace(voice_pace: VoicePace, pace_change: PaceChange, age_band: AgeBand) -> VoicePace {
    todo!()
}

#[derive(Clone, Debug)]
pub struct VoiceStyle {
    pub pace: VoicePace,
    pub loud: bool,
    pub gap_ms: u32,
    pub pause_ms: u32,
    pub language: Option<String>,
}

pub fn voice_style(age_band: AgeBand, voice_pace: VoicePace) -> VoiceStyle {
    todo!()
}

pub fn pace_options(voice_pace: VoicePace, age_band: AgeBand) -> PaceOptions {
    todo!()
}
