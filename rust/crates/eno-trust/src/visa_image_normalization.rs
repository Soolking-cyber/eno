//! `src/lib/visa/image-normalization.ts`: an upload becomes one JPEG below the 2 MB of the official form. Identity photos go this way too.
//!
//! Which picture is accepted, which steps it goes through and what the report says are decided here. The pixels are the work of the photo
//! process (crate `eno-photos`), behind [`Pixels`].

use std::future::Future;

use eno_photos::{PhotoError, Photos, Picture};
use serde::Serialize;

/// Stamped into every stored report. ⚠️ Changes with the rules, not with the file.
pub const VISA_IMAGE_RULES_VERSION: &str = "evisa-images-2026-08-19";
pub const MAX_INTAKE_BYTES: usize = 25 * 1024 * 1024;
/// A picture may have this many pixels before anybody decodes it.
pub const MAX_INTAKE_PIXELS: u64 = 40_000_000;

/// The result must be smaller than this.
const OFFICIAL_MAX_BYTES: usize = 1_900_000;
const FIRST_QUALITY: u8 = 90;
const QUALITY_STEP: u8 = 6;
/// Above this there is one more step down, so the lowest quality is 54.
const LOW_QUALITY: u8 = 58;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VisaImageKind {
    Portrait,
    Passport,
    Supporting,
}

/// The shorter and the longer edge in pixels, whichever way the picture lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edges {
    pub short: u32,
    pub long: u32,
}

impl Edges {
    fn of(width: u32, height: u32) -> Self {
        Self {
            short: width.min(height),
            long: width.max(height),
        }
    }
}

impl VisaImageKind {
    /// `VISA_MIN_DIMENSIONS`: the smallest upload that is accepted, and where shrinking stops.
    #[must_use]
    pub fn min_dimensions(self) -> Edges {
        let (short, long) = match self {
            Self::Portrait => (240, 320),
            Self::Passport => (320, 480),
            Self::Supporting => (120, 120),
        };
        Edges { short, long }
    }

    fn target(self) -> Target {
        match self {
            Self::Portrait => Target::Fill {
                width: 800,
                height: 1200,
            },
            Self::Passport | Self::Supporting => Target::Within(2400),
        }
    }
}

/// What a header says, as `metadata()` of sharp: sizes before the turn that `orientation` asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// The name sharp uses: `jpeg`, `png`, `webp`, `heif`…
    pub format: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pages: Option<u32>,
    /// EXIF, 1 to 8.
    pub orientation: Option<u32>,
}

/// The size of the first JPEG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Exactly this size: the whole picture in the middle, enlarged if need be, white around it (`fit: 'contain'`).
    Fill { width: u32, height: u32 },
    /// Neither edge longer than this, never enlarged (`fit: 'inside'`).
    Within(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jpeg {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The photo process. Every JPEG is made as sharp makes it with `mozjpeg: true` and `chromaSubsampling: '4:4:4'`: three channels of sRGB,
/// without metadata and colour profile. ⚠️ The colours are converted before the profile goes: Display P3 (every iPhone), CMYK (also without a
/// profile) and grey become sRGB; dropping the profile alone stores wrong colours. An implementation must pass `keeps_the_colours` in the
/// tests below. An upload has at most [`MAX_INTAKE_PIXELS`] pixels, and any fault in it is an error (`failOn: 'error'`). An error is the text
/// of the library.
pub trait Pixels: Sync {
    fn probe(&self, upload: &[u8]) -> impl Future<Output = Result<Probe, PhotoError>> + Send;

    /// Turns the upload as its EXIF says, puts it on white, resizes it.
    fn first_jpeg(
        &self,
        upload: &[u8],
        target: Target,
        quality: u8,
    ) -> impl Future<Output = Result<Jpeg, PhotoError>> + Send;

    /// The same JPEG once more, with no edge longer than `within`.
    fn again(
        &self,
        jpeg: &[u8],
        within: Option<u32>,
        quality: u8,
    ) -> impl Future<Output = Result<Jpeg, PhotoError>> + Send;
}

impl From<Picture> for Jpeg {
    fn from(made: Picture) -> Self {
        Self {
            bytes: made.bytes,
            width: made.width,
            height: made.height,
        }
    }
}

impl Pixels for Photos {
    async fn probe(&self, upload: &[u8]) -> Result<Probe, PhotoError> {
        let probe = self.probe_document(upload).await?;
        Ok(Probe {
            format: Some(probe.format),
            width: Some(probe.width),
            height: Some(probe.height),
            pages: probe.pages,
            orientation: probe.orientation,
        })
    }

    async fn first_jpeg(
        &self,
        upload: &[u8],
        target: Target,
        quality: u8,
    ) -> Result<Jpeg, PhotoError> {
        let (size, framed) = match target {
            Target::Fill { width, height } => ((width, height), true),
            Target::Within(edge) => ((edge, edge), false),
        };
        Ok(self.document(upload, size, framed, quality).await?.into())
    }

    async fn again(
        &self,
        jpeg: &[u8],
        within: Option<u32>,
        quality: u8,
    ) -> Result<Jpeg, PhotoError> {
        Ok(self.document_again(jpeg, within, quality).await?.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// One of the codes that callers know.
    Refused(&'static str),
    /// The header was fine and the pixels were not: the library's own text, as the TypeScript lets it through.
    Pixels(String),
    /// Nothing is known about the picture: the photo process is out of reach. ⛔ Never told as a fault of the picture.
    Unavailable(String),
}

impl From<PhotoError> for ImageError {
    fn from(error: PhotoError) -> Self {
        match error {
            PhotoError::Refused(text) => Self::Pixels(text),
            PhotoError::Unavailable(fault) => Self::Unavailable(fault),
        }
    }
}

impl ImageError {
    /// The `message` of the TypeScript error.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Refused(code) => code,
            Self::Pixels(text) | Self::Unavailable(text) => text,
        }
    }
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ImageError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageFacts {
    pub format: String,
    pub size_bytes: usize,
    pub width: u32,
    pub height: u32,
}

/// Always true: a picture that fails one of them has no report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TechnicalChecks {
    pub decoded: bool,
    pub single_image: bool,
    pub minimum_resolution: bool,
    pub jpeg: bool,
    pub below_two_megabytes: bool,
}

/// Stored as `validation_report`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageReport {
    pub version: &'static str,
    pub kind: VisaImageKind,
    /// Always empty.
    pub issues: Vec<String>,
    pub corrections: Vec<&'static str>,
    /// The upload, its size after the turn.
    pub source: ImageFacts,
    pub normalized: ImageFacts,
    pub technical_checks: TechnicalChecks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Normalized {
    pub output: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub report: ImageReport,
}

fn too_big(jpeg: &Jpeg) -> bool {
    jpeg.bytes.len() >= OFFICIAL_MAX_BYTES
}

/// Makes the JPEG that is stored, or says why not.
///
/// # Errors
/// [`ImageError::Refused`] with `image_size_invalid`, `image_decode_failed`, `image_dimensions_invalid`, `portrait_resolution_too_low`,
/// `passport_resolution_too_low` or `image_official_limit_failed`; [`ImageError::Pixels`] when an encoding step fails;
/// [`ImageError::Unavailable`] when the photo process is out of reach.
pub async fn normalize_visa_image(
    pixels: &impl Pixels,
    input: &[u8],
    kind: VisaImageKind,
) -> Result<Normalized, ImageError> {
    const NO_DIMENSIONS: ImageError = ImageError::Refused("image_dimensions_invalid");
    if input.is_empty() || input.len() > MAX_INTAKE_BYTES {
        return Err(ImageError::Refused("image_size_invalid"));
    }
    let probe = PhotoError::or_refused(pixels.probe(input).await)?
        .ok_or(ImageError::Refused("image_decode_failed"))?;
    let count = u64::from(probe.width.unwrap_or(0)) * u64::from(probe.height.unwrap_or(0));
    if count > MAX_INTAKE_PIXELS {
        return Err(ImageError::Refused("image_decode_failed"));
    }
    let size = |edge: Option<u32>| edge.filter(|e| *e > 0).ok_or(NO_DIMENSIONS);
    let (mut width, mut height) = (size(probe.width)?, size(probe.height)?);
    if probe.pages.unwrap_or(1) > 1 {
        return Err(NO_DIMENSIONS);
    }
    let orientation = probe.orientation.unwrap_or(1);
    if (5..=8).contains(&orientation) {
        (width, height) = (height, width);
    }
    let (edges, floor) = (Edges::of(width, height), kind.min_dimensions());
    if edges.short < floor.short || edges.long < floor.long {
        return Err(match kind {
            VisaImageKind::Portrait => ImageError::Refused("portrait_resolution_too_low"),
            VisaImageKind::Passport => ImageError::Refused("passport_resolution_too_low"),
            VisaImageKind::Supporting => NO_DIMENSIONS,
        });
    }

    let mut corrections = vec![
        "converted_to_jpeg",
        "removed_embedded_metadata",
        "white_background_applied",
    ];
    if orientation > 1 {
        corrections.push("orientation_corrected");
    }
    let target = kind.target();
    let resized = match target {
        Target::Fill { .. } => {
            corrections.push("formatted_to_4x6_portrait");
            true
        }
        Target::Within(most) => edges.long > most,
    };
    if resized {
        corrections.push("resized_for_official_upload");
    }

    let mut quality = FIRST_QUALITY;
    let mut jpeg = pixels.first_jpeg(input, target, quality).await?;
    while too_big(&jpeg) && quality > LOW_QUALITY {
        quality -= QUALITY_STEP;
        jpeg = pixels.again(&jpeg.bytes, None, quality).await?;
    }
    if too_big(&jpeg) {
        while too_big(&jpeg) {
            let Some(within) = one_step_smaller(Edges::of(jpeg.width, jpeg.height), floor) else {
                return Err(ImageError::Refused("image_official_limit_failed"));
            };
            jpeg = pixels.again(&jpeg.bytes, Some(within), quality).await?;
        }
        corrections.push("downscaled_for_official_limit");
    }
    if input.len() >= OFFICIAL_MAX_BYTES || quality < FIRST_QUALITY {
        corrections.push("compressed_below_2mb");
    }

    Ok(Normalized {
        width: jpeg.width,
        height: jpeg.height,
        report: ImageReport {
            version: VISA_IMAGE_RULES_VERSION,
            kind,
            issues: Vec::new(),
            corrections,
            source: ImageFacts {
                format: probe
                    .format
                    .filter(|f| !f.is_empty())
                    .unwrap_or_else(|| "unknown".to_owned()),
                size_bytes: input.len(),
                width,
                height,
            },
            normalized: ImageFacts {
                format: "jpeg".to_owned(),
                size_bytes: jpeg.bytes.len(),
                width: jpeg.width,
                height: jpeg.height,
            },
            technical_checks: TechnicalChecks {
                decoded: true,
                single_image: true,
                minimum_resolution: true,
                jpeg: true,
                below_two_megabytes: true,
            },
        },
        output: jpeg.bytes,
    })
}

/// The next longer edge: a fifth less, or as much less as leaves both edges on their floor. Rounded up, so no edge ends a pixel below it.
/// `None` when the picture cannot get smaller.
fn one_step_smaller(now: Edges, floor: Edges) -> Option<u32> {
    if now.short <= floor.short || now.long <= floor.long {
        return None;
    }
    let long = f64::from(now.long);
    let scale = 0.8_f64
        .max(f64::from(floor.short) / f64::from(now.short))
        .max(f64::from(floor.long) / long);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the scale is between 0.8 and 1"
    )]
    let next = ((long * scale).ceil() as u32).max(floor.long);
    (next < now.long).then_some(next)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::{Value, json, value::RawValue};
    use std::sync::{Mutex, PoisonError};

    /// One run of `image-normalization.ts`: the calls it made to sharp, what sharp answered, and what came out. In the last ten
    /// runs it is the real sharp, before them one that answers from a script.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        kind: String,
        input_length: usize,
        meta: Option<Meta>,
        outs: Vec<Out>,
        calls: Vec<Value>,
        answer: Box<RawValue>,
    }

    #[derive(Deserialize)]
    struct Meta {
        throws: Option<String>,
        format: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        pages: Option<u32>,
        orientation: Option<u32>,
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Out {
        Made {
            length: usize,
            width: u32,
            height: u32,
        },
        Threw {
            throws: String,
        },
    }

    struct Replay<'a> {
        case: &'a Case,
        calls: Mutex<Vec<Value>>,
    }

    impl Replay<'_> {
        fn made(&self, call: Value) -> Result<Jpeg, PhotoError> {
            let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
            calls.push(call);
            match &self.case.outs[calls.len() - 2] {
                Out::Made {
                    length,
                    width,
                    height,
                } => Ok(Jpeg {
                    bytes: vec![0; *length],
                    width: *width,
                    height: *height,
                }),
                Out::Threw { throws } => Err(PhotoError::refused(throws.clone())),
            }
        }
    }

    impl Pixels for Replay<'_> {
        async fn probe(&self, upload: &[u8]) -> Result<Probe, PhotoError> {
            assert_eq!(upload.len(), self.case.input_length);
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(json!(["probe"]));
            let meta = self.case.meta.as_ref();
            let meta = meta.ok_or_else(|| PhotoError::refused("unreadable"))?;
            match &meta.throws {
                Some(text) => Err(PhotoError::refused(text.clone())),
                None => Ok(Probe {
                    format: meta.format.clone(),
                    width: meta.width,
                    height: meta.height,
                    pages: meta.pages,
                    orientation: meta.orientation,
                }),
            }
        }

        async fn first_jpeg(
            &self,
            upload: &[u8],
            target: Target,
            quality: u8,
        ) -> Result<Jpeg, PhotoError> {
            assert_eq!(upload.len(), self.case.input_length);
            self.made(match target {
                Target::Fill { width, height } => {
                    json!(["first", width, height, "contain", true, quality])
                }
                Target::Within(most) => json!(["first", most, most, "inside", false, quality]),
            })
        }

        async fn again(
            &self,
            jpeg: &[u8],
            within: Option<u32>,
            quality: u8,
        ) -> Result<Jpeg, PhotoError> {
            let before = self
                .calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len()
                - 2;
            assert!(
                matches!(self.case.outs[before], Out::Made { length, .. } if length == jpeg.len())
            );
            self.made(json!(["again", within, quality]))
        }
    }

    #[tokio::test]
    async fn every_run_of_the_typescript_makes_the_same_calls_and_the_same_report() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib_visa-4.json")).unwrap();
        assert!(cases.len() > 90);
        for (i, case) in cases.iter().enumerate() {
            let kind = match case.kind.as_str() {
                "portrait" => VisaImageKind::Portrait,
                "passport" => VisaImageKind::Passport,
                _ => VisaImageKind::Supporting,
            };
            let replay = Replay {
                case,
                calls: Mutex::new(Vec::new()),
            };
            let input = vec![0; case.input_length];
            let answer = match normalize_visa_image(&replay, &input, kind).await {
                Ok(n) => format!(
                    r#"{{"outLength":{},"width":{},"height":{},"report":{}}}"#,
                    n.output.len(),
                    n.width,
                    n.height,
                    serde_json::to_string(&n.report).unwrap()
                ),
                Err(e) => json!({ "error": e.message() }).to_string(),
            };
            assert_eq!(answer, case.answer.get(), "run {i}");
            let calls = replay.calls.into_inner().unwrap();
            assert_eq!(calls, case.calls, "run {i}");
        }
    }

    #[tokio::test]
    async fn too_many_pixels_are_refused_before_they_are_decoded() {
        let case = |height: u32, outs: Value| {
            let meta = json!({ "format": "png", "width": 8000, "height": height });
            let calls = json!([]);
            let answer = json!({});
            json!({ "kind": "supporting", "inputLength": 9, "meta": meta, "outs": outs, "calls": calls, "answer": answer }).to_string()
        };
        let made = json!([{ "length": 9, "width": 2400, "height": 1500 }]);
        for (text, refused) in [(case(5001, json!([])), true), (case(5000, made), false)] {
            let case: Case = serde_json::from_str(&text).unwrap();
            let replay = Replay {
                case: &case,
                calls: Mutex::new(Vec::new()),
            };
            let got = normalize_visa_image(&replay, &[0; 9], VisaImageKind::Supporting).await;
            let error = ImageError::Refused("image_decode_failed");
            assert_eq!(got.err(), refused.then_some(error));
        }
    }

    /// An upload whose numbers are not sRGB, and what `normalizeVisaImage` with the real sharp stored for it (`oracle/colour.ts`).
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Colour {
        name: String,
        width: u32,
        height: u32,
        upload: Vec<u8>,
        stored: Vec<u8>,
        /// The middle of `stored`.
        rgb: Vec<u8>,
        /// The same picture with its profile dropped or its channels kept, nothing converted.
        wrong: Vec<u8>,
        wrong_values: Vec<u8>,
    }

    fn colours() -> Vec<Colour> {
        serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_visa-4-colour.json"
        ))
        .unwrap()
    }

    /// The number of channels of a JPEG, and whether it carries EXIF or a colour profile.
    fn header(jpeg: &[u8]) -> (u8, bool) {
        let (mut at, mut extras) = (2, false);
        loop {
            let (marker, length) = (
                jpeg[at + 1],
                usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]])),
            );
            match marker {
                0xC0..=0xC2 => return (jpeg[at + 9], extras),
                0xE1 | 0xE2 => extras = true,
                _ => {}
            }
            at += 2 + length;
        }
    }

    /// What every implementation of [`Pixels`] has to pass. `middle` decodes a JPEG and gives its pixel in the middle.
    async fn keeps_the_colours(
        pixels: &impl Pixels,
        middle: impl AsyncFn(&[u8]) -> Vec<u8>,
        case: &Colour,
    ) -> Result<(), String> {
        let made = normalize_visa_image(pixels, &case.upload, VisaImageKind::Supporting)
            .await
            .map_err(|e| e.to_string())?;
        if header(&made.output) != (3, false) {
            return Err("not three channels without a profile".to_owned());
        }
        let got = middle(&made.output).await;
        let near = got.len() == 3 && got.iter().zip(&case.rgb).all(|(a, b)| a.abs_diff(*b) <= 4);
        near.then_some(())
            .ok_or_else(|| format!("{got:?}, sharp has {:?}", case.rgb))
    }

    /// A photo process that has one answer.
    struct Always<'a>(&'a Colour, &'a [u8]);

    impl Pixels for Always<'_> {
        async fn probe(&self, _: &[u8]) -> Result<Probe, PhotoError> {
            Ok(Probe {
                format: Some("jpeg".to_owned()),
                width: Some(self.0.width),
                height: Some(self.0.height),
                ..Probe::default()
            })
        }

        async fn first_jpeg(&self, _: &[u8], _: Target, _: u8) -> Result<Jpeg, PhotoError> {
            Ok(Jpeg {
                bytes: self.1.to_vec(),
                width: self.0.width,
                height: self.0.height,
            })
        }

        async fn again(&self, _: &[u8], _: Option<u32>, _: u8) -> Result<Jpeg, PhotoError> {
            Err(PhotoError::Refused("small enough".to_owned()))
        }
    }

    #[tokio::test]
    async fn the_colour_check_takes_what_sharp_stores_and_refuses_a_dropped_profile() {
        let cases = colours();
        assert_eq!(cases.len(), 3);
        for case in &cases {
            let middle = async |jpeg: &[u8]| {
                if jpeg == case.stored {
                    case.rgb.clone()
                } else {
                    case.wrong_values.clone()
                }
            };
            let right = keeps_the_colours(&Always(case, &case.stored), &middle, case).await;
            assert_eq!(right, Ok(()), "{}", case.name);
            let wrong = keeps_the_colours(&Always(case, &case.wrong), &middle, case).await;
            assert!(wrong.is_err(), "{}", case.name);
            let untouched = keeps_the_colours(&Always(case, &case.upload), &middle, case).await;
            assert!(untouched.is_err(), "{}", case.name);
        }
    }

    /// Runs in the `photo` job of rust.yml, which has the program.
    #[tokio::test]
    async fn the_photo_process_keeps_the_colours() {
        if std::env::var_os("ENO_PHOTO_HELPER").is_none() {
            eprintln!("ENO_PHOTO_HELPER is not set: nothing was tested");
            return;
        }
        let photos = Photos::installed().unwrap();
        // Of 64 by 64 pixels, three bytes each.
        let middle = async |jpeg: &[u8]| {
            let small = photos.thumbnail_64(jpeg).await.unwrap();
            small.bytes[(32 * 64 + 32) * 3..][..3].to_vec()
        };
        for case in &colours() {
            let right = keeps_the_colours(&photos, &middle, case).await;
            assert_eq!(right, Ok(()), "{}", case.name);
        }
    }
}
