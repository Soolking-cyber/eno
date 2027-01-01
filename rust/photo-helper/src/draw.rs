//! What sharp 0.35.6 does with a photo, step for step: `OpenInput` of its `common.cc`, `PipelineWorker::Execute` of `pipeline.cc`,
//! `stats.cc` and `metadata.cc`, for the calls the site makes. The library underneath is the same file, so the bytes are the same too;
//! `compare/` holds it to that. ⚠️ With an update of sharp these places have to be read again.

use eno_photo_job::{Cut, Draw, Drawn, FailOn, Fit, Format, Job, Listing, Probe, Resize};
use libvips::{
    VipsApp, VipsImage,
    ops::{self, Access, Angle, BandFormat, Direction, Extend, Intent, Interpretation, Kernel},
};

/// sharp's `limitInputChannels`
const MOST_BANDS: i32 = 5;
const TOO_THIN: &str = "Enlarged image exceeds pixel limit";

type Vips<T> = libvips::Result<T>;

struct Input {
    image: VipsImage,
    format: &'static str,
}

/// The text libvips left behind, and a clean slate.
fn why(app: &VipsApp) -> String {
    let text = app.error_buffer().unwrap_or("Unknown error").to_owned();
    app.error_clear();
    text
}

fn int(image: &VipsImage, name: &str) -> Option<i32> {
    image.get_as_string(name).ok()?.parse().ok()
}

fn has_profile(image: &VipsImage) -> bool {
    image.get_as_string("icc-profile-data").is_ok()
}

fn is_16_bit(space: Interpretation) -> bool {
    matches!(space, Interpretation::Rgb16 | Interpretation::Grey16)
}

fn fail_on(job: &Job) -> (ops::FailOn, &'static str) {
    match job.fail_on {
        FailOn::Error => (ops::FailOn::Error, "error"),
        FailOn::Warning => (ops::FailOn::Warning, "warning"),
    }
}

/// `OpenInput`. One page is read, the first, as sharp does without `pages`; of a HEIF the one it calls its primary.
fn open(
    app: &VipsApp,
    job: &Job,
    photo: &'static [u8],
    access: &str,
    density: u32,
) -> Result<Input, String> {
    let options = format!("access={access},fail_on={}", fail_on(job).1);
    let opened = |more: &str| {
        VipsImage::new_from_buffer(photo, &format!("[{options}{more}]"))
            .map_err(|_| format!("Input buffer has corrupt header: {}", why(app)))
    };
    let unknown = || "Input buffer contains unsupported image format".to_owned();
    // With no loader at all the text is that of a format nobody knows.
    let mut image = opened("").map_err(|text| {
        if text.contains("is not in a known format") {
            unknown()
        } else {
            text
        }
    })?;
    let loader = image.get_as_string("vips-loader").unwrap_or_default();
    let format = match loader.as_str() {
        "jpegload_buffer" | "uhdrload_buffer" => "jpeg",
        "pngload_buffer" => "png",
        "webpload_buffer" => "webp",
        "gifload_buffer" => "gif",
        "tiffload_buffer" => "tiff",
        "heifload_buffer" => "heif",
        "svgload_buffer" => "svg",
        _ => return Err(unknown()),
    };
    if format == "svg" && density != 72 {
        image = opened(&format!(",dpi={density}"))?;
    }
    if format == "heif"
        && int(&image, "n-pages").is_some_and(|pages| pages > 1)
        && let Some(primary @ 1..) = int(&image, "heif-primary")
    {
        image = opened(&format!(",page={primary}"))?;
    }
    app.error_clear();
    let pixels = u64::from(side(image.get_width())) * u64::from(side(image.get_height()));
    if pixels > job.most_pixels {
        return Err("Input image exceeds pixel limit".to_owned());
    }
    if image.get_bands() > MOST_BANDS {
        return Err("Input image exceeds channel limit".to_owned());
    }
    Ok(Input { image, format })
}

fn side(length: i32) -> u32 {
    u32::try_from(length).unwrap_or(0)
}

pub fn probe(app: &VipsApp, job: &Job, photo: &'static [u8]) -> Result<Probe, String> {
    let Input { image, format } = open(app, job, photo, "sequential", 72)?;
    let some = |name| int(&image, name).and_then(|value| u32::try_from(value).ok());
    Ok(Probe {
        format: format.to_owned(),
        width: side(image.get_width()),
        height: side(image.get_height()),
        pages: some("n-pages"),
        orientation: some("orientation").filter(|turn| *turn > 0),
    })
}

/// `stats().entropy`, with all that `stats()` reads before it: damage anywhere in the photo is an error there.
pub fn entropy(app: &VipsApp, job: &Job, photo: &'static [u8]) -> Result<f64, String> {
    let Input { image, .. } = open(app, job, photo, "random", 72)?;
    let measure = || -> Vips<f64> {
        ops::stats(&image)?;
        let grey = ops::colourspace(&image, Interpretation::BW)?;
        let grey = ops::extract_band(&grey, 0)?;
        Ok(ops::hist_entropy(&ops::hist_find(&grey)?)?.abs())
    };
    measure().map_err(|_| why(app))
}

/// `CalculateExifRotationAndFlop`
fn exif_turn(orientation: i32) -> (Option<Angle>, bool) {
    match orientation {
        2 => (None, true),
        3 => (Some(Angle::D180), false),
        4 => (Some(Angle::D180), true),
        5 => (Some(Angle::D90), true),
        6 => (Some(Angle::D90), false),
        7 => (Some(Angle::D270), true),
        8 => (Some(Angle::D270), false),
        _ => (None, false),
    }
}

/// `ResolveShrink`: by how much each axis gets shorter.
fn shrinks(width: i32, height: i32, to: Option<Resize>) -> (f64, f64) {
    let Some(to) = to else {
        return (1.0, 1.0);
    };
    let (width, height) = (f64::from(width), f64::from(height));
    let (mut across, mut down) = (width / f64::from(to.width), height / f64::from(to.height));
    if to.fit == Fit::Fill {
        across = across.min(down);
        down = across;
    } else if to.fit != Fit::Stretch {
        across = across.max(down);
        down = across;
    }
    if to.fit == Fit::Within {
        (across, down) = (across.max(1.0), down.max(1.0));
    }
    // No axis goes to nothing.
    (across.min(width), down.min(height))
}

/// How much of the shrinking the JPEG decoder does itself.
fn jpeg_shrink(shrink: f64) -> i32 {
    let by = match shrink {
        s if s >= 8.0 => 8,
        s if s >= 4.0 => 4,
        s if s >= 2.0 => 2,
        _ => 1,
    };
    // A known rounding error of libjpeg.
    if by > 1 && shrink as i32 == by {
        by / 2
    } else {
        by
    }
}

pub fn draw(
    app: &VipsApp,
    job: &Job,
    how: Draw,
    photo: &'static [u8],
) -> Result<(Drawn, Vec<u8>), String> {
    let input = open(app, job, photo, "sequential", how.density)?;
    let image = arrange(app, job, how, photo, input)?;
    let (width, height) = (image.get_width(), image.get_height());
    match how.to {
        Format::Jpeg(_) | Format::FineJpeg(_) if width.max(height) > 65_535 => {
            return Err("Processed image is too large for the JPEG format".to_owned());
        }
        Format::Webp(_) if width.max(height) > 16_383 => {
            return Err("Processed image is too large for the WebP format".to_owned());
        }
        _ => {}
    }
    let bands = side(image.get_bands());
    let (channels, bytes) = write(&image, how).map_err(|_| why(app))?;
    let drawn = Drawn {
        width: side(width),
        height: side(height),
        channels: channels.unwrap_or(bands),
    };
    Ok((drawn, bytes))
}

/// The picture as [`draw`] would write it into a PNG, which loses nothing, and what the site makes of it: without writing it, reading it again
/// for each, and a process for each.
pub fn listing(
    app: &VipsApp,
    job: &Job,
    how: Listing,
    photo: &'static [u8],
) -> Result<(Drawn, Vec<u8>), String> {
    let within = Draw {
        turn: true,
        on_white: true,
        resize: Some(Resize {
            width: how.edge,
            height: how.edge,
            fit: Fit::Within,
        }),
        ..Draw::to(Format::Png)
    };
    let input = open(app, job, photo, "sequential", 72)?;
    let image = arrange(app, job, within, photo, input)?;
    let made = || -> Vips<(Drawn, Vec<u8>)> {
        let image = VipsImage::image_copy_memory(ops::cast(&image, BandFormat::Uchar)?)?;
        let grey = Draw {
            grey: true,
            ..Draw::to(Format::Raw)
        };
        let small = Draw {
            resize: Some(Resize {
                width: 9,
                height: 8,
                fit: Fit::Stretch,
            }),
            ..grey
        };
        let mut bytes = Vec::new();
        for how in [small, grey] {
            let shrink = shrinks(image.get_width(), image.get_height(), how.resize);
            let grey = to_output(
                paint(ops::copy(&image)?, how, shrink, (None, false))?,
                false,
            )?;
            bytes.extend(write(&grey, how)?.1);
        }
        bytes.extend(write(&image, Draw::to(Format::Webp(how.quality)))?.1);
        let drawn = Drawn {
            width: side(image.get_width()),
            height: side(image.get_height()),
            channels: side(image.get_bands()),
        };
        Ok((drawn, bytes))
    };
    made().map_err(|_| why(app))
}

fn arrange(
    app: &VipsApp,
    job: &Job,
    how: Draw,
    photo: &'static [u8],
    input: Input,
) -> Result<VipsImage, String> {
    let Input { mut image, format } = input;
    let (angle, flop) = if how.turn {
        exif_turn(int(&image, "orientation").unwrap_or(0))
    } else {
        (None, false)
    };
    if let Some(Cut {
        left,
        top,
        width,
        height,
    }) = how.cut
    {
        let edge = |edge| i32::try_from(edge).unwrap_or(i32::MAX);
        image = ops::extract_area(&image, edge(left), edge(top), edge(width), edge(height))
            .map_err(|_| why(app))?;
    }

    // The photo is turned after it got smaller, so the sizes asked for are turned before.
    let mut resize = how.resize;
    if let (Some(to), Some(Angle::D90 | Angle::D270)) = (&mut resize, angle) {
        std::mem::swap(&mut to.width, &mut to.height);
    }
    let (across, down) = shrinks(image.get_width(), image.get_height(), resize);
    if resize.is_some() && how.cut.is_none() {
        let shrink = across.min(down);
        let fail_on = fail_on(job).0;
        let again = match format {
            "jpeg" if jpeg_shrink(shrink) > 1 => Some(ops::jpegload_buffer_with_opts(
                photo,
                &ops::JpegloadBufferOptions {
                    shrink: jpeg_shrink(shrink),
                    access: Access::Sequential,
                    fail_on,
                    ..Default::default()
                },
            )),
            "webp" if shrink > 1.0 => Some(ops::webpload_buffer_with_opts(
                photo,
                &ops::WebploadBufferOptions {
                    scale: 1.0 / shrink,
                    access: Access::Sequential,
                    fail_on,
                    ..Default::default()
                },
            )),
            "svg" if shrink != 1.0 => Some(ops::svgload_buffer_with_opts(
                photo,
                &ops::SvgloadBufferOptions {
                    dpi: f64::from(how.density),
                    scale: 1.0 / shrink,
                    access: Access::Sequential,
                    fail_on,
                    ..Default::default()
                },
            )),
            _ => None,
        };
        if let Some(again) = again {
            image = again.map_err(|_| why(app))?;
        }
    }
    if format == "svg" && image.get_width().max(image.get_height()) > 32_767 {
        return Err("Input SVG image exceeds 32767x32767 pixel limit".to_owned());
    }
    let shrink = shrinks(image.get_width(), image.get_height(), resize);
    // ⛔ Not in sharp. A line of 5000 by 9 that has to fill a room would first become two thousand million pixels.
    if resize.is_some_and(|to| to.fit == Fit::Fill) {
        let across = f64::from(image.get_width()) / shrink.0;
        let down = f64::from(image.get_height()) / shrink.1;
        if across * down > job.most_pixels as f64 {
            return Err(TOO_THIN.to_owned());
        }
    }
    let image = to_srgb(app, image).and_then(|(image, wide)| {
        let image = paint(image, how, shrink, (angle, flop))?;
        to_output(image, wide)
    });
    image.map_err(|_| why(app))
}

/// Out of the colours of its own profile. True where it now has the wide colours that 16 bits keep until the end.
fn to_srgb(app: &VipsApp, image: VipsImage) -> Vips<(VipsImage, bool)> {
    let space = image.get_interpretation()?;
    let working = if matches!(space, Interpretation::Rgb16) {
        "p3"
    } else {
        "srgb"
    };
    if has_profile(&image) && !matches!(space, Interpretation::Labs | Interpretation::Grey16) {
        let how = ops::IccTransformOptions {
            embedded: true,
            depth: if is_16_bit(space) { 16 } else { 8 },
            intent: Intent::Perceptual,
            ..Default::default()
        };
        // A broken profile is left out, as sharp does.
        let Ok(image) = ops::icc_transform_with_opts(&image, working, &how) else {
            app.error_clear();
            return Ok((image, false));
        };
        let wide = matches!(image.get_interpretation()?, Interpretation::Rgb16);
        return Ok((image, wide));
    }
    app.error_clear();
    if matches!(space, Interpretation::Cmyk) {
        let how = ops::IccTransformOptions {
            input_profile: Some("cmyk".to_owned()),
            intent: Intent::Perceptual,
            ..Default::default()
        };
        return Ok((ops::icc_transform_with_opts(&image, working, &how)?, false));
    }
    Ok((image, false))
}

fn paint(
    mut image: VipsImage,
    how: Draw,
    (across, down): (f64, f64),
    (angle, flop): (Option<Angle>, bool),
) -> Vips<VipsImage> {
    if how.on_white && image.image_hasalpha() {
        let white = 255.0 * scale_of(&image)?;
        let white = ops::FlattenOptions {
            background: vec![white; 3],
            // As the image has it: 255, or 65535 with 16 bits.
            max_alpha: if is_16_bit(image.get_interpretation()?) {
                65_535.0
            } else {
                255.0
            },
        };
        image = ops::flatten_with_opts(&image, &white)?;
    }
    if how.grey {
        image = ops::colourspace(&image, Interpretation::BW)?;
    }
    let resized = across != 1.0 || down != 1.0;
    // What is transparent must not bleed into its neighbours.
    let depth = image.get_format()?;
    let premultiplied = resized && image.image_hasalpha();
    if premultiplied {
        image = ops::cast(&ops::premultiply(&image)?, depth)?;
    }
    if resized {
        let to = ops::ResizeOptions {
            vscale: 1.0 / down,
            kernel: Kernel::Lanczos3,
            ..Default::default()
        };
        image = ops::resize_with_opts(&image, 1.0 / across, &to)?;
    }
    if let Some(angle) = angle {
        // The decoder gives rows from the top; a turn needs them all.
        image = ops::rot(&VipsImage::image_copy_memory(image)?, angle)?;
    }
    if flop {
        image = ops::flip(&image, Direction::Horizontal)?;
    }
    if let Some(Resize {
        width,
        height,
        fit: fit @ (Fit::FrameWhite | Fit::FrameClear),
    }) = how.resize
    {
        image = frame(image, side_of(width), side_of(height), fit)?;
    }
    if let Some(Resize {
        width,
        height,
        fit: Fit::Fill,
    }) = how.resize
    {
        image = crop(image, side_of(width), side_of(height))?;
    }
    if premultiplied {
        image = ops::cast(&ops::unpremultiply(&image)?, depth)?;
    }
    while how.drop_alpha && image.get_bands() > 1 && image.image_hasalpha() {
        let n = image.get_bands() - 1;
        image = ops::extract_band_with_opts(&image, 0, &ops::ExtractBandOptions { n })?;
    }
    Ok(image)
}

fn side_of(length: u32) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}

/// sharp gives its colours in 8 bits and multiplies them for 16.
fn scale_of(image: &VipsImage) -> Vips<f64> {
    Ok(if is_16_bit(image.get_interpretation()?) {
        256.0
    } else {
        1.0
    })
}

/// `smartcrop` to at most `width` by `height`, where libvips finds the most to look at.
fn crop(image: VipsImage, width: i32, height: i32) -> Vips<VipsImage> {
    let (own_width, own_height) = (image.get_width(), image.get_height());
    if (own_width, own_height) == (width, height) {
        return Ok(image);
    }
    // It looks at the picture before it cuts, and the decoder gives its rows only once.
    let image = VipsImage::image_copy_memory(image)?;
    let (width, height) = (width.min(own_width), height.min(own_height));
    // `attention` is what libvips does unasked. ⛔ Not by its options: the bindings hand it two numbers where it writes the place it found.
    ops::smartcrop(&image, width, height)
}

/// `embed` in the middle of `width` by `height`.
fn frame(mut image: VipsImage, width: i32, height: i32, fit: Fit) -> Vips<VipsImage> {
    let (own_width, own_height) = (image.get_width(), image.get_height());
    if (own_width, own_height) == (width, height) {
        return Ok(image);
    }
    let one = scale_of(&image)?;
    let shade = if fit == Fit::FrameWhite {
        255.0 * one
    } else {
        0.0
    };
    let space = image.get_interpretation()?;
    if fit == Fit::FrameClear && !image.image_hasalpha() {
        image = ops::bandjoin_const(&image, &mut [255.0 * one])?;
    }
    let mut background = match space {
        // sharp turns the colour into that of the picture. Every other space of three bands that comes here has white where sRGB has it.
        Interpretation::Lab if fit == Fit::FrameWhite => vec![100.0, 0.0, 0.0],
        _ => vec![shade; if image.get_bands() > 2 { 3 } else { 1 }],
    };
    if image.image_hasalpha() {
        background.push(shade);
    }
    let around = ops::EmbedOptions {
        extend: Extend::Background,
        background,
    };
    let (left, top) = ((width - own_width) / 2, (height - own_height) / 2);
    ops::embed_with_opts(
        &image,
        left,
        top,
        width.max(own_width),
        height.max(own_height),
        &around,
    )
}

fn to_output(mut image: VipsImage, wide: bool) -> Vips<VipsImage> {
    if is_16_bit(image.get_interpretation()?) {
        image = ops::cast(&image, BandFormat::Ushort)?;
    }
    if wide {
        let how = ops::IccTransformOptions {
            input_profile: Some("p3".to_owned()),
            intent: Intent::Perceptual,
            ..Default::default()
        };
        image = ops::icc_transform_with_opts(&image, "srgb", &how)?;
    }
    let source_space = image.get_interpretation()?;
    if !matches!(source_space, Interpretation::Srgb) {
        image = ops::colourspace_with_opts(
            &image,
            Interpretation::Srgb,
            &ops::ColourspaceOptions { source_space },
        )?;
    }
    Ok(image)
}

/// The channels where the format has fewer than the image, and the bytes. ⛔ Nothing the file said of itself is kept.
///
/// ⚠️ By the name of the format and not by `ops::pngsave_buffer` and its like: those always name a profile, if only an empty one, and libvips
/// then keeps the one of the photo in spite of `keep=none`.
fn write(image: &VipsImage, how: Draw) -> Vips<(Option<u32>, Vec<u8>)> {
    let to = match how.to {
        Format::Png => {
            ".png[keep=none,compression=6,filter=none,Q=100,effort=7,bitdepth=8,dither=1]"
                .to_owned()
        }
        Format::Webp(q) => format!(".webp[keep=none,Q={q},effort=4,alpha_q=100]"),
        Format::Jpeg(q) => format!(".jpg[keep=none,Q={q},optimize_coding,subsample_mode=on]"),
        Format::FineJpeg(q) => format!(
            ".jpg[keep=none,Q={q},optimize_coding,subsample_mode=off,interlace,trellis_quant,overshoot_deringing,optimize_scans,quant_table=3]"
        ),
        Format::Raw => {
            let image = if how.grey {
                ops::extract_band(image, 0)?
            } else {
                ops::copy(image)?
            };
            let image = ops::cast(&image, BandFormat::Uchar)?;
            // ⛔ Not `image_write_to_memory`: the bindings read a null pointer when that fails.
            return Ok((Some(side(image.get_bands())), ops::rawsave_buffer(&image)?));
        }
    };
    let fewer = matches!(how.to, Format::Jpeg(_) | Format::FineJpeg(_));
    Ok((fewer.then_some(3), image.image_write_to_buffer(&to)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_is_shrunk_while_it_is_read_as_sharp_does() {
        for (shrink, by) in [
            (1.0, 1),
            (1.99, 1),
            (2.0, 1),
            (2.5, 1),
            (3.0, 2),
            (4.9, 2),
            (5.0, 4),
            (8.5, 4),
            (9.0, 8),
            (40.0, 8),
        ] {
            assert_eq!(jpeg_shrink(shrink), by, "{shrink}");
        }
    }
}
