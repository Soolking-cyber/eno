//! What the service and its photo process (`rust/photo-helper`) say to each other: one [`Job`] and the bytes of a photo go in, one [`Answer`]
//! and the bytes it made come out. The process then ends.
//!
//! A message is the length of its head (four bytes, little end first), the head as JSON, and the bytes up to the end of the stream.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The longest head either side reads.
const MOST_HEAD: usize = 16 * 1024;

/// `failOn` of sharp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailOn {
    /// Damage in the pixels. What a library only warns about is let through.
    Error,
    /// The default of sharp.
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// `limitInputPixels`: a photo with more is refused after its header.
    pub most_pixels: u64,
    pub fail_on: FailOn,
    pub task: Task,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    /// `metadata()`
    Probe,
    /// `stats().entropy`
    Entropy,
    Draw(Draw),
    Listing(Listing),
}

/// All that is made of the photo of a listing, in one go: upright within `edge` by `edge`, on white, and of that picture the WebP and the
/// greys. The same bytes as a [`Draw`] for each, with a PNG between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub edge: u32,
    pub quality: u8,
}

/// One chain of calls on sharp. sharp has its own order for them, whatever the order they are written in, and so has this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    /// `rotate()` without an angle: as the EXIF orientation says.
    pub turn: bool,
    /// `extract(..)` with nothing that changes the size.
    pub cut: Option<Cut>,
    pub resize: Option<Resize>,
    /// `flatten({ background: '#ffffff' })`
    pub on_white: bool,
    /// `greyscale()`
    pub grey: bool,
    /// `removeAlpha()`
    pub drop_alpha: bool,
    /// Dots per inch, for a drawing; sharp's default is 72.
    pub density: u32,
    pub to: Format,
}

impl Draw {
    #[must_use]
    pub const fn to(to: Format) -> Self {
        Self {
            turn: false,
            cut: None,
            resize: None,
            on_white: false,
            grey: false,
            drop_alpha: false,
            density: 72,
            to,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resize {
    pub width: u32,
    pub height: u32,
    pub fit: Fit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// `fit: 'inside', withoutEnlargement: true`
    Within,
    /// `fit: 'fill'`
    Stretch,
    /// `fit: 'cover', position: 'attention'`: small ones are enlarged, and what is too much is cut off where the least is to be seen.
    /// Only with [`Draw::on_white`]: of a picture that is still transparent sharp would look at other pixels.
    Fill,
    /// `fit: 'contain'` on white
    FrameWhite,
    /// `fit: 'contain'` on nothing
    FrameClear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// `png()`
    Png,
    /// `webp({ quality })`
    Webp(u8),
    /// `jpeg({ quality })`
    Jpeg(u8),
    /// `jpeg({ quality, mozjpeg: true, chromaSubsampling: '4:4:4' })`
    FineJpeg(u8),
    /// `raw()`: one byte a channel, row after row.
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Probe(Probe),
    /// The bits of a double, so that no digit is lost.
    Entropy(u64),
    /// The picture follows.
    Drawn(Drawn),
    /// First 9 by 8 grey pixels, then all of them in grey, one byte each, then the WebP.
    Listed(Drawn),
    /// The photo is at fault: the text of the library.
    Refused(String),
    /// The process is at fault, not the photo.
    Broken(String),
}

/// What a header says; the sizes are those before the turn that `orientation` asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    /// The name sharp uses: `jpeg`, `png`, `webp`, `heif`…
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub pages: Option<u32>,
    /// EXIF, 1 to 8.
    pub orientation: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drawn {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
}

/// The head of a message, its length in front.
///
/// # Errors
/// The text of the JSON writer, or that the head is too long.
pub fn head(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let length = u32::try_from(json.len()).ok();
    let length = length.filter(|_| json.len() <= MOST_HEAD);
    let mut out = length.ok_or("a long head")?.to_le_bytes().to_vec();
    out.extend(json);
    Ok(out)
}

/// A message, taken apart.
///
/// # Errors
/// What is wrong with it.
pub fn parse<T: DeserializeOwned>(message: &[u8]) -> Result<(T, &[u8]), String> {
    let (length, rest) = message.split_first_chunk().ok_or("no head")?;
    let length = u32::from_le_bytes(*length) as usize;
    let split = rest.split_at_checked(length);
    let (json, body) = split.filter(|_| length <= MOST_HEAD).ok_or("a cut head")?;
    let head = serde_json::from_slice(json).map_err(|error| error.to_string())?;
    Ok((head, body))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_back() {
        let said = Answer::Entropy(7.1_f64.to_bits());
        let mut message = head(&said).unwrap();
        message.extend(b"bytes");
        assert_eq!(parse(&message).unwrap(), (said, &b"bytes"[..]));
        for cut in 0..message.len() - 5 {
            assert!(parse::<Answer>(&message[..cut]).is_err(), "{cut}");
        }
        assert!(parse::<Answer>(&[0xff; 64]).is_err());
        assert!(head(&Answer::Refused("x".repeat(MOST_HEAD))).is_err());
    }
}
