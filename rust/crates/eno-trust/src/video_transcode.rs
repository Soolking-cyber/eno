//! `src/lib/core/video-transcode.ts`; unit `area:upload#1`, note `area-upload-1.md`.

use axum::body::Bytes;
use eno_base::video_length::VideoUploadKind;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Plan {
    pub cut_seconds: u32,
    pub wall: Duration,
}

pub fn transcode_plan(kind: VideoUploadKind) -> Plan {
    todo!()
}

pub fn transcode_args(
    input: &std::path::Path,
    out: &std::path::Path,
    kind: VideoUploadKind,
) -> Vec<std::ffi::OsString> {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Encoded {
    Mp4(Bytes),
    TooLong,
    Failed,
}

pub async fn transcode_to_mp4(
    ffmpeg: &std::path::Path,
    input: &std::path::Path,
    kind: VideoUploadKind,
) -> Encoded {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Running {
        started_at: i64,
        token: Option<String>,
    },
    Done {
        url: String,
        fallback: bool,
    },
    Failed {
        too_long: bool,
    },
}
