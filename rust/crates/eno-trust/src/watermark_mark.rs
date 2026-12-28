//! `src/lib/core/watermark-mark.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! The eno.vn watermark: its outline, where it goes, and whether it is drawn dark or light. Pure numbers; the pictures are other files' work.
//! The outline comes from `contract/watermark.json`.
//!
//! ⛔ The mark is sized by the picture's WIDTH, never by the short edge: that was tried, and the square crop of a card then hid it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::number;
use serde::{Deserialize, Serialize};

/// The outline's ink, measured, not the box of the font: every caller sizes and anchors the mark by it.
pub const MARK_W: f64 = 9132.3;
pub const MARK_H: f64 = 1588.3;
pub const MARK_X: f64 = 105.9;
pub const MARK_Y: f64 = -1556.4;

#[derive(Default, Deserialize)]
struct Outline {
    path: String,
    #[cfg(test)]
    width: f64,
    #[cfg(test)]
    height: f64,
    #[cfg(test)]
    x: f64,
    #[cfg(test)]
    y: f64,
}

/// The file is compiled in and a test reads it, so the empty outline is never drawn.
static OUTLINE: LazyLock<Outline> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/watermark.json")).unwrap_or_else(|error| {
        tracing::error!(%error, "watermark.json");
        Outline::default()
    })
});

/// `WORDMARK_D`: "eno.vn" as the data of one SVG path. ⚠️ Its counters are wound the other way round: no `fill-rule`.
#[must_use]
pub fn wordmark() -> &'static str {
    &OUTLINE.path
}

/// One flat colour, without a shadow or an outline.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Ink {
    pub fill: &'static str,
    pub opacity: f64,
}

const WHITE: Ink = Ink {
    fill: "#ffffff",
    opacity: 0.85,
};
const BLACK: Ink = Ink {
    fill: "#0a0a0a",
    opacity: 0.42,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub svg: String,
    pub width: f64,
    pub height: f64,
}

/// The mark, `w` pixels wide.
#[must_use]
pub fn watermark_svg(w: f64, ink: Ink) -> Drawing {
    let scale = w / MARK_W;
    let height = number::round(MARK_H * scale).max(1.0);
    let [width_text, height_text, scale, x, y, opacity] =
        [w, height, scale, -MARK_X, -MARK_Y, ink.opacity].map(number::to_string);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width_text}" height="{height_text}" viewBox="0 0 {width_text} {height_text}"><g transform="scale({scale}) translate({x},{y})"><path d="{}" fill="{}" fill-opacity="{opacity}"/></g></svg>"#,
        wordmark(),
        ink.fill
    );
    Drawing {
        svg,
        width: w,
        height,
    }
}

/// The ink that can be seen on a patch of this mean luminance, 0 to 1. `None`, "not measured", is white.
#[must_use]
pub fn ink_for_luminance(mean: Option<f64>) -> Ink {
    match mean {
        Some(mean) if mean.is_finite() && mean > 0.62 => BLACK,
        _ => WHITE,
    }
}

/// A part of a picture, in its own pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Region {
    /// Left and top, width and height, as whole pixels. `None` for what no picture has: sharp refuses that too.
    #[must_use]
    pub fn whole(self) -> Option<((u32, u32), (u32, u32))> {
        let pixels = |side: f64| {
            let fits = side.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&side);
            fits.then_some(side as u32)
        };
        let size = (pixels(self.width)?, pixels(self.height)?);
        let at = (pixels(self.left)?, pixels(self.top)?);
        (size.0 > 0 && size.1 > 0).then_some((at, size))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub mark_width: f64,
    pub left: f64,
    pub top: f64,
    pub region: Region,
}

/// Where the mark goes: bottom right, 28% of the width, never larger than the picture and never without a pixel.
#[must_use]
pub fn placement(width: f64, height: f64) -> Placement {
    let pad = number::round(width.min(height) * 0.03);
    let wanted = number::round(width * 0.28).clamp(120.0, 580.0);
    let by_height = (((height - 2.0 * pad) * MARK_W) / MARK_H).floor();
    let mark_width = wanted.min(width - 2.0 * pad).min(by_height).max(1.0);
    let mark_height = number::round((mark_width / MARK_W) * MARK_H).max(1.0);
    let left = (width - mark_width - pad).max(0.0);
    let top = (height - mark_height - pad).max(0.0);
    Placement {
        mark_width,
        left,
        top,
        region: Region {
            left,
            top,
            width: mark_width.min(width - left),
            height: mark_height.min(height - top),
        },
    }
}

/// The patch under a mark that the app draws over a card: the corner of the centred square, which is all a card shows of the picture.
#[must_use]
pub fn card_region(width: f64, height: f64) -> Region {
    let side = width.min(height).max(1.0);
    let ox = ((width - side) / 2.0).floor().max(0.0);
    let oy = ((height - side) / 2.0).floor().max(0.0);
    let region = placement(side, side).region;
    Region {
        left: ox + region.left,
        top: oy + region.top,
        ..region
    }
}

/// `Math.round(0.62 * 255)`
const BRIGHT: f64 = 158.0;

/// `inkForGreyPixels` over the pixels, one byte each: `dark` or `light`, whichever is seen on MORE of the patch. None: not measured, light. ⛔ Not by the mean: a
/// patch half white and half black got white ink, which is lost on its white half.
#[must_use]
pub fn ink_for_grey(grey: &[u8]) -> &'static str {
    let bright = grey.iter().filter(|p| f64::from(**p) > BRIGHT).count();
    if !grey.is_empty() && bright * 2 >= grey.len() {
        "dark"
    } else {
        "light"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "watermark_mark_tests.rs"]
mod tests;
