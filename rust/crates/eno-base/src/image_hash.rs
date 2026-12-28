//! `src/lib/image-hash.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! The dHash of a photo: shrunk to 9 by 8 grey pixels, one bit for each neighbour to the right that is darker. The pixels are the work of
//! the photo process (crate `eno-photos`), behind [`Grey`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use eno_photos::{PhotoError, Photos};

use crate::image_hash_url::{hamming_hex, hash_from_url};

/// The photo process, as far as a hash needs it.
pub trait Grey: Sync {
    /// `sharp(photo, { limitInputPixels: 50_000_000 }).greyscale().resize(9, 8, { fit: 'fill' }).raw()`, one byte a pixel, row after row.
    /// ⚠️ No turn by EXIF. The stored hashes were made by libvips, and another way of shrinking does not meet them.
    fn grey_9_by_8(&self, photo: &[u8])
    -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;
}

impl Grey for Photos {
    async fn grey_9_by_8(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        self.grey_9_by_8(photo).await
    }
}

/// 16 hex digits, or `None` for a photo that cannot be read.
///
/// # Errors
/// [`PhotoError::Unavailable`]: a photo stored without its hash would never be found again as a copy.
pub async fn d_hash(pixels: &impl Grey, photo: &[u8]) -> Result<Option<String>, PhotoError> {
    let grey = PhotoError::or_refused(pixels.grey_9_by_8(photo).await)?;
    Ok(grey.and_then(|grey| d_hash_of_grey(&grey)))
}

/// The hash of 9 by 8 grey pixels; what follows them is ignored.
#[must_use]
pub fn d_hash_of_grey(grey: &[u8]) -> Option<String> {
    let (rows, _) = grey.get(..72)?.as_chunks::<9>();
    let bits = rows
        .iter()
        .flat_map(|row| row.windows(2).map(|pair| pair[0] > pair[1]));
    let hash = bits.fold(0_u64, |hash, bit| hash << 1 | u64::from(bit));
    Some(format!("{hash:016x}"))
}

/// How many photos of `a` are near one of `b`, and the size of the smaller set. Photos without a hash are left out, doubles are counted.
#[must_use]
pub fn image_overlap(a: &[String], b: &[String], threshold: u32) -> (usize, usize) {
    let hashes = |urls: &[String]| -> Vec<String> {
        urls.iter().filter_map(|url| hash_from_url(url)).collect()
    };
    let (a, b) = (hashes(a), hashes(b));
    let near = |x: &&String| b.iter().any(|y| hamming_hex(x, y) <= threshold);
    (a.iter().filter(near).count(), a.len().min(b.len()))
}

/// At least two photos and more than half of the smaller set: a banner that a shop puts on every listing is no repost.
#[must_use]
pub fn is_image_repost(a: &[String], b: &[String], threshold: u32) -> bool {
    let (shared, smaller) = image_overlap(a, b, threshold);
    shared >= 2 && shared * 2 > smaller
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Answers with the recorded pixels.
    struct Recorded(Option<Vec<u8>>);

    impl Grey for Recorded {
        async fn grey_9_by_8(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
            assert_eq!(photo, b"photo");
            self.0
                .clone()
                .ok_or_else(|| PhotoError::Refused("no picture".to_owned()))
        }
    }

    /// The TypeScript with sharp's answers (`oracle/pure.ts`): pixels, hash.
    #[tokio::test]
    async fn hashes_as_the_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-21-dhash.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let (px, want): (Option<Vec<u8>>, Option<String>) = serde_json::from_str(line).unwrap();
            let got = d_hash(&Recorded(px), b"photo").await.unwrap();
            assert_eq!(got, want, "{line}");
            n += 1;
        }
        assert!(n > 40, "{n}");
    }
}
