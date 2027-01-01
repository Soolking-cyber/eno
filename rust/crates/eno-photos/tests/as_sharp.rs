//! The photo process against sharp, step by step and byte by byte, and what it does when a photo breaks it.
//!
//! Needs the program (`ENO_PHOTO_HELPER`) and the recording of `photo-helper/compare/record.mjs` (`ENO_PHOTO_CASES`), made on the same
//! machine; the `photo` job of rust.yml has both. Without them these tests say so and pass.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, fs};

use eno_photos::{PhotoError, Photos, Picture};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Case {
    picture: String,
    file: String,
    step: String,
    error: Option<String>,
    value: Option<Value>,
    made: Option<String>,
    size: Option<(u32, u32, u32)>,
}

#[derive(Debug, PartialEq)]
enum Made {
    Value(Value),
    Picture(Picture),
    Bytes(Vec<u8>),
}

fn given(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os(name).map(PathBuf::from);
    if path.is_none() {
        eprintln!("{name} is not set: nothing was tested");
    }
    path
}

async fn ask(
    photos: &Photos,
    step: &str,
    photo: &[u8],
    size: (u32, u32),
) -> Result<Made, PhotoError> {
    let header = |probe: eno_photos::Probe| {
        Made::Value(json!({
            "format": probe.format, "width": probe.width, "height": probe.height,
            "pages": probe.pages, "orientation": probe.orientation,
        }))
    };
    let (w, h) = size;
    let fifth = (w.div_ceil(5), h.div_ceil(5));
    let svg = String::from_utf8_lossy(photo);
    Ok(match step {
        "probe" => header(photos.probe(photo).await?),
        "probe_document" => header(photos.probe_document(photo).await?),
        "entropy" => Made::Value(json!(photos.entropy(photo).await?.to_string())),
        "grey_9_by_8" => Made::Bytes(photos.grey_9_by_8(photo).await?),
        "thumbnail_64" => Made::Picture(photos.thumbnail_64(photo).await?),
        "on_white" => Made::Picture(photos.on_white(photo, 1600, 1600).await?),
        "small_webp" => Made::Bytes(photos.small_webp(photo, 2000, 85).await?),
        "small_jpeg_512" => Made::Bytes(photos.small_jpeg(photo, 512).await?),
        "small_jpeg_640" => Made::Bytes(photos.small_jpeg(photo, 640).await?),
        "for_check" => Made::Picture(photos.for_check(photo).await?),
        "cut_to" => Made::Bytes(photos.cut_to(photo, 1080, 1920).await?),
        "cut_wide" => Made::Bytes(photos.cut_to(photo, 700, 200).await?),
        "webp_within" => Made::Bytes(photos.webp_within(photo, (1080, 1920), 80).await?),
        "webp_within_720" => Made::Bytes(photos.webp_within(photo, (720, 1280), 35).await?),
        "webp_within_288" => Made::Bytes(photos.webp_within(photo, (288, 512), 72).await?),
        "jpeg_within" => Made::Bytes(photos.jpeg_within(photo, (432, 768), 82).await?),
        "for_import" => Made::Bytes(photos.for_import(photo).await?),
        "document" => Made::Picture(photos.document(photo, (2400, 2400), false, 90).await?),
        "document_framed" => Made::Picture(photos.document(photo, (800, 1200), true, 90).await?),
        "logo_96" => Made::Bytes(photos.logo(&svg, 96).await?),
        "logo_7" => Made::Bytes(photos.logo(&svg, 7).await?),
        "grey" => {
            let at = (w - fifth.0, h - fifth.1);
            Made::Bytes(photos.grey(photo, at, fifth).await?)
        }
        "grey_outside" => Made::Bytes(photos.grey(photo, (w, h), (5, 5)).await?),
        "webp" => Made::Bytes(photos.webp(photo, 82).await?),
        "document_again" => Made::Picture(photos.document_again(photo, None, 84).await?),
        "document_again_smaller" => {
            Made::Picture(photos.document_again(photo, Some(500), 72).await?)
        }
        other => panic!("no step {other}"),
    })
}

/// Width and height of a PNG.
fn png_size(png: &[u8]) -> (u32, u32) {
    let side = |at: usize| {
        let side = png.get(at..at + 4).map(|b| b.try_into().unwrap());
        side.map_or(0, u32::from_be_bytes)
    };
    (side(16), side(20))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_step_gives_what_sharp_gives() {
    let (Some(program), Some(folder)) = (given("ENO_PHOTO_HELPER"), given("ENO_PHOTO_CASES"))
    else {
        return;
    };
    let photos = Photos::at(program);
    let read = |file: &str| fs::read(folder.join(file)).unwrap();
    let cases: Vec<Case> = serde_json::from_slice(&read("cases.json")).unwrap();
    assert!(cases.len() > 1000, "{}", cases.len());

    let (mut wrong, mut other_text) = (Vec::new(), BTreeMap::new());
    let (mut same, mut refused) = (0, 0);
    for case in &cases {
        let photo = read(&case.file);
        let got = ask(&photos, &case.step, &photo, png_size(&photo)).await;
        // A logo is text; what is none never reaches the process unchanged.
        if case.step.starts_with("logo") && std::str::from_utf8(&photo).is_err() {
            continue;
        }
        let name = format!("{} of {}", case.step, case.picture);
        match (got, &case.error) {
            (Err(PhotoError::Refused(text)), Some(theirs)) => {
                refused += 1;
                // What follows the first line says how often sharp's threads ran into the same damage.
                let first = |text: &str| text.lines().next().map(|line| line.trim().to_owned());
                if first(&text) != first(theirs) {
                    other_text.insert(name, (text, theirs));
                }
            }
            (Err(PhotoError::Unavailable(fault)), _) => {
                wrong.push(format!("{name}: not a word about the photo, {fault}"));
            }
            // Our own rule: sharp enlarges a line until it fills a room, however many pixels that takes.
            (Err(PhotoError::Refused(text)), None)
                if text == "Enlarged image exceeds pixel limit"
                    && name == "cut_to of jpeg-thin.jpg" =>
            {
                refused += 1;
            }
            (Err(text), None) => wrong.push(format!("{name}: refused, {text}")),
            (Ok(_), Some(theirs)) => wrong.push(format!("{name}: sharp refuses it, {theirs}")),
            (Ok(Made::Value(value)), None) => {
                if Some(&value) == case.value.as_ref() {
                    same += 1;
                } else {
                    wrong.push(format!("{name}: {value}, sharp has {:?}", case.value));
                }
            }
            (Ok(Made::Bytes(bytes)), None) => {
                if bytes == read(case.made.as_ref().unwrap()) {
                    same += 1;
                } else {
                    wrong.push(format!("{name}: other bytes"));
                }
            }
            (Ok(Made::Picture(made)), None) => {
                let size = (made.width, made.height, made.channels);
                if Some(size) != case.size {
                    wrong.push(format!("{name}: {size:?}, sharp has {:?}", case.size));
                } else if made.bytes == read(case.made.as_ref().unwrap()) {
                    same += 1;
                } else {
                    wrong.push(format!("{name}: other bytes"));
                }
            }
        }
    }
    println!(
        "{same} steps with the same bytes, {refused} refused by both, {} with another text",
        other_text.len()
    );
    for (name, (ours, theirs)) in other_text {
        println!("  {name}\n    {ours:?}\n    {theirs:?}");
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[tokio::test]
async fn a_program_that_fails_is_an_error() {
    for (program, why) in [
        ("/nowhere/eno-photo", "start: "),
        ("/bin/ls", ""),
        ("/usr/bin/false", ""),
        ("/usr/bin/true", "no head"),
        ("/usr/bin/yes", "a longer answer than any picture"),
        // Says the job itself.
        ("/bin/cat", "unknown variant"),
    ] {
        let program = Path::new(program).to_owned();
        let failed = Photos::at(program.clone()).probe(b"photo").await;
        let failed = failed.expect_err("no answer can come of it");
        let PhotoError::Unavailable(failed) = failed else {
            panic!("{}: called a bad photo", program.display())
        };
        assert!(failed.contains(why), "{}: {failed}", program.display());
    }
}
