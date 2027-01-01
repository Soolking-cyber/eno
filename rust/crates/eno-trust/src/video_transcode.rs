//! `src/lib/core/video-transcode.ts`; unit `area:upload#1`, note `area-upload-1.md`.
//!
//! One uploaded clip becomes one lean H.264 MP4 that every phone plays, made by an ffmpeg of our own. A listing's clip is cut at its minute;
//! a teacher's intro video that ran past its five is refused and never kept short.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    ffi::{OsStr, OsString},
    fs::{DirBuilder, OpenOptions, remove_dir_all},
    io::{self, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use axum::body::Bytes;
use eno_base::video_length::VideoUploadKind;
use eno_db::cuid;
use js_compat::number;
use regress::Regex;
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

/// What each kind of clip gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Where the output ends.
    pub cut_seconds: u32,
    /// After it the encode is killed.
    pub wall: Duration,
}

#[must_use]
pub fn transcode_plan(kind: VideoUploadKind) -> Plan {
    let wall = match kind {
        VideoUploadKind::Listing => 210,
        VideoUploadKind::TeacherIntro => 540,
    };
    Plan {
        cut_seconds: kind.cut_seconds(),
        wall: Duration::from_secs(wall),
    }
}

/// ⛔ The bytes are a stranger's: read as a local video container and as nothing else, so that a playlist in disguise reaches neither another
/// file nor the network. Input options, so they stand before `-i`.
const INPUT_GUARD: [&str; 4] = [
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm",
];
/// At most 720 wide, and both sides even: the encoder takes no odd ones.
const SCALE: &str = "scale='trunc(min(720,iw)/2)*2':-2";

#[must_use]
pub fn transcode_args(input: &Path, out: &Path, kind: VideoUploadKind) -> Vec<OsString> {
    let long = kind == VideoUploadKind::TeacherIntro;
    let intro = |args: &'static [&'static str]| if long { args } else { &[] };
    let cut = transcode_plan(kind).cut_seconds.to_string();
    // The first four threads are the filter's and the decoder's, the later ones the encoder's.
    let before = ["-nostdin", "-y"]
        .iter()
        .chain(intro(&["-filter_threads", "4", "-threads", "4"]))
        .chain(&INPUT_GUARD)
        .chain(&["-i"]);
    let encode = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "27"];
    // ⛔ The rate is set: a recording of WebKit's names one near zero, and its output would then hold a single frame.
    let rest = [
        "-r",
        "30",
        "-vf",
        SCALE,
        "-pix_fmt",
        "yuv420p",
        "-map_metadata",
        "-1",
        "-movflags",
        "+faststart",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-t",
    ];
    let after = encode
        .iter()
        .chain(intro(&[
            "-maxrate", "1000k", "-bufsize", "2000k", "-threads", "4",
        ]))
        .chain(&rest);
    let mut args: Vec<OsString> = before.map(OsString::from).collect();
    args.push(input.into());
    args.extend(after.map(OsString::from));
    args.extend([cut.into(), out.into()]);
    args
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Encoded {
    Mp4(Bytes),
    /// An intro video that ran on past its five minutes.
    TooLong,
    Failed,
}

/// A folder of its own under the system's one for temporary files, for this user alone. Gone with the value.
#[derive(Debug)]
pub struct WorkDir {
    path: PathBuf,
    op: &'static str,
}

impl WorkDir {
    /// `op` names its removal in the log.
    ///
    /// # Errors
    /// When there is no place to write.
    pub fn new(prefix: &str, op: &'static str) -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("{prefix}{}", cuid()));
        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self { path, op })
    }

    #[must_use]
    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        match remove_dir_all(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::error!(op = self.op, %error, "a temporary folder stays");
            }
            _ => {}
        }
    }
}

/// `ffmpeg`: the program, which must be executable. The input is a file, so that a clip is never whole in memory before it is encoded.
pub async fn transcode_to_mp4(ffmpeg: &Path, input: &Path, kind: VideoUploadKind) -> Encoded {
    within(ffmpeg, input, kind, transcode_plan(kind).wall).await
}

async fn within(ffmpeg: &Path, input: &Path, kind: VideoUploadKind, wall: Duration) -> Encoded {
    let dir = match WorkDir::new("xcode-", "video-transcode.rm") {
        Ok(dir) => dir,
        Err(error) => {
            tracing::error!(%error, "[transcode]");
            return Encoded::Failed;
        }
    };
    let out = dir.file("out.mp4");
    let mut command = match kind {
        VideoUploadKind::Listing => program(ffmpeg),
        // `nice` becomes ffmpeg, so the kill at the wall still meets it.
        VideoUploadKind::TeacherIntro => {
            let mut nice = program("nice");
            nice.args(["-n", "10"]).arg(ffmpeg);
            nice
        }
    };
    command.args(transcode_args(input, &out, kind));
    let code = exit_code(command, wall).await;
    if code != Some(0) {
        tracing::error!(?code, "[transcode] ffmpeg exit");
        return Encoded::Failed;
    }
    if kind == VideoUploadKind::TeacherIntro {
        let Some(seconds) = media_seconds(ffmpeg, &out).await else {
            tracing::error!("[transcode] output length unreadable");
            return Encoded::Failed;
        };
        // As long as the cut: the source ran on.
        if seconds > f64::from(transcode_plan(kind).cut_seconds) - 0.5 {
            return Encoded::TooLong;
        }
    }
    match tokio::fs::read(&out).await {
        Ok(mp4) if mp4.len() >= 1024 && mp4.get(4..8) == Some(b"ftyp") => Encoded::Mp4(mp4.into()),
        Ok(_) => {
            tracing::error!("[transcode] output not a valid mp4");
            Encoded::Failed
        }
        Err(error) => {
            tracing::error!(%error, "[transcode]");
            Encoded::Failed
        }
    }
}

/// Without our settings: the program reads a stranger's file and has no use for our keys. `PATH` is how `nice` is found.
fn program(name: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(name);
    command
        .env_clear()
        .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

/// When the memory of the container ends, the kernel ends this program and not the service, nor a photo process, which carries the same mark
/// and is smaller: an 8K clip takes some 2 GB, and the encode it loses is an outcome like any other that failed. `proc`: `/proc`, which only
/// Linux has. The mark stays when `nice` becomes ffmpeg.
fn first_to_go(proc: &Path, pid: u32) {
    let mark = proc.join(pid.to_string()).join("oom_score_adj");
    let marked = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(mark)
        .and_then(|mut file| file.write_all(b"1000"));
    match marked {
        // It has ended already.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "[transcode] an encode without its mark"),
        Ok(()) => {}
    }
}

/// None when it did not start or was killed.
async fn exit_code(mut command: Command, wall: Duration) -> Option<i32> {
    let mut child = command.spawn().ok()?;
    if let Some(pid) = child.id() {
        first_to_go(Path::new("/proc"), pid);
    }
    if let Ok(ended) = timeout(wall, child.wait()).await {
        return ended.ok()?.code();
    }
    if let Err(error) = child.kill().await {
        tracing::error!(%error, "[transcode] kill");
    }
    None
}

/// The length of our own output, from the `Duration:` that ffmpeg prints of its header. ⚠️ Not for an upload: the header of a WebKit recording
/// names 7,158,338 seconds for a minute.
async fn media_seconds(ffmpeg: &Path, path: &Path) -> Option<f64> {
    const MOST: usize = 65_536;
    let mut command = program(ffmpeg);
    command
        .args(["-hide_banner", "-nostdin"])
        .args(INPUT_GUARD)
        .arg("-i")
        .arg(path)
        .stderr(Stdio::piped());
    let mut child = command.spawn().ok()?;
    let mut said = Vec::new();
    let listen = async {
        let mut words = child.stderr.take()?;
        let mut some = vec![0; 8192];
        while let Ok(size @ 1..) = words.read(&mut some).await {
            if said.len() < MOST {
                said.extend_from_slice(&some[..size]);
            }
        }
        // Its exit code says nothing: without an output it is always an error.
        child.wait().await.ok()
    };
    if timeout(Duration::from_secs(15), listen).await.is_err() {
        // What it said before counts all the same.
        if let Err(error) = child.kill().await {
            tracing::error!(%error, "[transcode] kill");
        }
    }
    duration(&said)
}

/// The first one; each byte is a character.
fn duration(said: &[u8]) -> Option<f64> {
    let said: String = said.iter().copied().map(char::from).collect();
    let pattern = Regex::new(r"Duration: (\d+):(\d+):(\d+(?:\.\d+)?)").ok()?;
    let found = pattern.find(&said)?;
    let number = |group| Some(number::from_text(&said[found.group(group)?]));
    Some(number(1)? * 3600.0 + number(2)? * 60.0 + number(3)?)
}

#[cfg(test)]
#[path = "video_transcode_tests.rs"]
mod tests;
