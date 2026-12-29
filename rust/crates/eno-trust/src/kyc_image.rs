//! `src/lib/kyc/image.ts`: the photo of a document or a face, checked for a human reviewer and made into the JPEG that is stored.

use eno_photos::PhotoError;

use crate::visa_image_normalization::{
    Edges, ImageError, Jpeg, MAX_INTAKE_BYTES, MAX_INTAKE_PIXELS, Pixels, VisaImageKind,
    normalize_visa_image,
};

pub const KYC_MAX_INTAKE_BYTES: usize = MAX_INTAKE_BYTES;

/// Its `message()` is the `code` of the TypeScript error.
pub type KycImageError = ImageError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KycImageKind {
    Document,
    Selfie,
}

impl KycImageKind {
    /// `KYC_IMAGE_KINDS`
    pub const ALL: [Self; 2] = [Self::Document, Self::Selfie];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Selfie => "selfie",
        }
    }

    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == v)
    }

    /// `KYC_MIN_DIMENSIONS`, higher than the visa's: a person reads the number and compares the face.
    #[must_use]
    pub const fn min_dimensions(self) -> Edges {
        match self {
            Self::Document => Edges {
                short: 640,
                long: 960,
            },
            Self::Selfie => Edges {
                short: 720,
                long: 960,
            },
        }
    }
}

/// The resolution is judged on the upload: normalising may shrink a good picture below the floor.
///
/// # Errors
/// [`ImageError::Refused`] with `image_size_invalid`, `image_decode_failed`, `image_dimensions_invalid`, `image_too_small_to_review` or
/// `image_official_limit_failed`; [`ImageError::Pixels`] with the library's text when the header is fine and the pixels are not;
/// [`ImageError::Unavailable`] when the photo process is out of reach.
pub async fn normalize_kyc_image(
    pixels: &impl Pixels,
    input: &[u8],
    kind: KycImageKind,
) -> Result<Jpeg, KycImageError> {
    if input.is_empty() || input.len() > KYC_MAX_INTAKE_BYTES {
        return Err(ImageError::Refused("image_size_invalid"));
    }
    let unreadable = ImageError::Refused("image_decode_failed");
    let Some(probe) = PhotoError::or_refused(pixels.probe(input).await)? else {
        return Err(unreadable);
    };
    let (width, height) = (probe.width.unwrap_or(0), probe.height.unwrap_or(0));
    if u64::from(width) * u64::from(height) > MAX_INTAKE_PIXELS {
        return Err(unreadable);
    }
    if width == 0 || height == 0 {
        return Err(ImageError::Refused("image_dimensions_invalid"));
    }
    // A picture on its side has the same two edges, so its orientation does not matter here.
    let floor = kind.min_dimensions();
    if width.min(height) < floor.short || width.max(height) < floor.long {
        return Err(ImageError::Refused("image_too_small_to_review"));
    }
    // Both kinds: `portrait` means a passport headshot, not a face at arm's length.
    let made = normalize_visa_image(pixels, input, VisaImageKind::Passport).await?;
    Ok(Jpeg {
        bytes: made.output,
        width: made.width,
        height: made.height,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use crate::visa_image_normalization::{Probe, Target};
    use serde::Deserialize;
    use serde_json::{Value, json};

    /// A photo process with one answer to each question.
    pub(crate) struct Scripted {
        pub probe: Result<Probe, PhotoError>,
        pub first: Result<Jpeg, PhotoError>,
    }

    impl Pixels for Scripted {
        async fn probe(&self, _: &[u8]) -> Result<Probe, PhotoError> {
            self.probe.clone()
        }

        async fn first_jpeg(&self, _: &[u8], _: Target, _: u8) -> Result<Jpeg, PhotoError> {
            self.first.clone()
        }

        async fn again(&self, _: &[u8], _: Option<u32>, _: u8) -> Result<Jpeg, PhotoError> {
            self.first.clone()
        }
    }

    #[derive(Deserialize)]
    struct Meta {
        throws: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        pages: Option<u32>,
        orientation: Option<u32>,
    }

    #[derive(Deserialize)]
    struct Out {
        throws: Option<String>,
        length: Option<usize>,
        width: Option<u32>,
        height: Option<u32>,
    }

    /// `oracle/pure.ts`: kind, length of the upload, what sharp says of it, what it makes of it, the answer.
    #[tokio::test]
    async fn every_picture_gets_the_answer_of_the_typescript() {
        type Case = (String, usize, Meta, Out, Value);
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_kyc-1-shots.json"
        ))
        .unwrap();
        assert!(cases.len() > 150);
        for (i, (kind, length, meta, out, answer)) in cases.into_iter().enumerate() {
            let pixels = Scripted {
                probe: match meta.throws {
                    Some(text) => Err(PhotoError::Refused(text)),
                    None => Ok(Probe {
                        format: None,
                        width: meta.width,
                        height: meta.height,
                        pages: meta.pages,
                        orientation: meta.orientation,
                    }),
                },
                first: match out.throws {
                    Some(text) => Err(PhotoError::Refused(text)),
                    None => Ok(Jpeg {
                        bytes: vec![0; out.length.unwrap()],
                        width: out.width.unwrap(),
                        height: out.height.unwrap(),
                    }),
                },
            };
            let kind = KycImageKind::parse(&kind).unwrap();
            let got = match normalize_kyc_image(&pixels, &vec![0; length], kind).await {
                Ok(made) => {
                    json!({ "length": made.bytes.len(), "width": made.width, "height": made.height })
                }
                Err(e) => json!(format!("KycImageError: {}", e.message())),
            };
            assert_eq!(got, answer, "picture {i}");
        }
    }

    #[tokio::test]
    async fn without_the_photo_process_nothing_is_said_about_the_picture() {
        let gone = || PhotoError::Unavailable("no free place".to_owned());
        let probe = Probe {
            width: Some(1200),
            height: Some(1600),
            ..Probe::default()
        };
        let first = Ok(Jpeg {
            bytes: vec![0],
            width: 1200,
            height: 1600,
        });
        for (probe, first) in [(Err(gone()), first), (Ok(probe), Err(gone()))] {
            let pixels = Scripted { probe, first };
            let got = normalize_kyc_image(&pixels, b"x", KycImageKind::Document).await;
            assert_eq!(
                got,
                Err(ImageError::Unavailable("no free place".to_owned()))
            );
        }
    }

    /// The real sharp says `image_decode_failed` to the first and `image_too_small_to_review` to the second (`oracle/pure.ts`).
    #[tokio::test]
    async fn too_many_pixels_come_before_too_narrow() {
        for (height, code) in [
            (500, "image_decode_failed"),
            (400, "image_too_small_to_review"),
        ] {
            let pixels = Scripted {
                probe: Ok(Probe {
                    width: Some(100_000),
                    height: Some(height),
                    ..Probe::default()
                }),
                first: Err(PhotoError::refused("not asked")),
            };
            let got = normalize_kyc_image(&pixels, b"x", KycImageKind::Document).await;
            assert_eq!(got, Err(ImageError::Refused(code)));
        }
    }
}
