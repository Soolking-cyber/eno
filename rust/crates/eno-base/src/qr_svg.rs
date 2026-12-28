//! `src/lib/qr-svg.ts`; unit `shared:lib#43`, note `shared-lib-43.md`.
//!
//! The encoder is that of `qrcode-generator` 2.0.4, because another one chooses another mask and so draws another picture: bytes only,
//! correction level M, the smallest size that fits. Its penalty rules are not quite the standard's. A character beyond U+00FF is cut to its
//! low byte, as there: only addresses and payment texts are drawn.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Write;

use js_compat::text::trim;

/// `None` for an empty text and for one too long for a code.
#[must_use]
pub fn qr_svg(
    payload: &str,
    size: Option<u32>,
    title: Option<&str>,
    decorative: bool,
) -> Option<String> {
    let payload = trim(payload);
    if payload.is_empty() {
        return None;
    }
    // The low byte of each UTF-16 unit.
    let bytes: Vec<u8> = payload.encode_utf16().map(|u| u.to_le_bytes()[0]).collect();
    let code = encode(&bytes)?;
    let quiet = 4;
    let total = code.side + quiet * 2;
    let size = size.unwrap_or(160);
    let mut path = String::new();
    for row in 0..code.side {
        for col in 0..code.side {
            if code.dark(row, col) {
                let _ = write!(path, "M{} {}h1v1h-1z", col + quiet, row + quiet);
            }
        }
    }
    let role = if decorative {
        r#"aria-hidden="true" focusable="false">"#.to_owned()
    } else {
        let label = escape(title.unwrap_or("QR code"));
        format!(r#"role="img" aria-label="{label}">"#)
    };
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total} {total}" width="{size}" height="{size}" shape-rendering="crispEdges" {role}<rect width="{total}" height="{total}" fill="#fff"/><path d="{path}" fill="#000"/></svg>"##
    ))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Where the small squares of each size stand.
const ALIGNMENT: [&[usize]; 40] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
    &[6, 30, 54],
    &[6, 32, 58],
    &[6, 34, 62],
    &[6, 26, 46, 66],
    &[6, 26, 48, 70],
    &[6, 26, 50, 74],
    &[6, 30, 54, 78],
    &[6, 30, 56, 82],
    &[6, 30, 58, 86],
    &[6, 34, 62, 90],
    &[6, 28, 50, 72, 94],
    &[6, 26, 50, 74, 98],
    &[6, 30, 54, 78, 102],
    &[6, 28, 54, 80, 106],
    &[6, 32, 58, 84, 110],
    &[6, 30, 58, 86, 114],
    &[6, 34, 62, 90, 118],
    &[6, 26, 50, 74, 98, 122],
    &[6, 30, 54, 78, 102, 126],
    &[6, 26, 52, 78, 104, 130],
    &[6, 30, 56, 82, 108, 134],
    &[6, 34, 60, 86, 112, 138],
    &[6, 30, 58, 86, 114, 142],
    &[6, 34, 62, 90, 118, 146],
    &[6, 30, 54, 78, 102, 126, 150],
    &[6, 24, 50, 76, 102, 128, 154],
    &[6, 28, 54, 80, 106, 132, 158],
    &[6, 32, 58, 84, 110, 136, 162],
    &[6, 26, 54, 82, 110, 138, 166],
    &[6, 30, 58, 86, 114, 142, 170],
];

/// Level M: how many blocks, and the data and correction bytes of one. The blocks of a second kind hold one data byte more.
const BLOCKS: [(usize, usize, usize, usize); 40] = [
    (1, 0, 16, 10),
    (1, 0, 28, 16),
    (1, 0, 44, 26),
    (2, 0, 32, 18),
    (2, 0, 43, 24),
    (4, 0, 27, 16),
    (4, 0, 31, 18),
    (2, 2, 38, 22),
    (3, 2, 36, 22),
    (4, 1, 43, 26),
    (1, 4, 50, 30),
    (6, 2, 36, 22),
    (8, 1, 37, 22),
    (4, 5, 40, 24),
    (5, 5, 41, 24),
    (7, 3, 45, 28),
    (10, 1, 46, 28),
    (9, 4, 43, 26),
    (3, 11, 44, 26),
    (3, 13, 41, 26),
    (17, 0, 42, 26),
    (17, 0, 46, 28),
    (4, 14, 47, 28),
    (6, 14, 45, 28),
    (8, 13, 47, 28),
    (19, 4, 46, 28),
    (22, 3, 45, 28),
    (3, 23, 45, 28),
    (21, 7, 45, 28),
    (19, 10, 47, 28),
    (2, 29, 46, 28),
    (10, 23, 46, 28),
    (14, 21, 46, 28),
    (14, 23, 46, 28),
    (12, 26, 47, 28),
    (6, 34, 47, 28),
    (29, 14, 46, 28),
    (13, 32, 46, 28),
    (40, 7, 47, 28),
    (18, 31, 47, 28),
];

/// The squares; `None` where the data goes.
struct Code {
    side: usize,
    squares: Vec<Option<bool>>,
}

impl Code {
    fn dark(&self, row: usize, col: usize) -> bool {
        self.squares[row * self.side + col] == Some(true)
    }

    fn is_free(&self, row: usize, col: usize) -> bool {
        self.squares[row * self.side + col].is_none()
    }

    fn set(&mut self, row: usize, col: usize, dark: bool) {
        self.squares[row * self.side + col] = Some(dark);
    }
}

fn encode(bytes: &[u8]) -> Option<Code> {
    let version = (1..=40).find(|&version| fits(bytes.len(), version))?;
    let data = codewords(bytes, version);
    let mut best = (0, f64::INFINITY);
    for mask in 0..8 {
        let penalty = penalty(&draw(&data, version, mask, true));
        // The first of equals wins.
        if penalty < best.1 {
            best = (mask, penalty);
        }
    }
    Some(draw(&data, version, best.0, false))
}

fn capacity(version: usize) -> usize {
    let (first, second, data, _) = BLOCKS[version - 1];
    first * data + second * (data + 1)
}

/// The bits of the length.
fn length_bits(version: usize) -> usize {
    if version < 10 { 8 } else { 16 }
}

fn fits(length: usize, version: usize) -> bool {
    4 + length_bits(version) + length * 8 <= capacity(version) * 8
}

/// Data and correction bytes, the blocks interleaved.
fn codewords(bytes: &[u8], version: usize) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |value: usize, count: usize| {
        bits.extend((0..count).rev().map(|bit| value >> bit & 1 == 1));
    };
    put(0b0100, 4);
    put(bytes.len(), length_bits(version));
    for byte in bytes {
        put(usize::from(*byte), 8);
    }
    let room = capacity(version);
    // The end mark, where there is still room for it, and zeros up to a whole byte.
    if bits.len() + 4 <= room * 8 {
        bits.extend([false; 4]);
    }
    let mut data: Vec<u8> = bits
        .chunks(8)
        .map(|byte| {
            let set = byte.iter().enumerate().filter(|(_, bit)| **bit);
            set.fold(0, |sum, (at, _)| sum | 0x80 >> at)
        })
        .collect();
    data.extend([0xec, 0x11].iter().cycle().take(room - data.len()));

    let (first, second, size, correction) = BLOCKS[version - 1];
    let generator = generator(correction);
    let mut blocks: Vec<&[u8]> = Vec::new();
    let mut rest = data.as_slice();
    for block in 0..first + second {
        let (this, after) = rest.split_at(size + usize::from(block >= first));
        blocks.push(this);
        rest = after;
    }
    let checks: Vec<Vec<u8>> = blocks.iter().map(|b| remainder(b, &generator)).collect();
    let mut out = Vec::new();
    for at in 0..=size {
        out.extend(blocks.iter().filter_map(|block| block.get(at)));
    }
    for at in 0..correction {
        out.extend(checks.iter().filter_map(|check| check.get(at)));
    }
    out
}

/// In the field of 256 elements with x^8 + x^4 + x^3 + x^2 + 1.
fn times(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0;
    while b > 0 {
        if b & 1 == 1 {
            product ^= a;
        }
        a = a << 1 ^ if a & 0x80 == 0 { 0 } else { 0x1d };
        b >>= 1;
    }
    product
}

/// The polynomial of a correction length, without its leading 1.
fn generator(length: usize) -> Vec<u8> {
    let mut out = vec![0; length];
    if let Some(last) = out.last_mut() {
        *last = 1;
    }
    let mut root = 1;
    for _ in 0..length {
        for at in 0..length {
            let next = out.get(at + 1).copied().unwrap_or(0);
            out[at] = times(out[at], root) ^ next;
        }
        root = times(root, 2);
    }
    out
}

fn remainder(data: &[u8], generator: &[u8]) -> Vec<u8> {
    let mut out = vec![0; generator.len()];
    for byte in data {
        let factor = byte ^ out.first().copied().unwrap_or(0);
        out.rotate_left(1);
        if let Some(last) = out.last_mut() {
            *last = 0;
        }
        for (cell, term) in out.iter_mut().zip(generator) {
            *cell ^= times(*term, factor);
        }
    }
    out
}

/// A trial leaves the squares that name the mask and the size light: so the library judges its masks.
fn draw(data: &[u8], version: usize, mask: usize, trial: bool) -> Code {
    let side = version * 4 + 17;
    let mut code = Code {
        side,
        squares: vec![None; side * side],
    };
    for (row, col) in [(0, 0), (side - 7, 0), (0, side - 7)] {
        // The eye and the light line around it, as far as it is inside.
        for r in row.saturating_sub(1)..(row + 8).min(side) {
            for c in col.saturating_sub(1)..(col + 8).min(side) {
                let away = r.abs_diff(row + 3).max(c.abs_diff(col + 3));
                code.set(r, c, away != 2 && away != 4);
            }
        }
    }
    let places = ALIGNMENT[version - 1];
    for &row in places {
        for &col in places {
            if !code.is_free(row, col) {
                continue;
            }
            for r in row - 2..=row + 2 {
                for c in col - 2..=col + 2 {
                    code.set(r, c, r.abs_diff(row).max(c.abs_diff(col)) != 1);
                }
            }
        }
    }
    for at in 8..side - 8 {
        if code.is_free(at, 6) {
            code.set(at, 6, at % 2 == 0);
        }
        if code.is_free(6, at) {
            code.set(6, at, at % 2 == 0);
        }
    }
    // Level M is 0 in the five bits of the format.
    let format = (mask << 10 | checked(mask << 10, 0b101_0011_0111)) ^ 0b101_0100_0001_0010;
    for at in 0..15 {
        let dark = !trial && format >> at & 1 == 1;
        let row = match at {
            0..6 => at,
            6..8 => at + 1,
            _ => side - 15 + at,
        };
        code.set(row, 8, dark);
        let col = match at {
            0..8 => side - at - 1,
            8 => 7,
            _ => 14 - at,
        };
        code.set(8, col, dark);
    }
    code.set(side - 8, 8, !trial);
    if version >= 7 {
        let bits = version << 12 | checked(version << 12, 0b1_1111_0010_0101);
        for at in 0..18 {
            let dark = !trial && bits >> at & 1 == 1;
            code.set(at / 3, at % 3 + side - 11, dark);
            code.set(at % 3 + side - 11, at / 3, dark);
        }
    }

    // Two columns at a time from the right, up and down in turn, past the column of the time line.
    let mut bits = data
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| byte >> bit & 1 == 1));
    let pairs = (0..side).rev().filter(|col| *col != 6).collect::<Vec<_>>();
    for (turn, pair) in pairs.chunks(2).enumerate() {
        for step in 0..side {
            let row = if turn % 2 == 0 { side - 1 - step } else { step };
            for &col in pair {
                if code.is_free(row, col) {
                    let dark = bits.next().unwrap_or(false);
                    code.set(row, col, dark != masked(mask, row, col));
                }
            }
        }
    }
    code
}

/// What is left of `value` after dividing by the polynomial, bit by bit.
fn checked(mut value: usize, by: usize) -> usize {
    while value.checked_ilog2() >= by.checked_ilog2() {
        value ^= by << (value.ilog2() - by.ilog2());
    }
    value
}

fn masked(mask: usize, i: usize, j: usize) -> bool {
    match mask {
        0 => (i + j).is_multiple_of(2),
        1 => i.is_multiple_of(2),
        2 => j.is_multiple_of(3),
        3 => (i + j).is_multiple_of(3),
        4 => (i / 2 + j / 3).is_multiple_of(2),
        5 => (i * j).is_multiple_of(6),
        6 => (i * j % 2 + i * j % 3).is_multiple_of(2),
        _ => (i * j % 3 + (i + j) % 2).is_multiple_of(2),
    }
}

/// `getLostPoint`: the lower, the better.
#[allow(clippy::cast_precision_loss)] // At most 177 squares a side.
fn penalty(code: &Code) -> f64 {
    let side = code.side;
    let mut points = 0;
    let mut dark_squares = 0;
    for row in 0..side {
        for col in 0..side {
            let dark = code.dark(row, col);
            dark_squares += usize::from(dark);
            let mut same = 0;
            for r in row.saturating_sub(1)..(row + 2).min(side) {
                for c in col.saturating_sub(1)..(col + 2).min(side) {
                    same += usize::from((r, c) != (row, col) && code.dark(r, c) == dark);
                }
            }
            if same > 5 {
                points += same - 2;
            }
            if row + 1 < side && col + 1 < side {
                let alike = code.dark(row + 1, col) == dark
                    && code.dark(row, col + 1) == dark
                    && code.dark(row + 1, col + 1) == dark;
                points += if alike { 3 } else { 0 };
            }
            // Something like an eye, along the row and along the column.
            let eye = |square: &dyn Fn(usize) -> bool| {
                [true, false, true, true, true, false, true]
                    .iter()
                    .enumerate()
                    .all(|(at, want)| square(at) == *want)
            };
            if col + 6 < side && eye(&|at| code.dark(row, col + at)) {
                points += 40;
            }
            if row + 6 < side && eye(&|at| code.dark(row + at, col)) {
                points += 40;
            }
        }
    }
    let side = side as f64;
    let ratio = (100.0 * dark_squares as f64 / side / side - 50.0).abs() / 5.0;
    points as f64 + ratio * 10.0
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use sha2::{Digest, Sha256};

    #[derive(Deserialize)]
    struct Case {
        /// Repeated, for the long ones.
        text: String,
        times: usize,
        size: Option<u32>,
        title: Option<String>,
        decorative: bool,
        /// The picture itself where it is small, else its length and SHA-256.
        svg: Option<String>,
        length: Option<usize>,
        sha: Option<String>,
    }

    #[test]
    fn the_pictures_of_typescript() {
        let mut sizes = std::collections::BTreeSet::new();
        let kept = include_str!("../tests/fixtures/shared-lib-3-qr.jsonl");
        for line in crate::affiliate_commission::tests::cases("qr", kept) {
            let case: Case = serde_json::from_value(line.clone()).unwrap();
            let text = case.text.repeat(case.times);
            let got = qr_svg(&text, case.size, case.title.as_deref(), case.decorative);
            if let Some(svg) = &case.svg {
                assert_eq!(got.as_ref(), Some(svg), "{line}");
            }
            assert_eq!(
                got.as_ref().map(String::len),
                case.length,
                "{:.90}",
                line.to_string()
            );
            let sha = got.as_ref().map(|svg| {
                let hash = Sha256::digest(svg);
                hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
            });
            assert_eq!(sha, case.sha, "{:.90}", line.to_string());
            if let Some(svg) = got {
                sizes.insert(svg.split('"').nth(3).unwrap().to_owned());
            }
        }
        // Every size there is.
        assert_eq!(sizes.len(), 40);
    }

    /// The picture itself where the recording has it, else its SHA-256.
    #[test]
    fn more_pictures_of_typescript() {
        use crate::publish_guard::tests::{cases, hex};
        let kept = include_str!("../tests/fixtures/shared-lib-43-qr.jsonl");
        let mut n = 0;
        for case in cases("qr", kept) {
            let times = usize::try_from(case["times"].as_u64().unwrap()).unwrap();
            let text = case["text"].as_str().unwrap().repeat(times);
            let size = case["size"].as_u64().map(|s| u32::try_from(s).unwrap());
            let title = case["title"].as_str();
            let got = qr_svg(&text, size, title, case["decorative"] == true);
            if let Some(svg) = case["svg"].as_str() {
                assert_eq!(got.as_deref(), Some(svg));
                n += 1;
                continue;
            }
            let sha = got.as_deref().map(hex);
            assert_eq!(sha.as_deref(), case["sha"].as_str(), "{case}");
            n += 1;
        }
        assert!(n > 40, "{n}");
    }
}
