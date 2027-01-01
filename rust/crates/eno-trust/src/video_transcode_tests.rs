#![allow(clippy::unwrap_used, clippy::panic)]

use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

const SCRIPT: &str = include_str!("../tests/fixtures/area-upload-1-ffmpeg.sh");
const KINDS: [VideoUploadKind; 2] = [VideoUploadKind::Listing, VideoUploadKind::TeacherIntro];

/// `oracle/lib.ts`
fn recorded() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/area-upload-1.json")).unwrap()
}

/// The stand-in for ffmpeg in a folder of its own.
fn stand_in() -> (WorkDir, PathBuf) {
    let dir = WorkDir::new("xt-", "test").unwrap();
    let ffmpeg = dir.file("ffmpeg");
    fs::write(&ffmpeg, SCRIPT).unwrap();
    fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, ffmpeg)
}

#[test]
fn plans_and_arguments_as_in_typescript() {
    let recorded = recorded();
    for (kind, args) in KINDS.into_iter().zip(recorded["args"].as_array().unwrap()) {
        let plan = transcode_plan(kind);
        let theirs = &recorded["plan"][kind.as_str()];
        assert_eq!(theirs["cutSeconds"], plan.cut_seconds);
        assert_eq!(
            theirs["wallMs"].as_u64().map(Duration::from_millis),
            Some(plan.wall)
        );
        let ours = transcode_args(Path::new("/tmp/a b/in"), Path::new("/tmp/ọ/out.mp4"), kind);
        let ours: Vec<_> = ours.iter().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(&json!(ours), args);
    }
}

#[tokio::test]
async fn an_encode_ends_as_in_typescript() {
    let (dir, ffmpeg) = stand_in();
    let input = dir.file("in");
    let mut count = 0;
    for run in recorded()["runs"].as_array().unwrap() {
        let kind = VideoUploadKind::parse(run[0].as_str().unwrap()).unwrap();
        let says = run[1].as_str().unwrap().chars();
        let mut says: Vec<u8> = says.map(|c| u8::try_from(c).unwrap()).collect();
        says.push(b'\n');
        fs::write(&input, says).unwrap();
        let ours = match transcode_to_mp4(&ffmpeg, &input, kind).await {
            Encoded::Failed => json!("failed"),
            Encoded::TooLong => json!("too_long"),
            Encoded::Mp4(mp4) => {
                let sha = Sha256::digest(&mp4);
                let sha: String = sha.iter().map(|b| format!("{b:02x}")).collect();
                json!({ "bytes": mp4.len(), "sha": sha })
            }
        };
        assert_eq!(ours, run[2], "{run}");
        count += 1;
    }
    assert_eq!(count, 70);
}

/// The kill meets the encoder also behind `nice`.
#[tokio::test]
async fn an_encode_is_killed_at_its_wall() {
    let (dir, ffmpeg) = stand_in();
    let (input, mark) = (dir.file("in"), dir.file("mark"));
    fs::write(&input, "sleep 60\n").unwrap();
    for kind in KINDS {
        let began = Instant::now();
        let got = within(&ffmpeg, &input, kind, Duration::from_millis(400)).await;
        assert_eq!(got, Encoded::Failed);
        assert!(began.elapsed() < Duration::from_secs(20));
    }
    // One whose caller went away dies with it.
    let script = format!("#!/bin/sh\nsleep 1\ntouch '{}'\n", mark.display());
    fs::write(&ffmpeg, script).unwrap();
    let left = within(&ffmpeg, &input, KINDS[1], Duration::from_secs(60));
    assert!(timeout(Duration::from_millis(200), left).await.is_err());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!mark.exists());
}

#[tokio::test]
async fn without_a_program_or_with_our_settings() {
    let (dir, ffmpeg) = stand_in();
    let input = dir.file("in");
    fs::write(&input, "mp4 2000 Duration: 00:00:01\n").unwrap();
    for kind in KINDS {
        let none = transcode_to_mp4(&dir.file("none"), &input, kind).await;
        assert_eq!(none, Encoded::Failed);
    }
    // ⛔ The program sees none of our settings.
    let seen = dir.file("seen");
    fs::write(&ffmpeg, format!("#!/bin/sh\nenv >'{}'\n", seen.display())).unwrap();
    assert!(std::env::vars_os().count() > 3);
    transcode_to_mp4(&ffmpeg, &input, KINDS[0]).await;
    let seen = fs::read_to_string(seen).unwrap();
    let names: Vec<_> = seen.lines().filter_map(|l| l.split('=').next()).collect();
    assert!(names.contains(&"PATH"));
    let of_the_shell = [
        "PATH",
        "PWD",
        "SHLVL",
        "_",
        "OLDPWD",
        "__CF_USER_TEXT_ENCODING",
    ];
    assert!(names.iter().all(|n| of_the_shell.contains(n)), "{names:?}");
}

#[test]
fn an_encode_is_marked_as_the_first_to_go() {
    let dir = WorkDir::new("xt-", "test").unwrap();
    let own = dir.file("77");
    fs::create_dir(&own).unwrap();
    let mark = own.join("oom_score_adj");
    fs::write(&mark, "0\n").unwrap();
    first_to_go(&dir.file(""), 77);
    assert_eq!(fs::read_to_string(mark).unwrap(), "1000");
    // One that has ended already: nothing is written, and nothing fails.
    first_to_go(&dir.file(""), 78);
    assert!(!dir.file("78").exists());
}

/// Behind `nice` too: the mark stays when one program becomes another.
#[tokio::test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs the /proc of Linux")]
async fn a_running_encode_carries_its_mark() {
    let (dir, ffmpeg) = stand_in();
    let (input, seen) = (dir.file("in"), dir.file("seen"));
    fs::write(&input, "").unwrap();
    let script = format!(
        "#!/bin/sh\nfor _ in 1 2 3 4 5 6 7 8 9 10; do\n  read -r mark </proc/$$/oom_score_adj\n  [ \"$mark\" = 1000 ] && break\n  sleep 0.2\ndone\necho \"$mark\" >>'{}'\n",
        seen.display()
    );
    fs::write(&ffmpeg, script).unwrap();
    for kind in KINDS {
        transcode_to_mp4(&ffmpeg, &input, kind).await;
    }
    let seen = fs::read_to_string(seen).unwrap();
    assert!(seen.starts_with("1000\n1000\n"), "{seen}");
}

#[test]
fn a_folder_goes_with_its_value() {
    let dir = WorkDir::new("xt-", "test").unwrap();
    let path = dir.file("");
    fs::write(dir.file("in"), "x").unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(dir);
    assert!(!path.exists());
}

/// `AREA_UPLOAD_1_FFMPEG` is a real one. The clips are drawn by it.
#[tokio::test]
#[ignore = "needs an ffmpeg"]
async fn a_real_ffmpeg_takes_our_arguments() {
    let [listing, intro] = KINDS;
    let ffmpeg = PathBuf::from(std::env::var_os("AREA_UPLOAD_1_FFMPEG").unwrap());
    let dir = WorkDir::new("xt-", "test").unwrap();
    let draw = async |name: &str, seconds: &str, format: &str| {
        let out = dir.file(name);
        let mut command = program(&ffmpeg);
        command.args(["-nostdin", "-y", "-f", "lavfi", "-i"]);
        // Wider than ours may be, and odd.
        command
            .arg("testsrc=size=1001x51:rate=5")
            .args(["-f", "lavfi", "-i", "sine"]);
        command
            .args(["-t", seconds, "-pix_fmt", "yuv444p", "-f", format])
            .arg(&out);
        assert_eq!(exit_code(command, Duration::from_secs(120)).await, Some(0));
        out
    };
    let length = async |mp4: &Bytes| {
        let out = dir.file("ours.mp4");
        fs::write(&out, mp4).unwrap();
        media_seconds(&ffmpeg, &out).await.unwrap()
    };
    let short = draw("short", "2", "matroska").await;
    for kind in KINDS {
        let Encoded::Mp4(mp4) = transcode_to_mp4(&ffmpeg, &short, kind).await else {
            panic!("{kind:?}");
        };
        let seconds = length(&mp4).await;
        assert!((1.9..2.3).contains(&seconds), "{kind:?} {seconds}");
    }
    // A listing's clip is cut, an intro that ran on is refused.
    let long = draw("long", "340", "mp4").await;
    let Encoded::Mp4(mp4) = transcode_to_mp4(&ffmpeg, &long, listing).await else {
        panic!("not cut");
    };
    let (seconds, cut) = (length(&mp4).await, transcode_plan(listing).cut_seconds);
    assert!((seconds - f64::from(cut)).abs() < 0.5, "{seconds}");
    let got = transcode_to_mp4(&ffmpeg, &long, intro).await;
    assert!(matches!(got, Encoded::TooLong));
    // ⛔ A playlist that names a clip beside it, though ffmpeg could play it.
    let list = dir.file("list");
    fs::write(&list, "ffconcat version 1.0\nfile short.ts\n").unwrap();
    draw("short.ts", "2", "mpegts").await;
    let mut open = program(&ffmpeg);
    open.args(["-nostdin", "-i"]).arg(&list);
    open.args(["-f", "null", "-"]);
    assert_eq!(exit_code(open, Duration::from_secs(60)).await, Some(0));
    for kind in KINDS {
        assert_eq!(
            transcode_to_mp4(&ffmpeg, &list, kind).await,
            Encoded::Failed
        );
    }
}
