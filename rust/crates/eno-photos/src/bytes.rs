//! What is read off the bytes of a picture here, without decoding it: before the photo process gets one, and after it gave one back.

use crate::Picture;

/// Each scan of a JPEG goes over the whole picture again. A camera writes 1 or 3; a progressive file has 10 from libjpeg and at most 18 with
/// four colours, and the encoders that try more keep about as many.
const MOST_SCANS: usize = 100;

pub fn has_too_many_scans(photo: &[u8]) -> bool {
    scans_and_pixels(photo).0 > MOST_SCANS
}

/// The scans of a JPEG, no further than one too many, and its pixels. Follows the markers as libjpeg does: what stands between two is skipped,
/// and nothing counts after the end of the picture.
fn scans_and_pixels(photo: &[u8]) -> (usize, u64) {
    let (mut scans, mut pixels) = (0, 0);
    let Some(mut rest) = photo.strip_prefix(&[0xff, 0xd8]) else {
        return (scans, pixels);
    };
    while let Some(at) = rest.iter().position(|byte| *byte == 0xff) {
        rest = &rest[at + 1..];
        match rest {
            // Any number of 0xff may stand before a marker, and the next round finds the next.
            [] | [0xff, ..] => {}
            // Not a marker, one without a length, or one below 0xc0: libjpeg skips those two bytes alone when it looks for a restart.
            [0x00..=0xbf | 0xd0..=0xd8, after @ ..] => rest = after,
            [0xd9, ..] => break,
            [marker, length @ ..] => {
                scans += usize::from(*marker == 0xda);
                if scans > MOST_SCANS {
                    break;
                }
                let Some((size, _)) = length.split_first_chunk() else {
                    break;
                };
                // A frame: its length, the bits, the height, the width. The other three of these numbers are tables.
                if let (0xc0..=0xcf, [_, _, _, h, i, w, x, ..]) = (*marker, length)
                    && !matches!(marker, 0xc4 | 0xc8 | 0xcc)
                {
                    pixels = pixels.max(area([0, 0, *w, *x], [0, 0, *h, *i]));
                }
                let size = usize::from(u16::from_be_bytes(*size));
                rest = length.get(size..).unwrap_or_default();
            }
        }
    }
    (scans, pixels)
}

fn area(width: [u8; 4], height: [u8; 4]) -> u64 {
    u64::from(u32::from_be_bytes(width)) * u64::from(u32::from_be_bytes(height))
}

/// In pixels of a JPEG with one scan. A photo of 12 megapixels stays below it, a progressive one too.
const LONG_WORK: u64 = 25_000_000;

/// Whether opening the photo is long work, by what its first bytes say of it. ⚠️ Only of the three kinds the public may send; of another
/// kind nothing is known, and it counts as short.
pub fn takes_long(photo: &[u8]) -> bool {
    let work = match photo {
        // Each scan is a pass over all of it, at about a tenth of the whole work.
        [0xff, 0xd8, ..] => {
            let (scans, pixels) = scans_and_pixels(photo);
            pixels.saturating_mul(1 + scans as u64 / 10)
        }
        // The first chunk: its length and name, width, height, bits, colours, two numbers that never change, and whether it is interlaced.
        [
            0x89,
            b'P',
            b'N',
            b'G',
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            bits,
            _,
            _,
            _,
            laced,
            ..,
        ] => {
            let twice = |much: bool| 1 + u64::from(much);
            area([*a, *b, *c, *d], [*e, *f, *g, *h])
                .saturating_mul(twice(*bits > 8) * twice(*laced > 0))
        }
        [b'R', b'I', b'F', b'F', ..] => {
            webp_sides(photo).map_or(0, |(w, h)| u64::from(w) * u64::from(h))
        }
        _ => 0,
    };
    work > LONG_WORK
}

/// No picture that is kept is asked for with a longer side than 2000.
const LONGEST_SIDE: u32 = 4096;
/// The most the bucket of the photos takes (`scripts/setup-storage.mjs`).
const MOST_BYTES: usize = 10 * 1024 * 1024;

/// One whole WebP of a sensible size, and of the size the process named.
pub fn is_our_webp(made: &Picture) -> bool {
    let sides = [made.width, made.height];
    made.bytes.len() <= MOST_BYTES
        && sides.iter().all(|side| (1..=LONGEST_SIDE).contains(side))
        && webp_size(&made.bytes) == Some((made.width, made.height))
}

/// Width and height of a file that ends where it says.
fn webp_size(file: &[u8]) -> Option<(u32, u32)> {
    let size = u32::from_le_bytes(*file.get(4..)?.first_chunk()?);
    let whole = usize::try_from(size).ok()?.checked_add(8)? == file.len();
    webp_sides(file).filter(|_| whole)
}

/// Width and height by the first chunk.
fn webp_sides(file: &[u8]) -> Option<(u32, u32)> {
    let (head, rest) = file.split_first_chunk::<20>()?;
    if !head.starts_with(b"RIFF") || &head[8..12] != b"WEBP" {
        return None;
    }
    let number = |bytes: &[u8]| {
        let digits = bytes.iter().rev();
        digits.fold(0, |all, byte| all << 8 | u32::from(*byte))
    };
    let rest = rest.first_chunk::<10>();
    match (&head[12..16], rest?) {
        (b"VP8 ", [_, _, _, 0x9d, 0x01, 0x2a, size @ ..]) => {
            Some((number(&size[..2]) & 0x3fff, number(&size[2..]) & 0x3fff))
        }
        (b"VP8L", [0x2f, size @ ..]) => {
            let bits = number(&size[..4]);
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        (b"VP8X", [_, _, _, _, size @ ..]) => {
            Some((number(&size[..3]) + 1, number(&size[3..]) + 1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &[u8] = b"\xff\xd8\xff\xe1\x00\x08\xff\xda\xff\xda\xff\xda";
    const SCAN: &[u8] = b"\xff\xda\x00\x04\xff\xdaab\xff\x00c\xff\xd1d";

    #[test]
    fn only_the_scans_of_the_picture_count() {
        let file = |scans: usize, end: &[u8]| [START, &SCAN.repeat(scans), end].concat();
        assert!(!has_too_many_scans(&file(MOST_SCANS, b"\xff\xd9")));
        assert!(has_too_many_scans(&file(MOST_SCANS + 1, b"\xff\xd9")));
        // With filling, garbage or a table between them, and without an end.
        let between = [SCAN, b"xx\xff\xff\xff\xc4\x00\x03x"].concat();
        assert!(has_too_many_scans(
            &[START, &between.repeat(MOST_SCANS + 1)].concat()
        ));
        // A reserved marker has no length to jump by.
        let reserved = [START, b"\xff\x02\xfe\xfe", &SCAN.repeat(MOST_SCANS + 1)].concat();
        assert!(has_too_many_scans(&reserved));
        // What follows the end, or is no JPEG, is not read.
        assert!(!has_too_many_scans(
            &[&file(1, b"\xff\xd9")[..], &SCAN.repeat(200)].concat()
        ));
        assert!(!has_too_many_scans(&SCAN.repeat(200)));
        for cut in 0..START.len() + SCAN.len() {
            assert!(!has_too_many_scans(&file(1, b"")[..cut]));
        }
    }

    #[test]
    fn a_large_photo_or_one_of_many_scans_takes_long() {
        let jpeg = |w: u16, h: u16, scans: usize| {
            let frame = [
                &b"\xff\xc2\x00\x0a\x08"[..],
                &h.to_be_bytes(),
                &w.to_be_bytes(),
                b"\x01\0\0",
            ]
            .concat();
            // A table before it, whose number lies among those of the frames.
            [
                b"\xff\xd8\xff\xc4\x00\x08\x08\xff\xff\xff\xff\x01",
                &frame[..],
                &SCAN.repeat(scans),
            ]
            .concat()
        };
        let png = |w: u32, h: u32, bits, laced| {
            let (w, h) = (w.to_be_bytes(), h.to_be_bytes());
            [
                &b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR"[..],
                &w,
                &h,
                &[bits, 6, 0, 0, laced],
            ]
            .concat()
        };
        let webp = |side: u16| {
            let side = (side - 1).to_le_bytes();
            [
                &b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0"[..],
                &side,
                &[0],
                &side,
                &[0],
            ]
            .concat()
        };
        for short in [
            jpeg(4032, 3024, 1),
            jpeg(4032, 3024, 10),
            jpeg(6000, 4000, 3),
            png(4032, 3024, 8, 1),
            png(1600, 1600, 16, 1),
            webp(5000),
            b"photo".to_vec(),
            png(9999, 9999, 16, 1)[..28].to_vec(),
            Vec::new(),
        ] {
            assert!(!takes_long(&short), "{:?}", short.get(..30));
        }
        for long in [
            jpeg(8000, 6000, 1),
            jpeg(4032, 3024, 60),
            png(8000, 6000, 8, 0),
            png(4032, 3024, 16, 1),
            png(u32::MAX, u32::MAX, 16, 1),
            webp(5001),
        ] {
            assert!(takes_long(&long), "{:?}", &long[..30]);
        }
    }

    /// 100 by 50 pixels, three ways to write a WebP.
    #[test]
    fn a_webp_is_whole_and_of_the_size_named() {
        let file = |kind: &[u8; 4], body: &[u8]| {
            let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
            file.extend(kind);
            file.extend([10, 0, 0, 0]);
            file.extend(body);
            file[4] = u8::try_from(file.len() - 8).unwrap_or_default();
            file
        };
        let made = |bytes: &[u8], width, height| {
            is_our_webp(&Picture {
                bytes: bytes.to_vec(),
                width,
                height,
                channels: 3,
            })
        };
        let lossy = file(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x64\x00\x32\x00");
        let lossless = file(b"VP8L", b"\x2f\x63\x40\x0c\x00\0\0\0\0\0");
        let extended = file(b"VP8X", b"\0\0\0\0\x63\0\0\x31\0\0");
        for file in [&lossy, &lossless, &extended] {
            assert!(made(file, 100, 50));
            assert!(!made(file, 50, 100));
            assert!(!made(&[file, &b"more"[..]].concat(), 100, 50));
            for cut in 0..file.len() {
                assert!(!made(&file[..cut], 100, 50), "{cut}");
            }
        }
        let wide = file(b"VP8X", b"\0\0\0\0\x00\x10\0\x31\0\0");
        assert!(!made(&wide, 4097, 50));
        assert!(!made(b"<html>", 100, 50));
        assert!(!made(b"", 0, 0));
    }
}
