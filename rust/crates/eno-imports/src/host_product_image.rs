//! `src/lib/host-product-image.ts`: a merchant's product photo goes into our own bucket.
//!
//! Only `mark: 'overlay'` and only photos the caller already holds, which is what the server uses; the other modes and the download belong
//! to the import scripts, which stay TypeScript. The whole frame is kept: no crop, never enlarged. The photo is stored without a mark,
//! under `affiliate/m/`, and its name carries what the app needs to draw one over it: two inks, the size and the hash.
//!
//! The pixels are the work of the photo process (package P1, libvips), behind [`Pixels`]: ⚠️ nothing in the workspace implements it yet.

use std::future::Future;
use std::time::{SystemTime, UNIX_EPOCH};

use eno_base::image_hash::d_hash_of_grey;
use eno_base::image_mark_url::{MarkInk, overlay_image_path};
use eno_db::cuid;
use eno_fetch::storage::{Storage, Upload};
use eno_trust::visa_image_normalization::Probe;
use js_compat::number::{integer_to_radix, round};
use serde::Deserialize;
use serde_json::Value;

// ⚠️ These three are still `todo!()` in their own file (shared:lib/core#6), so the tests put the recorded answers in their
// place. When they are written, `neighbours` and the two `cfg` lines go, and the same test runs on the real ones.
#[cfg(not(test))]
use eno_trust::watermark_mark::{card_mark_region, ink_for_grey_pixels, watermark_placement};
#[cfg(test)]
use tests::neighbours::{card_mark_region, ink_for_grey_pixels, watermark_placement};

/// `limitInputPixels`: a photo with more is refused after its header.
const MAX_PIXELS: u64 = 50_000_000;
/// A year: a stored photo never changes under its name.
const CACHE_SECONDS: u32 = 31_536_000;

/// A part of a picture, in its own whole pixels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Region {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// The photo process. Each step gives what sharp gives for the call named beside it; an error is the text of the library.
pub trait Pixels: Sync {
    /// `metadata()`
    fn probe(&self, photo: &[u8]) -> impl Future<Output = Result<Probe, String>> + Send;

    /// `rotate().resize({ width, height, fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).png()`. Damage in the
    /// photo is an error (`failOn: 'warning'`). ⚠️ The result can be smaller than asked for (1599 for 1600).
    fn on_white(
        &self,
        photo: &[u8],
        width: u32,
        height: u32,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send;

    /// `extract(region).greyscale().raw()`, one byte a pixel. A region that leaves the picture is an error.
    fn grey(
        &self,
        png: &[u8],
        region: Region,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send;

    /// `greyscale().resize(9, 8, { fit: 'fill' }).raw()`, one byte a pixel, row after row.
    fn grey_9_by_8(&self, png: &[u8]) -> impl Future<Output = Result<Vec<u8>, String>> + Send;

    /// `webp({ quality })`
    fn webp(&self, png: &[u8], quality: u8)
    -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

pub struct ImageHost<P> {
    pub pixels: P,
    pub storage: Storage,
    /// `NEXT_PUBLIC_SUPABASE_URL`, as it stands: the stored address begins with it.
    pub storage_url: String,
    pub bucket: String,
    /// The longest edge of a stored photo.
    pub edge: u32,
    pub quality: u8,
}

impl<P: Pixels> ImageHost<P> {
    /// Stores the photo and returns its address. Every failure is `None`: the listing has one photo fewer.
    pub async fn from_buffer(&self, photo: &[u8], slug: &str) -> Option<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let stamp = integer_to_radix(u64::try_from(now.as_millis()).ok()?, 36);
        // The last eight characters of an id are random.
        let id = cuid();
        let rand = id.get(id.len().saturating_sub(5)..)?;
        self.store(photo, slug, &stamp, rand).await
    }

    async fn store(&self, photo: &[u8], slug: &str, stamp: &str, rand: &str) -> Option<String> {
        let probe = self.pixels.probe(photo).await.ok()?;
        let (width, height) = stored_size(&probe, self.edge)?;
        let png = self.pixels.on_white(photo, width, height).await.ok()?;
        // Everything below goes by the size asked for, also where the picture came out a pixel smaller.
        let (w, h) = (f64::from(width), f64::from(height));
        // A card shows the centred square of the photo, the gallery all of it, so the mark lands on different pixels.
        let cover = self.ink(&png, region(card_mark_region(w, h))).await;
        let contain = watermark_placement(w, h).get("region").cloned();
        let contain = self.ink(&png, contain.and_then(region)).await;
        let hash = self.pixels.grey_9_by_8(&png).await.ok();
        let hash = hash.and_then(|grey| d_hash_of_grey(&grey));
        let webp = self.pixels.webp(&png, self.quality).await.ok()?;
        let path = overlay_image_path(slug, cover, contain, w, h, hash.as_deref(), stamp, rand);
        let how = Upload {
            content_type: "image/webp",
            cache_seconds: CACHE_SECONDS,
            upsert: false,
        };
        let bucket = self.storage.bucket(&self.bucket);
        bucket.upload(&path, webp, how).await.ok()?;
        Some(format!(
            "{}/storage/v1/object/public/{}/{path}",
            self.storage_url, self.bucket
        ))
    }

    /// Dark when it cannot be measured: most of these photos are shot on white, where a light mark is not seen.
    async fn ink(&self, png: &[u8], region: Option<Region>) -> MarkInk {
        let Some(region) = region else {
            return MarkInk::Dark;
        };
        let Ok(grey) = self.pixels.grey(png, region).await else {
            return MarkInk::Dark;
        };
        if ink_for_grey_pixels(Some(&Value::from(grey))) == "dark" {
            MarkInk::Dark
        } else {
            MarkInk::Light
        }
    }
}

fn region(value: Value) -> Option<Region> {
    serde_json::from_value(value).ok()
}

/// Width and height of the stored photo. A header names them before the turn that its orientation asks for.
fn stored_size(probe: &Probe, edge: u32) -> Option<(u32, u32)> {
    let (width, height) = (probe.width.unwrap_or(edge), probe.height.unwrap_or(edge));
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let turned = probe
        .orientation
        .is_some_and(|orientation| orientation >= 5);
    let (width, height) = if turned {
        (height, width)
    } else {
        (width, height)
    };
    let scale = (f64::from(edge) / f64::from(width.max(height))).min(1.0);
    // Neither is above `edge` or the photo's own size.
    let scaled = |side: u32| round(f64::from(side) * scale).max(1.0) as u32;
    Some((scaled(width), scaled(height)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::LazyLock;
    use std::thread::JoinHandle;

    use super::*;

    /// What `makeImageHost` did with photos of many sizes and turns, and the answer of sharp to each step (oracle/photo.ts). ⚠️ Recorded on a
    /// Mac: the steps between the pixels are compared here, not the pixels.
    #[derive(Deserialize)]
    struct Row {
        slug: String,
        url: Option<String>,
        stored: Option<Stored>,
        probe: Option<Header>,
        #[serde(flatten)]
        steps: Option<Steps>,
    }

    #[derive(Deserialize)]
    struct Stored {
        path: String,
    }

    #[derive(Deserialize)]
    struct Header {
        width: u32,
        height: u32,
        orientation: Option<u32>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Steps {
        size: (u32, u32),
        cover: Value,
        contain: Value,
        cover_ink: Option<String>,
        contain_ink: Option<String>,
        px: String,
        stamp: String,
        rand: String,
    }

    static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../tests/fixtures/area-cron-haga-sync-4-photo.json"
        ))
        .unwrap()
    });

    /// The answers of the four functions that other units write.
    pub(super) mod neighbours {
        use super::*;

        fn of_size(w: f64, h: f64) -> &'static Steps {
            let mut steps = ROWS.iter().filter_map(|row| row.steps.as_ref());
            steps
                .find(|steps| (f64::from(steps.size.0), f64::from(steps.size.1)) == (w, h))
                .unwrap()
        }

        pub fn card_mark_region(w: f64, h: f64) -> Value {
            of_size(w, h).cover.clone()
        }

        pub fn watermark_placement(w: f64, h: f64) -> Value {
            of_size(w, h).contain.clone()
        }

        /// [`Replay`] gives the ink as the only pixel.
        pub fn ink_for_grey_pixels(grey: Option<&Value>) -> String {
            let dark = grey == Some(&serde_json::json!([255]));
            if dark { "dark" } else { "light" }.to_owned()
        }
    }

    /// Answers each step as sharp did for one row, and only to the recorded question.
    struct Replay<'a> {
        row: &'a Row,
        /// A step that fails although it did not in TypeScript.
        broken: &'a str,
    }

    impl Replay<'_> {
        fn step(&self, name: &str) -> Result<&Steps, String> {
            let steps = self.row.steps.as_ref().ok_or("sharp refused this photo")?;
            if self.broken == name {
                return Err("broken".to_owned());
            }
            Ok(steps)
        }
    }

    impl Pixels for Replay<'_> {
        async fn probe(&self, photo: &[u8]) -> Result<Probe, String> {
            assert_eq!(photo, b"photo");
            let header = self.row.probe.as_ref().ok_or("no picture")?;
            Ok(Probe {
                width: Some(header.width),
                height: Some(header.height),
                orientation: header.orientation,
                ..Probe::default()
            })
        }

        async fn on_white(&self, _: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
            assert_eq!((width, height), self.step("on_white")?.size);
            Ok(b"png".to_vec())
        }

        async fn grey(&self, png: &[u8], asked: Region) -> Result<Vec<u8>, String> {
            assert_eq!(png, b"png");
            let steps = self.step("grey")?;
            let ink = if region(steps.cover.clone()) == Some(asked) {
                &steps.cover_ink
            } else {
                assert_eq!(region(steps.contain["region"].clone()), Some(asked));
                &steps.contain_ink
            };
            let ink = ink.as_deref().ok_or("extract_area: bad extract area")?;
            Ok(vec![if ink == "dark" { 255 } else { 0 }])
        }

        async fn grey_9_by_8(&self, png: &[u8]) -> Result<Vec<u8>, String> {
            assert_eq!(png, b"png");
            let px = self.step("grey_9_by_8")?.px.as_bytes().chunks(2);
            Ok(px
                .map(|two| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap())
                .collect())
        }

        async fn webp(&self, png: &[u8], quality: u8) -> Result<Vec<u8>, String> {
            assert_eq!((png, quality), (&b"png"[..], 82));
            self.step("webp")?;
            Ok(b"the webp".to_vec())
        }
    }

    /// Answers one call and returns what was asked. `None`: nobody answers.
    fn bucket(answer: Option<&'static str>) -> (Storage, Option<JoinHandle<String>>) {
        let gate = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", gate.local_addr().unwrap());
        let storage = Storage::new("https://sb.test", Some(&at), "a-login-for-files").unwrap();
        let asked = answer.map(|answer| {
            std::thread::spawn(move || {
                let (mut line, _) = gate.accept().unwrap();
                let mut asked = Vec::new();
                let mut part = [0; 4096];
                while !asked.ends_with(b"\r\n\r\nthe webp") {
                    let read = line.read(&mut part).unwrap();
                    assert!(read > 0, "cut off");
                    asked.extend_from_slice(&part[..read]);
                }
                let length = answer.split_once("\r\n\r\n").unwrap().1.len();
                let answer =
                    answer.replacen("\r\n", &format!("\r\ncontent-length: {length}\r\n"), 1);
                line.write_all(answer.as_bytes()).unwrap();
                String::from_utf8(asked).unwrap()
            })
        });
        (storage, asked)
    }

    fn host<'a>(row: &'a Row, broken: &'a str, storage: Storage) -> ImageHost<Replay<'a>> {
        ImageHost {
            pixels: Replay { row, broken },
            storage,
            storage_url: "https://sb.test".to_owned(),
            bucket: "listings".to_owned(),
            edge: 1600,
            quality: 82,
        }
    }

    const STORED: &str = "HTTP/1.1 200 OK\r\n\r\n{\"Id\":\"1\",\"Key\":\"listings/x\"}";
    const DOUBLE: &str = "HTTP/1.1 400 Bad Request\r\n\r\n{\"statusCode\":\"409\",\"error\":\"Duplicate\",\"message\":\"The resource already exists\"}";

    #[tokio::test]
    async fn stores_what_the_typescript_stores() {
        let mut stored = 0;
        for row in ROWS.iter() {
            let answer = if row.url.is_some() { STORED } else { DOUBLE };
            let (storage, asked) = bucket(row.stored.as_ref().map(|_| answer));
            let host = host(row, "", storage);
            let (stamp, rand) = match &row.steps {
                Some(steps) => (steps.stamp.as_str(), steps.rand.as_str()),
                None => ("", ""),
            };
            let url = host.store(b"photo", &row.slug, stamp, rand).await;
            assert_eq!(url, row.url, "{}", row.slug);
            let (Some(asked), Some(expected)) = (asked, &row.stored) else {
                continue;
            };
            let asked = asked.join().unwrap().to_lowercase();
            let line = format!("post /storage/v1/object/listings/{} ", expected.path);
            assert!(asked.starts_with(&line), "{asked}");
            for header in [
                "content-type: image/webp",
                "cache-control: max-age=31536000",
                "x-upsert: false",
            ] {
                assert!(asked.contains(&format!("\r\n{header}\r\n")), "{header}");
            }
            stored += 1;
        }
        assert_eq!((ROWS.len(), stored), (28, 24));
    }

    #[tokio::test]
    async fn a_failed_measurement_keeps_the_photo_and_a_failed_picture_does_not() {
        let row = ROWS
            .iter()
            .find(|row| row.slug.ends_with("-small"))
            .unwrap();
        for (broken, name) in [
            ("grey", Some("-1-r-idd-900x600-h01000001c000080a.webp")),
            ("grey_9_by_8", Some("-1-r-ill-900x600.webp")),
            ("on_white", None),
            ("webp", None),
        ] {
            let (storage, asked) = bucket(name.map(|_| STORED));
            let host = host(row, broken, storage);
            let url = host.store(b"photo", "a", "1", "r").await;
            let expected = name.map(|name| {
                format!("https://sb.test/storage/v1/object/public/listings/affiliate/m/a{name}")
            });
            assert_eq!(url, expected, "{broken}");
            asked.map(|asked| asked.join().unwrap());
        }
    }

    #[tokio::test]
    async fn two_photos_never_get_one_name() {
        let row = ROWS
            .iter()
            .find(|row| row.slug.ends_with("-small"))
            .unwrap();
        let mut names = Vec::new();
        for _ in 0..2 {
            let (storage, asked) = bucket(Some(STORED));
            let url = host(row, "", storage).from_buffer(b"photo", "a").await;
            asked.unwrap().join().unwrap();
            let url = url.unwrap();
            let name = url.rsplit('/').next().unwrap().to_owned();
            let parts: Vec<&str> = name.split('-').collect();
            // The time has eight characters until the year 2059.
            assert_eq!((parts[0], parts[1].len(), parts[2].len()), ("a", 8, 5));
            let base_36 = |c: char| matches!(c, '0'..='9' | 'a'..='z');
            assert!(parts[1].chars().chain(parts[2].chars()).all(base_36));
            names.push(name);
        }
        assert_ne!(names[0], names[1]);
    }

    #[test]
    fn fifty_million_pixels_are_the_most() {
        let of = |width, height| Probe {
            width,
            height,
            ..Probe::default()
        };
        assert_eq!(
            stored_size(&of(Some(10_000), Some(5_000)), 1600),
            Some((1600, 800))
        );
        assert_eq!(stored_size(&of(Some(10_000), Some(5_001)), 1600), None);
        // A header without a size counts as one of the longest edge.
        assert_eq!(stored_size(&of(None, None), 1600), Some((1600, 1600)));
        assert_eq!(d_hash_of_grey(&[0; 71]), None);
    }
}
