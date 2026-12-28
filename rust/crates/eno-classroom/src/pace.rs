//! `src/lib/classroom/pace.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! How fast and how loud the avatar speaks. The pace names are also what `infra/vn-node/classroom-speech/server.py` maps.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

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

/// In the order of `VOICE_PACES`: slower comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoicePace {
    Slowest,
    Gentle,
    Natural,
    Quick,
}

pub const VOICE_PACES: [VoicePace; 4] = [
    VoicePace::Slowest,
    VoicePace::Gentle,
    VoicePace::Natural,
    VoicePace::Quick,
];

impl VoicePace {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slowest => "slowest",
            Self::Gentle => "gentle",
            Self::Natural => "natural",
            Self::Quick => "quick",
        }
    }

    /// Exactly this word.
    #[must_use]
    pub fn of(word: &str) -> Option<Self> {
        VOICE_PACES.into_iter().find(|pace| pace.as_str() == word)
    }
}

const fn is_child(age_band: AgeBand) -> bool {
    matches!(age_band, AgeBand::ChildYoung | AgeBand::Child)
}

/// A child never gets the quick one.
#[must_use]
pub fn pace_range(age_band: AgeBand) -> &'static [VoicePace] {
    use VoicePace::{Gentle, Natural, Quick, Slowest};
    if is_child(age_band) {
        &[Slowest, Gentle, Natural]
    } else {
        &[Slowest, Natural, Quick]
    }
}

#[must_use]
pub fn default_pace(age_band: AgeBand, level: &str, teacher_pace: Option<&str>) -> VoicePace {
    if is_child(age_band) || level == "A1" || level == "A2" || teacher_pace == Some("slow") {
        VoicePace::Slowest
    } else {
        VoicePace::Natural
    }
}

/// `value` if it is a pace, else `fallback`; then the nearest one the band may have, the slower of two as near.
#[must_use]
pub fn clamp_pace(value: Option<&str>, age_band: AgeBand, fallback: VoicePace) -> VoicePace {
    let pace = value.and_then(VoicePace::of).unwrap_or(fallback);
    let range = pace_range(age_band);
    if range.contains(&pace) {
        return pace;
    }
    let far = |other: VoicePace| (other as i8 - pace as i8).abs();
    // `min_by_key` keeps the first of two equals, as the strict `<` does.
    range
        .iter()
        .copied()
        .min_by_key(|&other| far(other))
        .unwrap_or(VoicePace::Slowest)
}

#[must_use]
pub fn step_pace(voice_pace: VoicePace, pace_change: PaceChange, age_band: AgeBand) -> VoicePace {
    let range = pace_range(age_band);
    let here = clamp_pace(Some(voice_pace.as_str()), age_band, voice_pace);
    let at = range.iter().position(|&pace| pace == here).unwrap_or(0);
    let to = match pace_change {
        PaceChange::Slower => at.saturating_sub(1),
        PaceChange::Faster => (at + 1).min(range.len() - 1),
    };
    range.get(to).copied().unwrap_or(here)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStyle {
    pub pace: VoicePace,
    pub loud: bool,
    pub gap_ms: u32,
    pub pause_ms: u32,
    /// `None` is English.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// The voice of the pages that have no learner.
pub const NATURAL_VOICE: VoiceStyle = VoiceStyle {
    pace: VoicePace::Natural,
    loud: false,
    gap_ms: 120,
    pause_ms: 0,
    language: None,
};

#[must_use]
pub fn voice_style(age_band: AgeBand, voice_pace: VoicePace) -> VoiceStyle {
    let (loud, gap_ms, pause_ms) = match age_band {
        AgeBand::ChildYoung => (true, 450, 500),
        AgeBand::Child => (true, 350, 400),
        AgeBand::Teen | AgeBand::Adult => {
            let pause = match voice_pace {
                VoicePace::Slowest => 200,
                VoicePace::Gentle => 150,
                VoicePace::Natural => 80,
                VoicePace::Quick => 40,
            };
            (false, 120, pause)
        }
    };
    VoiceStyle {
        pace: voice_pace,
        loud,
        gap_ms,
        pause_ms,
        language: None,
    }
}

#[must_use]
pub fn pace_options(voice_pace: VoicePace, age_band: AgeBand) -> PaceOptions {
    PaceOptions {
        now: voice_pace,
        slower: step_pace(voice_pace, PaceChange::Slower, age_band) != voice_pace,
        faster: step_pace(voice_pace, PaceChange::Faster, age_band) != voice_pace,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn band(word: &str) -> AgeBand {
        match word {
            "child-young" => AgeBand::ChildYoung,
            "child" => AgeBand::Child,
            "teen" => AgeBand::Teen,
            _ => AgeBand::Adult,
        }
    }

    fn pace(value: &Value) -> VoicePace {
        VoicePace::of(value.as_str().unwrap()).unwrap()
    }

    #[test]
    fn paces_are_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-pace.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let [name, args, want] = [&case[0], &case[1], &case[2]];
            let ours = match name.as_str().unwrap() {
                "paceRange" => json!(pace_range(band(args[0].as_str().unwrap()))),
                "defaultPace" => json!(default_pace(
                    band(args[0].as_str().unwrap()),
                    args[1].as_str().unwrap(),
                    args[2].as_str()
                )),
                "clampPace" => json!(clamp_pace(
                    args[0].as_str(),
                    band(args[1].as_str().unwrap()),
                    pace(&args[2])
                )),
                "stepPace" => {
                    let change = serde_json::from_value(args[1].clone()).unwrap();
                    json!(step_pace(
                        pace(&args[0]),
                        change,
                        band(args[2].as_str().unwrap())
                    ))
                }
                "voiceStyle" => json!(voice_style(band(args[0].as_str().unwrap()), pace(&args[1]))),
                "paceOptions" => {
                    let o = pace_options(pace(&args[0]), band(args[1].as_str().unwrap()));
                    json!({ "now": o.now, "slower": o.slower, "faster": o.faster })
                }
                "natural" => json!([NATURAL_VOICE, VOICE_PACES]),
                _ => continue,
            };
            assert_eq!(&ours, want, "{line}");
            seen += 1;
        }
        assert!(seen > 260, "{seen}");
    }
}
