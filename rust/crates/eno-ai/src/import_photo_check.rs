//! `src/lib/import-photo-check.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! Is a partner's picture a real photo, or a text card, a logo, a thumbnail? The two limits for cards are measured, not reasoned
//! (2026-09-24). A picture that cannot be measured is refused.
//!
//! The pixels are the work of the photo process (crate `eno-photos`), behind [`Pixels`].
//! The centre window for `--cover-by-mark` stays with the importers.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::future::Future;

use eno_base::{image_hash::d_hash_of_grey, image_hash_url::hamming_hex};
use eno_photos::{PhotoError, Photos};
use js_compat::number::round;

/// The floor for the long edge: portals serve photos fitted into about 672 by 504, so a phone portrait is 232 wide.
pub const MIN_IMAGE_LONG_EDGE: u32 = 300;
/// Cards measured 3.2 to 3.9, photos 6.5 to 7.9.
pub const PLACEHOLDER_ENTROPY: f64 = 5.0;
/// Cards measured 0.74 and more, photos up to 0.57 (a white room).
pub const PLACEHOLDER_FLAT: f64 = 0.7;
/// The longest edge of a photo in our bucket.
pub const HOST_EDGE: u32 = 1600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageVerdict {
    Ok,
    Placeholder,
    TooSmall,
    Undecodable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoOutcome {
    Seen(ImageVerdict),
    FetchFailed,
}

#[derive(Clone, Copy, Debug)]
pub struct ImageSizeFloor {
    pub min_long_edge: u32,
    pub min_short_edge: u32,
}

impl Default for ImageSizeFloor {
    fn default() -> Self {
        Self {
            min_long_edge: MIN_IMAGE_LONG_EDGE,
            min_short_edge: 0,
        }
    }
}

/// A measure that is not there is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageMeasure {
    /// Upright, as the photo is stored.
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub entropy: Option<f64>,
    /// [`flatness_of`] a thumbnail; NaN when it could not be told.
    pub flat: Option<f64>,
    /// The hash that the photo will carry in its name once it is stored.
    pub hash: Option<String>,
}

#[must_use]
pub fn image_verdict(measure: Option<&ImageMeasure>, floor: ImageSizeFloor) -> ImageVerdict {
    let within = |value: Option<f64>, low: f64, high: f64| {
        value.filter(|v| (low..=high).contains(v)) // NaN is in no range
    };
    let known = measure.and_then(|m| {
        let sides = (
            within(m.width, 1.0, 100_000.0)?,
            within(m.height, 1.0, 100_000.0)?,
        );
        Some((
            sides,
            within(m.entropy, 0.0, 64.0)?,
            within(m.flat, 0.0, 1.0)?,
        ))
    });
    let Some(((width, height), entropy, flat)) = known else {
        return ImageVerdict::Undecodable;
    };
    if width.max(height) < f64::from(floor.min_long_edge)
        || width.min(height) < f64::from(floor.min_short_edge)
    {
        ImageVerdict::TooSmall
    } else if entropy < PLACEHOLDER_ENTROPY || flat >= PLACEHOLDER_FLAT {
        ImageVerdict::Placeholder
    } else {
        ImageVerdict::Ok
    }
}

/// The share of pixels that have one of the three most common colours, at 4 bits a channel. `data` is raw pixels of 3 or 4 `channels`, a
/// fourth is ignored. NaN for less than one pixel or fewer channels.
#[must_use]
pub fn flatness_of(data: &[u8], channels: usize) -> f64 {
    if channels < 3 || data.len() < channels {
        return f64::NAN;
    }
    let mut bins: HashMap<[u8; 3], u32> = HashMap::new();
    for pixel in data.chunks(channels) {
        // A cut pixel at the end counts as one if its three colours are there, although it is not in the total.
        if let [r, g, b, ..] = pixel {
            *bins.entry([r >> 4, g >> 4, b >> 4]).or_default() += 1;
        }
    }
    let mut counts: Vec<u32> = bins.into_values().collect();
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let top: u32 = counts.iter().take(3).sum();
    f64::from(top) / (data.len() / channels) as f64
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GalleryPlan {
    /// Places of the photos to keep, in order.
    pub keep: Vec<usize>,
    /// How many were refused for good. Such a photo is only left out.
    pub placeholders: usize,
    pub too_small: usize,
    /// One could not be fetched or read: the whole row waits for the next run. An empty `keep` without this means "nothing real".
    pub failed: bool,
}

#[must_use]
pub fn gallery_plan(outcomes: &[PhotoOutcome]) -> GalleryPlan {
    let mut plan = GalleryPlan::default();
    for (i, outcome) in outcomes.iter().enumerate() {
        match outcome {
            PhotoOutcome::Seen(ImageVerdict::Ok) => plan.keep.push(i),
            PhotoOutcome::Seen(ImageVerdict::Placeholder) => plan.placeholders += 1,
            PhotoOutcome::Seen(ImageVerdict::TooSmall) => plan.too_small += 1,
            PhotoOutcome::Seen(ImageVerdict::Undecodable) | PhotoOutcome::FetchFailed => {
                plan.failed = true;
            }
        }
    }
    plan
}

/// Keeps the first of each group of near photos, as `count_distinct_angles` counts them, and says how many went. `hashes[i]` belongs to
/// photo `i`; a photo without a hash stays.
#[must_use]
pub fn drop_near_duplicates(
    keep: &[usize],
    hashes: &[Option<String>],
    threshold: u32,
) -> (Vec<usize>, usize) {
    let mut firsts: Vec<&str> = Vec::new();
    let mut kept = Vec::with_capacity(keep.len());
    for &i in keep {
        let hash = hashes.get(i).and_then(Option::as_deref);
        if let Some(hash) = hash.filter(|hash| !hash.is_empty()) {
            if firsts.iter().any(|f| hamming_hex(f, hash) <= threshold) {
                continue;
            }
            firsts.push(hash);
        }
        kept.push(i);
    }
    let dropped = keep.len() - kept.len();
    (kept, dropped)
}

/// What a header says: sizes before the turn that `orientation` (EXIF, 1 to 8) asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub orientation: Option<u32>,
}

/// Raw pixels, one byte a channel.
#[derive(Clone, Debug)]
pub struct Raw {
    pub data: Vec<u8>,
    pub channels: usize,
}

/// The photo process. Each step gives what sharp gives for the call named beside it, for a photo of at most `PHOTO_INPUT_PIXELS`; an error
/// is the text of the library.
pub trait Pixels: Sync {
    /// `metadata()`
    fn header(&self, photo: &[u8]) -> impl Future<Output = Result<Header, PhotoError>> + Send;

    /// `stats().entropy`, of the photo as it came.
    fn entropy(&self, photo: &[u8]) -> impl Future<Output = Result<f64, PhotoError>> + Send;

    /// `resize(64, 64, { fit: 'fill' }).removeAlpha().raw()`. ⚠️ What is transparent must come out black: that is how a logo without a
    /// ground is found.
    fn thumbnail(&self, photo: &[u8]) -> impl Future<Output = Result<Raw, PhotoError>> + Send;

    /// `rotate().resize({ width, height, fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).png()`
    fn on_white(
        &self,
        photo: &[u8],
        width: u32,
        height: u32,
    ) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;

    /// `greyscale().resize(9, 8, { fit: 'fill' }).raw()`, one byte a pixel, row after row.
    fn grey_9_by_8(&self, png: &[u8]) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;
}

impl Pixels for Photos {
    async fn header(&self, photo: &[u8]) -> Result<Header, PhotoError> {
        let probe = self.probe(photo).await?;
        Ok(Header {
            width: Some(probe.width),
            height: Some(probe.height),
            orientation: probe.orientation,
        })
    }

    async fn entropy(&self, photo: &[u8]) -> Result<f64, PhotoError> {
        self.entropy(photo).await
    }

    async fn thumbnail(&self, photo: &[u8]) -> Result<Raw, PhotoError> {
        let picture = self.thumbnail_64(photo).await?;
        Ok(Raw {
            data: picture.bytes,
            channels: picture.channels as usize,
        })
    }

    async fn on_white(&self, photo: &[u8], width: u32, height: u32) -> Result<Vec<u8>, PhotoError> {
        Ok(self.on_white(photo, width, height).await?.bytes)
    }

    async fn grey_9_by_8(&self, png: &[u8]) -> Result<Vec<u8>, PhotoError> {
        self.grey_9_by_8(png).await
    }
}

/// `None` for a picture that cannot be read. `host_edge` is the longest edge at which the photo will be stored, [`HOST_EDGE`].
///
/// # Errors
/// [`PhotoError::Unavailable`] alone: the picture was not measured. ⛔ That is [`PhotoOutcome::FetchFailed`], never
/// [`ImageVerdict::Undecodable`].
pub async fn measure_image(
    pixels: &impl Pixels,
    photo: &[u8],
    host_edge: u32,
) -> Result<Option<ImageMeasure>, PhotoError> {
    PhotoError::or_refused(measured(pixels, photo, host_edge).await)
}

async fn measured(
    pixels: &impl Pixels,
    photo: &[u8],
    host_edge: u32,
) -> Result<ImageMeasure, PhotoError> {
    let header = pixels.header(photo).await?;
    let entropy = pixels.entropy(photo).await?;
    let thumbnail = pixels.thumbnail(photo).await?;
    let turned = header.orientation.is_some_and(|o| o >= 5);
    let (width, height) = if turned {
        (header.height, header.width)
    } else {
        (header.width, header.height)
    };
    // ⚠️ Two steps, as the photo is stored and then hashed. In one step libvips shrinks a JPEG while it reads it, and the hash was up to 10
    // bits away from the stored one: a whole threshold.
    let (w, h) = stored_size(
        width.unwrap_or(host_edge),
        height.unwrap_or(host_edge),
        host_edge,
    );
    let png = pixels.on_white(photo, w, h).await?;
    let grey = pixels.grey_9_by_8(&png).await?;
    Ok(ImageMeasure {
        width: width.map(f64::from),
        height: height.map(f64::from),
        entropy: Some(entropy),
        flat: Some(flatness_of(&thumbnail.data, thumbnail.channels)),
        hash: d_hash_of_grey(&grey),
    })
}

fn stored_size(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let scale = (f64::from(edge) / f64::from(width.max(height))).min(1.0);
    // Never above the photo's own size.
    let scaled = |side: u32| round(f64::from(side) * scale).max(1.0) as u32;
    (scaled(width), scaled(height))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::{Value, json};

    fn name(verdict: ImageVerdict) -> &'static str {
        match verdict {
            ImageVerdict::Ok => "ok",
            ImageVerdict::Placeholder => "placeholder",
            ImageVerdict::TooSmall => "tooSmall",
            ImageVerdict::Undecodable => "undecodable",
        }
    }

    fn outcome(name: &str) -> PhotoOutcome {
        match name {
            "ok" => PhotoOutcome::Seen(ImageVerdict::Ok),
            "placeholder" => PhotoOutcome::Seen(ImageVerdict::Placeholder),
            "tooSmall" => PhotoOutcome::Seen(ImageVerdict::TooSmall),
            "undecodable" => PhotoOutcome::Seen(ImageVerdict::Undecodable),
            "fetchFailed" => PhotoOutcome::FetchFailed,
            other => unreachable!("{other}"),
        }
    }

    /// JSON has no NaN and no infinity: the recording writes them as text.
    fn number(v: &Value) -> Option<f64> {
        v.as_f64()
            .or_else(|| v.as_str().map(|s| s.parse().unwrap()))
    }

    /// Recorded by `w/shared-lib-21/oracle/pure.ts`.
    #[test]
    fn the_rules_are_typescript_s() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-21-rules.jsonl").lines() {
            let (rule, args, want): (String, Vec<Value>, Value) =
                serde_json::from_str(line).unwrap();
            let got = match rule.as_str() {
                "verdict" => {
                    let m = &args[0];
                    let measure = m.is_object().then(|| ImageMeasure {
                        width: number(&m["width"]),
                        height: number(&m["height"]),
                        entropy: number(&m["entropy"]),
                        flat: number(&m["flat"]),
                        hash: None,
                    });
                    let edge = |key: &str, or: u32| {
                        args[1][key]
                            .as_u64()
                            .map_or(or, |v| u32::try_from(v).unwrap())
                    };
                    let floor = ImageSizeFloor {
                        min_long_edge: edge("minLongEdge", MIN_IMAGE_LONG_EDGE),
                        min_short_edge: edge("minShortEdge", 0),
                    };
                    json!(name(image_verdict(measure.as_ref(), floor)))
                }
                "flat" => {
                    let data: Vec<u8> = serde_json::from_value(args[0].clone()).unwrap();
                    let channels = usize::try_from(args[1].as_u64().unwrap()).unwrap();
                    let flat = flatness_of(&data, channels);
                    assert_eq!(flat.is_nan(), want.is_null(), "{line}");
                    if !flat.is_nan() {
                        assert_eq!(Some(flat), want.as_f64(), "{line}");
                    }
                    want.clone()
                }
                "gallery" => {
                    let outcomes: Vec<String> = serde_json::from_value(args[0].clone()).unwrap();
                    let outcomes: Vec<_> = outcomes.iter().map(|o| outcome(o)).collect();
                    let plan = gallery_plan(&outcomes);
                    json!([plan.keep, plan.placeholders, plan.too_small, plan.failed])
                }
                "near" => {
                    let keep: Vec<usize> = serde_json::from_value(args[0].clone()).unwrap();
                    let hashes: Vec<Option<String>> =
                        serde_json::from_value(args[1].clone()).unwrap();
                    let limit = u32::try_from(args[2].as_u64().unwrap()).unwrap();
                    json!(drop_near_duplicates(&keep, &hashes, limit))
                }
                other => unreachable!("{other}"),
            };
            assert_eq!(got, want, "{line}");
            n += 1;
        }
        assert!(n > 200, "{n}");
    }

    /// sharp's answers for one picture and what `measureImage` made of them. ⚠️ Recorded on a Mac: this compares the steps between the
    /// pixels, not the pixels.
    #[derive(Deserialize)]
    struct Picture {
        name: String,
        edge: u32,
        header: Option<Sides>,
        entropy: Option<f64>,
        /// Channels, then colours in hex with how often each follows.
        thumbnail: Option<(usize, Vec<(String, usize)>)>,
        asked: Option<(u32, u32)>,
        grey: Option<Vec<u8>>,
        measure: Option<Measured>,
        verdict: String,
    }

    #[derive(Deserialize)]
    struct Sides {
        width: u32,
        height: u32,
        orientation: Option<u32>,
    }

    #[derive(Deserialize)]
    struct Measured {
        width: f64,
        height: f64,
        entropy: f64,
        flat: f64,
        hash: String,
    }

    impl Pixels for Picture {
        async fn header(&self, photo: &[u8]) -> Result<Header, PhotoError> {
            assert_eq!(photo, b"photo");
            let sides = self.header.as_ref();
            let sides = sides.ok_or_else(|| PhotoError::refused("no picture"))?;
            Ok(Header {
                width: Some(sides.width),
                height: Some(sides.height),
                orientation: sides.orientation,
            })
        }

        async fn entropy(&self, photo: &[u8]) -> Result<f64, PhotoError> {
            assert_eq!(photo, b"photo");
            self.entropy.ok_or_else(|| PhotoError::refused("broken"))
        }

        async fn thumbnail(&self, photo: &[u8]) -> Result<Raw, PhotoError> {
            assert_eq!(photo, b"photo");
            let made = self.thumbnail.as_ref();
            let (channels, runs) = made.ok_or_else(|| PhotoError::refused("broken"))?;
            let mut data = Vec::new();
            for (hex, times) in runs {
                let colour = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
                data.extend(colour[1..].repeat(*times));
            }
            Ok(Raw {
                data,
                channels: *channels,
            })
        }

        async fn on_white(&self, photo: &[u8], w: u32, h: u32) -> Result<Vec<u8>, PhotoError> {
            assert_eq!(photo, b"photo");
            let asked = self.asked.ok_or_else(|| PhotoError::refused("broken"))?;
            assert_eq!((w, h), asked, "{}", self.name);
            Ok(b"png".to_vec())
        }

        async fn grey_9_by_8(&self, png: &[u8]) -> Result<Vec<u8>, PhotoError> {
            assert_eq!(png, b"png");
            self.grey
                .clone()
                .ok_or_else(|| PhotoError::refused("broken"))
        }
    }

    struct Gone;

    impl Pixels for Gone {
        async fn header(&self, _: &[u8]) -> Result<Header, PhotoError> {
            Ok(Header::default())
        }
        async fn entropy(&self, _: &[u8]) -> Result<f64, PhotoError> {
            Err(PhotoError::Unavailable("no free place".to_owned()))
        }
        async fn thumbnail(&self, _: &[u8]) -> Result<Raw, PhotoError> {
            Err(PhotoError::refused("not asked"))
        }
        async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
            Err(PhotoError::refused("not asked"))
        }
        async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
            Err(PhotoError::refused("not asked"))
        }
    }

    #[tokio::test]
    async fn without_the_photo_process_a_picture_is_not_called_unreadable() {
        let got = measure_image(&Gone, b"photo", HOST_EDGE).await;
        assert!(matches!(got, Err(PhotoError::Unavailable(_))));
    }

    /// Recorded by `oracle/photos.ts`; `ENO_SL21_PHOTOS` names the full recording.
    #[tokio::test]
    async fn pictures_are_measured_as_in_typescript() {
        let more = std::env::var("ENO_SL21_PHOTOS").map(|p| std::fs::read_to_string(p).unwrap());
        let lines = include_str!("../tests/fixtures/shared-lib-21-photos.jsonl").lines();
        let lines = lines.chain(more.iter().flat_map(|m| m.lines()));
        let pictures: Vec<Picture> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
        assert!(pictures.len() > 12, "{}", pictures.len());
        for p in &pictures {
            let got = measure_image(p, b"photo", p.edge).await.unwrap();
            let want = p.measure.as_ref().map(|m| ImageMeasure {
                width: Some(m.width),
                height: Some(m.height),
                entropy: Some(m.entropy),
                flat: Some(m.flat),
                hash: Some(m.hash.clone()),
            });
            assert_eq!(got, want, "{}", p.name);
            let verdict = image_verdict(got.as_ref(), ImageSizeFloor::default());
            assert_eq!(name(verdict), p.verdict, "{}", p.name);
        }
    }
}
