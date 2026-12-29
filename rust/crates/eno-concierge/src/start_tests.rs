#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Mutex;

use axum::body::Bytes;
use eno_classroom::azure_speech::{SpeechError, Stage};
use eno_classroom::session_voice::Engines;
use eno_classroom::soniox_tts::VoiceStream;
use eno_classroom::speech_local::{LocalSpeechConfig, SynthOpts};
use eno_classroom::voices::{Voice, voice_by_id};
use eno_db::BoxFuture;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::*;

/// Recorded from the TypeScript by `w/area-concierge-5/oracle/start.ts`.
const WANT: &str = include_str!("../tests/fixtures/area-concierge-5-start.json");

/// Soniox alone, which notes what it was asked.
#[derive(Default)]
struct Mouth {
    asked: Mutex<Vec<(String, String, Value)>>,
    set_up: bool,
    fails: bool,
}

impl Engines for Mouth {
    fn voice(&self, id: &str) -> &'static Voice {
        voice_by_id(id).unwrap()
    }
    fn soniox_set_up(&self) -> bool {
        self.set_up
    }
    fn box_config(&self) -> Option<LocalSpeechConfig> {
        None
    }
    fn soniox_stream<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("only whole lines")
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        let style = serde_json::to_value(style).unwrap();
        let asked = (text.to_owned(), voice.to_owned(), style);
        self.asked.lock().unwrap().push(asked);
        let fails = self.fails;
        Box::pin(async move {
            if fails {
                Err(SpeechError {
                    status: 502,
                    stage: Stage::Tts,
                })
            } else {
                Ok(Bytes::from_static(b"mp3"))
            }
        })
    }
    fn box_stream<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("no box")
    }
    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        panic!("no box")
    }
}

fn voice(set_up: bool, fails: bool) -> (std::sync::Arc<Mouth>, SessionVoice) {
    let mouth = std::sync::Arc::new(Mouth {
        set_up,
        fails,
        ..Mouth::default()
    });
    (mouth.clone(), SessionVoice::with(mouth))
}

#[tokio::test]
async fn lines_styles_and_face_as_the_typescript() {
    let want: Value = serde_json::from_str(WANT).unwrap();
    assert_eq!(
        serde_json::to_value(concierge_face()).unwrap(),
        want["face"]
    );
    for (lang, row) in SpokenLanguage::ALL
        .iter()
        .zip(want["langs"].as_array().unwrap())
    {
        assert_eq!(row["lang"], lang.code());
        assert_eq!(row["line"], opening_line(*lang));
        assert_eq!(
            row["style"],
            serde_json::to_value(style_for(*lang)).unwrap()
        );
        let (mouth, v) = voice(true, false);
        assert_eq!(audio(&v, *lang).await.as_deref(), Some("bXAz"));
        let asked = mouth.asked.lock().unwrap().clone();
        let soniox = voice_by_id(CONCIERGE_VOICE).unwrap().soniox;
        assert_eq!(
            asked,
            vec![(
                opening_line(*lang).to_owned(),
                soniox.to_owned(),
                row["style"].clone(),
            )]
        );
    }
    assert_eq!(want["opts"], json!({"busyRetry": false, "first": true}));
    assert_eq!(
        want["waitMs"],
        u64::try_from(OPENING_WAIT.as_millis()).unwrap()
    );
    assert_eq!(want["voice"], CONCIERGE_VOICE);
}

#[tokio::test]
async fn no_voice_is_none() {
    let (_, v) = voice(true, true);
    assert_eq!(audio(&v, SpokenLanguage::Vi).await, None);
    assert!(concierge_speaker(&v, SpokenLanguage::En).is_some());
    let (mouth, v) = voice(false, false);
    assert!(concierge_speaker(&v, SpokenLanguage::En).is_none());
    warm_opening(&v, SpokenLanguage::En);
    tokio::task::yield_now().await;
    assert!(mouth.asked.lock().unwrap().is_empty());
}
