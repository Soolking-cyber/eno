//! What is read off the bytes of a picture here, without decoding it: before the photo process gets one, and after it gave one back.

use crate::Picture;

/// Each scan of a JPEG goes over the whole picture again. A camera writes 1 or 3; a progressive file has 10 from libjpeg and at most 18 with
/// four colours, and the encoders that try more keep about as many.
const MOST_SCANS: usize = 100;

/// Follows the markers as libjpeg does: what stands between two is skipped, and nothing counts after the end of the picture.
pub fn has_too_many_scans(photo: &[u8]) -> bool {
    let Some(mut rest) = photo.strip_prefix(&[0xff, 0xd8]) else {
        return false;
    };
    let mut scans = 0;
    while let Some(at) = rest.iter().position(|byte| *byte == 0xff) {
        rest = &rest[at + 1..];
        match rest {
            // Any number of 0xff may stand before a marker, and the next round finds the next.
            [] | [0xff, ..] => {}
            // Not a marker, one without a length, or one below 0xc0: libjpeg skips those two bytes alone when it looks for a restart.
            [0x00..=0xbf | 0xd0..=0xd8, after @ ..] => rest = after,
            [0xd9, ..] => return false,
            [marker, length @ ..] => {
                scans += usize::from(*marker == 0xda);
                if scans > MOST_SCANS {
                    return true;
                }
                let Some((size, _)) = length.split_first_chunk() else {
                    return false;
                };
                let size = usize::from(u16::from_be_bytes(*size));
                rest = length.get(size..).unwrap_or_default();
            }
        }
    }
    false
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

/// Width and height by the first chunk of a file that ends where it says.
fn webp_size(file: &[u8]) -> Option<(u32, u32)> {
    let (head, rest) = file.split_first_chunk::<20>()?;
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    let whole = usize::try_from(size).ok()?.checked_add(8)? == file.len();
    if !whole || !head.starts_with(b"RIFF") || &head[8..12] != b"WEBP" {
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
