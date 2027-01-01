//! `src/lib/core/media.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
//!
//! The one place that turns the bytes of a photo into a stored WebP file, and the rules of the names of listing videos.
//!
//! ⛔ Nothing is drawn into a photo (owner, 2026-11-10). What a drawn mark would need is measured and stands in the name:
//! `<ms>-<random>-i<cover><contain>-<W>x<H>[-h<16 hex>].webp`. The name of an avatar or a logo has no such part, so no mark ever covers one.
//!
//! The pixels are the work of the photo process (crate `eno-photos`), behind [`Pixels`].
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::body::Bytes;
use eno_base::image_hash::{Grey, d_hash_of_grey};
use eno_base::listing_image::listing_object_key;
use eno_core::cx::{Config, Cx, Error};
use eno_core::supabase_admin::{
    EVIDENCE_BUCKET, LISTING_VIDEOS_BUCKET, LISTINGS_BUCKET, admin_storage,
};
use eno_db::{BoxFuture, DbTime, cuid};
use eno_fetch::storage::{Storage, Upload};
use eno_photos::{Listed, PhotoError, Photos};
use sha2::{Digest, Sha256};

#[cfg(test)]
use tests::neighbours::remember_photo_key;

#[cfg(not(test))]
use crate::listing_photo_verdict::remember_photo_key;
pub use crate::watermark_mark::Region;
use crate::watermark_mark::{card_region, ink_for_grey, placement};

pub const IMG_ALLOWED: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];
pub const IMG_MAX_BYTES: usize = 12 * 1024 * 1024;
const MAX_EDGE: u32 = 1600;
const WEBP_QUALITY: u8 = 82;
/// A receipt must stay legible.
const EVIDENCE_MAX_EDGE: u32 = 2000;
const EVIDENCE_WEBP_QUALITY: u8 = 85;
/// A year: a stored photo never changes under its name.
const CACHE_SECONDS: u32 = 31_536_000;

#[must_use]
pub fn img_allowed(mime: &str) -> bool {
    IMG_ALLOWED.contains(&mime)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageType {
    Jpeg,
    Png,
    Webp,
}

impl ImageType {
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}

/// What the bytes really are, whatever their label says. ⛔ Every upload of the public asks this before the photo process sees a byte: that one
/// also reads SVG, GIF, TIFF and AVIF.
#[must_use]
pub fn sniff_image_type(head: &[u8]) -> Option<ImageType> {
    if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageType::Jpeg)
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageType::Png)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some(ImageType::Webp)
    } else {
        None
    }
}

/// A photo as a lossless PNG, and the size it came out in.
#[derive(Clone, Debug)]
pub struct Normalized {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The two regions a mark could lie on, by the size of the picture.
type Regions = fn(f64, f64) -> [Region; 2];

/// All that [`prepare_listing_image`] keeps of a photo. `None` for what could not be measured.
#[derive(Clone, Debug)]
pub struct Made {
    pub width: u32,
    pub height: u32,
    /// 9 by 8 grey pixels, for the hash.
    pub small: Option<Vec<u8>>,
    /// The grey pixels of each region asked for.
    pub greys: [Option<Vec<u8>>; 2],
    pub webp: Vec<u8>,
}

/// The photo process. Each step gives what sharp gives for the calls named beside it; an error is the text of the library. A photo of more than
/// 50,000,000 pixels is an error after its header.
pub trait Pixels: Grey {
    /// `rotate().resize({ width: edge, height: edge, fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).png()`, and
    /// the size from its `info`. Everything the file said of itself is gone, its place on the map too.
    fn on_white(
        &self,
        photo: &[u8],
        edge: u32,
    ) -> impl Future<Output = Result<Normalized, PhotoError>> + Send;

    /// `extract(region).greyscale().raw()`. One byte a pixel, or several equal ones: the ink is the same. A region that leaves the picture is
    /// an error.
    fn grey(
        &self,
        png: &[u8],
        region: Region,
    ) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;

    /// `webp({ quality })`
    fn webp(
        &self,
        png: &[u8],
        quality: u8,
    ) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;

    /// [`Pixels::on_white`], and of that picture the pixels of the hash, those of the regions, and the WebP. Step by step here, and at once
    /// where the photo process can.
    fn made(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
        regions: Option<Regions>,
    ) -> impl Future<Output = Result<Made, PhotoError>> + Send
    where
        Self: Sync,
    {
        async move {
            let Normalized { png, width, height } = self.on_white(photo, edge).await?;
            let small = PhotoError::or_refused(self.grey_9_by_8(&png).await)?;
            let mut greys = [None, None];
            for (grey, region) in greys.iter_mut().zip(of_size(regions, width, height)) {
                *grey = PhotoError::or_refused(self.grey(&png, region).await)?;
            }
            Ok(Made {
                width,
                height,
                small,
                greys,
                webp: self.webp(&png, quality).await?,
            })
        }
    }

    /// `rotate().resize(..as on_white..).webp({ quality })` in one go: what is transparent stays so.
    fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;
}

impl Pixels for Photos {
    async fn on_white(&self, photo: &[u8], edge: u32) -> Result<Normalized, PhotoError> {
        let made = self.on_white(photo, edge, edge).await?;
        Ok(Normalized {
            png: made.bytes,
            width: made.width,
            height: made.height,
        })
    }

    async fn grey(&self, png: &[u8], region: Region) -> Result<Vec<u8>, PhotoError> {
        let (at, size) = region.whole().ok_or_else(not_whole)?;
        self.grey(png, at, size).await
    }

    async fn webp(&self, png: &[u8], quality: u8) -> Result<Vec<u8>, PhotoError> {
        self.webp(png, quality).await
    }

    async fn made(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
        regions: Option<Regions>,
    ) -> Result<Made, PhotoError> {
        let made: Listed = self.listing(photo, edge, quality).await?;
        let mut greys = [None, None];
        for (grey, region) in greys
            .iter_mut()
            .zip(of_size(regions, made.width, made.height))
        {
            *grey = region.whole().and_then(|(at, size)| made.cut(at, size));
        }
        Ok(Made {
            width: made.width,
            height: made.height,
            small: Some(made.small),
            greys,
            webp: made.webp,
        })
    }

    async fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        self.small_webp(photo, edge, quality).await
    }
}

fn of_size(regions: Option<Regions>, width: u32, height: u32) -> impl Iterator<Item = Region> {
    let regions = regions.map(|regions| regions(f64::from(width), f64::from(height)));
    regions.into_iter().flatten()
}

fn not_whole() -> PhotoError {
    PhotoError::Refused("Expected integers for a region".to_owned())
}

/// The error of a caller that only knows [`Error`].
fn fault(error: PhotoError) -> Error {
    Error::Other(error.to_string())
}

/// A photo ready to be stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedListingImage {
    pub out: Bytes,
    /// Of `out`: the photo check remembers its verdicts by it.
    pub sha256: String,
    /// The part of the name that holds the inks, the size and the hash.
    pub name_facts: String,
}

/// `None` for bytes that are no photo. `watermark: false` for an avatar or a logo.
///
/// # Errors
/// The photo process is out of reach: nothing is known about the photo.
pub async fn prepare_listing_image(
    pixels: &impl Pixels,
    photo: &[u8],
    watermark: bool,
) -> Result<Option<PreparedListingImage>, Error> {
    // A card shows the centred square of the photo, the gallery all of it, so a mark would lie on different pixels.
    let regions: Regions =
        |width, height| [card_region(width, height), placement(width, height).region];
    let made = pixels.made(photo, MAX_EDGE, WEBP_QUALITY, watermark.then_some(regions));
    let Some(made) = PhotoError::or_refused(made.await).map_err(fault)? else {
        return Ok(None);
    };
    let mut name_facts = String::new();
    if watermark {
        let [cover, contain] = made.greys.each_ref().map(|grey| ink(grey.as_deref()));
        let (width, height) = (made.width, made.height);
        name_facts = format!("-i{cover}{contain}-{width}x{height}");
    }
    if let Some(hash) = made.small.as_deref().and_then(d_hash_of_grey) {
        name_facts.push_str("-h");
        name_facts.push_str(&hash);
    }
    Ok(Some(PreparedListingImage {
        sha256: Sha256::digest(&made.webp)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        out: made.webp.into(),
        name_facts,
    }))
}

/// `d` or `l`. Light when it cannot be measured: that must never cost anybody their upload. ⛔ Not when nobody tried to measure it: the letter
/// stays in the name for good.
fn ink(grey: Option<&[u8]>) -> char {
    if grey.is_some_and(|grey| ink_for_grey(grey) == "dark") {
        'd'
    } else {
        'l'
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub url: String,
    pub key: String,
}

/// Told the name of a file before a byte of it is stored. An error stores nothing: a bulk import writes the file's tombstone here, so none of
/// its files is ever without one.
pub type BeforeUpload<'a> = Box<dyn FnOnce(String) -> BoxFuture<'a, Result<(), Error>> + Send + 'a>;

/// Where a photo goes: the folder with its `/` (or nothing), and [`BeforeUpload`].
#[derive(Default)]
pub struct PutOptions<'a> {
    pub path_prefix: &'a str,
    pub before_upload: Option<BeforeUpload<'a>>,
}

impl std::fmt::Debug for PutOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PutOptions")
            .field("path_prefix", &self.path_prefix)
            .finish_non_exhaustive()
    }
}

/// `<ms>-<six of a-z0-9>`: the last eight characters of an id are random.
fn fresh_name() -> String {
    let id = cuid();
    let random = id.get(id.len().saturating_sub(6)..).unwrap_or(&id);
    format!("{}-{random}", DbTime::now().millis())
}

/// Stores a photo under a new name. `None` when the storage refused it or [`BeforeUpload`] failed.
///
/// # Errors
/// Only when no storage is configured.
pub async fn put_listing_image(
    storage: Option<&Storage>,
    img: &PreparedListingImage,
    options: PutOptions<'_>,
) -> Result<Option<Stored>, Error> {
    let key = format!(
        "{}{}{}.webp",
        options.path_prefix,
        fresh_name(),
        img.name_facts
    );
    if let Some(before) = options.before_upload
        && let Err(error) = before(key.clone()).await
    {
        tracing::error!(%error, "[media] beforeUpload");
        return Ok(None);
    }
    let bucket = admin_storage(storage)?.bucket(LISTINGS_BUCKET);
    let how = Upload {
        content_type: "image/webp",
        cache_seconds: CACHE_SECONDS,
        upsert: false,
    };
    if let Err(error) = bucket.upload(&key, img.out.clone(), how).await {
        tracing::error!(%error, "[media] store");
        return Ok(None);
    }
    Ok(Some(Stored {
        url: bucket.public_url(&key),
        key,
    }))
}

/// [`prepare_listing_image`] and [`put_listing_image`]: the address of the stored photo. The photo check learns which bytes the new name
/// stands for.
///
/// # Errors
/// As [`put_listing_image`] and [`prepare_listing_image`].
pub async fn store_listing_image(
    ctx: &Cx,
    pixels: &impl Pixels,
    photo: &[u8],
    watermark: bool,
    options: PutOptions<'_>,
) -> Result<Option<String>, Error> {
    let Some(img) = prepare_listing_image(pixels, photo, watermark).await? else {
        return Ok(None);
    };
    let Some(stored) = put_listing_image(ctx.storage.as_ref(), &img, options).await? else {
        return Ok(None);
    };
    remember_photo_key(&ctx.db, &stored.key, &img.sha256).await;
    Ok(Some(stored.url))
}

/// Stores a photo of a dispute, unmarked, and returns its path in the private bucket: whoever may see it gets a link that ends soon.
///
/// # Errors
/// As [`put_listing_image`], and when the photo process is out of reach.
pub async fn store_evidence_image(
    storage: Option<&Storage>,
    pixels: &impl Pixels,
    photo: &[u8],
    report_id: &str,
) -> Result<Option<String>, Error> {
    let small = pixels.small_webp(photo, EVIDENCE_MAX_EDGE, EVIDENCE_WEBP_QUALITY);
    let Some(out) = PhotoError::or_refused(small.await).map_err(fault)? else {
        return Ok(None);
    };
    let path = format!("disputes/{report_id}/{}.webp", fresh_name());
    let how = Upload {
        content_type: "image/webp",
        // ⛔ No cache may keep it longer than its link.
        cache_seconds: 0,
        upsert: false,
    };
    let bucket = admin_storage(storage)?.bucket(EVIDENCE_BUCKET);
    if let Err(error) = bucket.upload(&path, out, how).await {
        tracing::error!(%error, "[media] store evidence");
        return Ok(None);
    }
    Ok(Some(path))
}

/// The kinds of video a listing takes, and the ending of each. `listing_image` must accept every ending.
pub const VIDEO_ALLOWED: [(&str, &str); 3] = [
    ("video/mp4", "mp4"),
    ("video/webm", "webm"),
    ("video/quicktime", "mov"),
];

/// The largest file the storage project takes.
pub const VIDEO_MAX_BYTES: u64 = 50 * 1024 * 1024;

#[must_use]
pub fn video_ext(mime: &str) -> Option<&'static str> {
    let found = VIDEO_ALLOWED.iter().find(|(known, _)| *known == mime);
    found.map(|(_, ext)| *ext)
}

/// `^\d{10,16}-[a-z0-9]{4,12}\.(mp4|webm|mov)$`: the names the site gives out, and the only ones it touches.
#[must_use]
pub fn is_video_path(value: &str) -> bool {
    let Some((name, ext)) = value.split_once('.') else {
        return false;
    };
    let Some((time, random)) = name.split_once('-') else {
        return false;
    };
    VIDEO_ALLOWED.iter().any(|(_, known)| *known == ext)
        && (10..=16).contains(&time.len())
        && time.bytes().all(|b| b.is_ascii_digit())
        && (4..=12).contains(&random.len())
        && random
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Whether a file starts like an MP4, MOV or WebM. Twelve bytes are enough, and fewer are none.
#[must_use]
pub fn looks_like_video(head: &[u8]) -> bool {
    head.len() >= 12 && (head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) || &head[4..8] == b"ftyp")
}

/// The name in the bucket of the video at this address, whoever's project it is: `/storage/v1/object/public/listing-videos/(.+)$`. As it stands
/// when its escapes cannot be read.
#[must_use]
pub fn video_path_from_url(url: &str) -> Option<String> {
    const FOLDER: &str = "/storage/v1/object/public/listing-videos/";
    // `.` stops at a line end, so the match lies behind the last one.
    let line = url
        .rsplit(['\n', '\r', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or_default();
    let (_, path) = line.split_once(FOLDER)?;
    if path.is_empty() {
        return None;
    }
    Some(js_compat::url::decode_component(path).unwrap_or_else(|| path.to_owned()))
}

/// The only address of a video a listing may keep: in our own bucket, under a name the site gave out.
#[must_use]
pub fn is_canonical_video_url(url: &str, cfg: &Config) -> bool {
    let host = cfg.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or_default();
    let ours = listing_object_key(url, host).is_some_and(|key| key.bucket == LISTING_VIDEOS_BUCKET);
    ours && url
        .rsplit_once('/')
        .is_some_and(|(folder, name)| folder.ends_with("/listing-videos") && is_video_path(name))
}

/// Deletes the video of a listing. `false` when the storage did not name it as deleted: it was gone already, or it is older than this service's
/// login may delete, or the storage failed. The nightly clean-up takes what is still there.
pub async fn remove_listing_video_by_url(storage: Option<&Storage>, url: Option<&str>) -> bool {
    let Some(path) = url.and_then(video_path_from_url) else {
        return false;
    };
    let mut gone = Vec::new();
    let done = match admin_storage(storage) {
        Ok(storage) => {
            let bucket = storage.bucket(LISTING_VIDEOS_BUCKET);
            bucket.remove(&[path], &mut gone).await.map_err(Error::from)
        }
        Err(error) => Err(error),
    };
    if let Err(error) = done {
        tracing::error!(%error, "[media] remove video");
    }
    !gone.is_empty()
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
