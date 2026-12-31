//! `src/lib/classroom/voices.ts`; unit `shared:lib/classroom#9`, note `shared-lib_classroom-9.md`.
//!
//! An allowlist, and the speech server's list too: `infra/vn-node/classroom-speech/server.py` and `fetch_models.py` name the
//! same voices. `ACCENT_LABEL` is only shown by the browser and stays in TypeScript.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Us,
    Uk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gender {
    F,
    M,
}

/// `id`: the saved id and the voice of eno's own speech server. `soniox`: the Soniox voice that speaks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice {
    pub id: &'static str,
    pub name: &'static str,
    pub accent: Accent,
    pub gender: Gender,
    /// `note: 'young-learners'`.
    pub young_learners: bool,
    pub soniox: &'static str,
}

/// What a tutor speaks with: its stock voice, and the teacher's own cloned voice at Soniox when it is in use and ready.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorVoice {
    pub stock: String,
    pub own: Option<String>,
}

/// What every voice sample says.
pub const VOICE_SAMPLE_LINE: &str =
    "Hi! I'm your teacher's AI avatar. Shall we practise some English together today?";

/// The order matters: the first voice of an accent is its default, and the first of all stands in for an unknown one.
pub static VOICES: [Voice; 9] = [
    voice("Harper", Accent::Us, Gender::F, "Grace"),
    voice("Hadley", Accent::Us, Gender::F, "Brooke"),
    voice("Trevor", Accent::Us, Gender::M, "Shane"),
    voice("Preston", Accent::Us, Gender::M, "Logan"),
    Voice {
        young_learners: true,
        ..voice("Zoey", Accent::Us, Gender::F, "Sloane")
    },
    voice("Imogen", Accent::Uk, Gender::F, "Imogen"),
    voice("Maeve", Accent::Uk, Gender::F, "Freya"),
    voice("Spencer", Accent::Uk, Gender::M, "Oliver"),
    voice("Toby", Accent::Uk, Gender::M, "Freddie"),
];

/// The mascot's own voice, in every language it speaks: not in the picker's list. `id` is what the speech server says it in when Soniox
/// cannot.
pub static MASCOT_VOICE: Voice = Voice {
    name: "eno",
    ..voice("Zoey", Accent::Uk, Gender::F, "Rina")
};

const fn voice(id: &'static str, accent: Accent, gender: Gender, soniox: &'static str) -> Voice {
    Voice {
        id,
        name: id,
        accent,
        gender,
        young_learners: false,
        soniox,
    }
}

/// The voice with exactly this id. A value that is not text has none.
#[must_use]
pub fn voice_by_id(id: &str) -> Option<&'static Voice> {
    VOICES.iter().find(|v| v.id == id)
}

/// The voice a saved id speaks with: itself, else the counterpart of the Azure voice it was before 2026-10-26.
#[must_use]
pub fn voice_for(id: &str) -> Option<&'static Voice> {
    voice_by_id(id).or_else(|| voice_by_id(legacy_azure(id)?))
}

/// Same gender and accent group as the Azure voice.
fn legacy_azure(id: &str) -> Option<&'static str> {
    Some(match id {
        "en-US-AvaMultilingualNeural" | "en-PH-RosaNeural" => "Harper",
        "en-US-AndrewMultilingualNeural" | "en-PH-JamesNeural" => "Trevor",
        "en-CA-ClaraNeural" => "Hadley",
        "en-CA-LiamNeural" => "Preston",
        "en-GB-SoniaNeural" | "en-AU-NatashaNeural" | "en-ZA-LeahNeural" => "Imogen",
        "en-GB-RyanNeural" | "en-AU-WilliamNeural" | "en-ZA-LukeNeural" => "Spencer",
        "en-IE-EmilyNeural" | "en-NZ-MollyNeural" => "Maeve",
        "en-IE-ConnorNeural" | "en-NZ-MitchellNeural" => "Toby",
        _ => return None,
    })
}

/// The voice the picker starts on, from the teacher's ISO 3166 country: British for the Commonwealth accents nearer to it,
/// American for the rest.
#[must_use]
pub fn default_voice(nationality: Option<&str>) -> &'static Voice {
    let country = js_compat::text::to_upper_case(nationality.unwrap_or_default());
    let accent = match country.as_str() {
        "GB" | "IE" | "AU" | "NZ" | "ZA" => Accent::Uk,
        _ => Accent::Us,
    };
    VOICES
        .iter()
        .find(|v| v.accent == accent)
        .unwrap_or(&VOICES[0])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn as_json(v: &Voice) -> Value {
        let mut out = json!({
            "id": v.id,
            "name": v.name,
            "accent": match v.accent { Accent::Us => "US", Accent::Uk => "UK" },
            "gender": match v.gender { Gender::F => "f", Gender::M => "m" },
            "soniox": v.soniox,
        });
        if v.young_learners {
            out["note"] = json!("young-learners");
        }
        out
    }

    /// Written by `w/shared-lib_classroom-9/oracle/voices.ts`, which runs the TypeScript.
    #[test]
    fn the_voices_are_those_of_the_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib_classroom-9-voices.jsonl");
        let mut seen = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            match case[0].as_str().unwrap() {
                "line" => assert_eq!(case[1], VOICE_SAMPLE_LINE),
                "voices" => {
                    assert_eq!(case[1], Value::Array(VOICES.iter().map(as_json).collect()));
                }
                "id" => {
                    let id = case[1].as_str().unwrap();
                    assert_eq!(case[2].as_str(), voice_by_id(id).map(|v| v.id), "{line}");
                    assert_eq!(case[3].as_str(), voice_for(id).map(|v| v.id), "{line}");
                }
                "nat" => assert_eq!(case[2], default_voice(case[1].as_str()).id, "{line}"),
                other => panic!("{other}"),
            }
            seen += 1;
        }
        assert!(seen > 300, "{seen}");
    }
}
