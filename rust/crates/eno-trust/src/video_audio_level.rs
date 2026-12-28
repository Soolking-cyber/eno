//! `src/lib/core/video-audio-level.ts`; unit `area:cron-video-reupload-ask#1`, note `area-cron-video-reupload-ask-1.md`.

use crate::emails_business_verification::RenderedEmail;
use eno_base::edition::Edition;
use eno_fetch::Fetch;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Locale2 {}

pub const SILENT_MEAN_DB: f64 = -80.0;

#[derive(Clone, Debug, PartialEq)]
pub enum ClipAudioLevel {
    NoAudio,
    Audio { mean_db: f64 },
}

pub fn is_storage_video_url(url: &str) -> bool {
    todo!()
}

pub fn parse_volumedetect(code: i32, stderr: &str) -> Option<ClipAudioLevel> {
    todo!()
}

pub async fn clip_audio_level(
    fetch: &Fetch,
    ffmpeg: &std::path::Path,
    url: &str,
) -> Option<ClipAudioLevel> {
    todo!()
}

pub fn video_reupload_path(listing_id: &str, teacher: bool) -> String {
    todo!()
}

pub fn video_reupload_body(l: Locale2) -> String {
    todo!()
}

pub fn render_video_reupload_ask(
    ed: Edition,
    origin: &str,
    site: &str,
    name: Option<&str>,
    l: Locale2,
    path: &str,
) -> RenderedEmail {
    todo!()
}
