//! `src/lib/teachers/import-file.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! A CV as a PDF or a photo of it, told by its bytes, never by its name. ⛔ No ZIP is ever opened here: the browser reads a Word file and
//! sends its text.
//!
//! The pixels are the work of the photo process (crate `eno-photos`), behind [`ImportPixels`].

#![warn(unused, clippy::all, clippy::todo)]

use axum::body::Bytes;
use eno_photos::{PhotoError, Photos};

use crate::cv_store::looks_like_pdf;
pub use crate::import_limits::{IMPORT_MAX_BYTES, IMPORT_MAX_PDF_PAGES, IMPORT_MAX_TEXT_CHARS};

/// What the model may read.
#[derive(Clone, PartialEq, Eq)]
pub enum ImportFile {
    /// As it was sent.
    Pdf(Bytes),
    /// A JPEG, written anew: where a photo was taken never leaves the server.
    Image(Bytes),
}

/// It is somebody's CV.
impl std::fmt::Debug for ImportFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pdf(_) => "Pdf",
            Self::Image(_) => "Image",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportFileError {
    Type,
    TooLong,
    Locked,
    Empty,
    /// The photo process is out of reach: a 503, as when no model answers. Nothing is wrong with the file.
    Unavailable,
}

impl ImportFileError {
    /// The code the route answers.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Type => "import_type",
            Self::TooLong => "import_too_long",
            Self::Locked => "import_locked",
            Self::Empty => "import_empty",
            Self::Unavailable => "import_capacity",
        }
    }

    /// And its status (`src/app/api/teachers/me/import/route.ts`).
    #[must_use]
    pub const fn status(self) -> u16 {
        match self {
            Self::Type | Self::Empty => 415,
            Self::TooLong => 413,
            Self::Locked => 422,
            Self::Unavailable => 503,
        }
    }
}

/// The photo process.
pub trait ImportPixels: Sync {
    /// `sharp(photo, { limitInputPixels: 25_000_000, failOn: 'error' }).rotate().resize({ width: 2000, height: 2000, fit: 'inside',
    /// withoutEnlargement: true }).flatten({ background: '#ffffff' }).jpeg({ quality: 85 })`, without any metadata. An error, also for what
    /// is no image, is the text of the library.
    fn for_import(&self, photo: Bytes) -> impl Future<Output = Result<Bytes, PhotoError>> + Send;
}

impl ImportPixels for Photos {
    async fn for_import(&self, photo: Bytes) -> Result<Bytes, PhotoError> {
        Ok(self.for_import(&photo).await?.into())
    }
}

/// # Errors
/// Why the model may not read it.
pub async fn read_import_file(
    raw: Bytes,
    pixels: &impl ImportPixels,
) -> Result<ImportFile, ImportFileError> {
    if raw.is_empty() {
        return Err(ImportFileError::Empty);
    }
    if looks_like_pdf(&raw) {
        return if is_locked(&raw) {
            Err(ImportFileError::Locked)
        } else if rough_pdf_pages(&raw) > IMPORT_MAX_PDF_PAGES {
            Err(ImportFileError::TooLong)
        } else {
            Ok(ImportFile::Pdf(raw))
        };
    }
    if !is_photo(&raw) {
        return Err(ImportFileError::Type);
    }
    let image = pixels.for_import(raw).await;
    image.map(ImportFile::Image).map_err(|error| match error {
        PhotoError::Refused(_) => ImportFileError::Type,
        PhotoError::Unavailable(_) => ImportFileError::Unavailable,
    })
}

/// JPEG, PNG or WebP, each with at least one byte after its mark.
fn is_photo(b: &[u8]) -> bool {
    (b.len() > 3 && b.starts_with(b"\xff\xd8\xff"))
        || (b.len() > 8 && b.starts_with(b"\x89PNG"))
        || (b.len() > 12 && b.starts_with(b"RIFF") && b[8..].starts_with(b"WEBP"))
}

/// The pages of a PDF whose objects are not packed; others count as none. `/\/Type\s*\/Page(?![a-zA-Z])/g`
#[must_use]
pub fn rough_pdf_pages(b: &[u8]) -> usize {
    let is_page = |rest: &&[u8]| {
        let after = skip(rest, is_js_space).strip_prefix(b"/Page");
        after.is_some_and(|after| !after.first().is_some_and(u8::is_ascii_alphabetic))
    };
    after_each(b, b"/Type").filter(is_page).count()
}

/// A password, or rights the model would refuse: `/\/Encrypt\s+\d+\s+\d+\s+R|\/Encrypt\s*<</`
fn is_locked(b: &[u8]) -> bool {
    after_each(b, b"/Encrypt").any(|rest| {
        let number = |rest| some(some(rest, is_js_space)?, |b| b.is_ascii_digit());
        let object = |rest| some(number(number(rest)?)?, is_js_space);
        object(rest).is_some_and(|rest| rest.starts_with(b"R"))
            || skip(rest, is_js_space).starts_with(b"<<")
    })
}

/// What follows each place where `word` stands.
fn after_each<'a>(b: &'a [u8], word: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let slashes = b.iter().enumerate().filter(|(_, b)| **b == b'/');
    slashes.filter_map(move |(at, _)| b[at..].strip_prefix(word))
}

/// `\s` of JavaScript, each byte one Latin-1 character.
fn is_js_space(b: u8) -> bool {
    matches!(b, b'\t'..=b'\r' | b' ' | 0xa0)
}

fn skip(b: &[u8], wanted: fn(u8) -> bool) -> &[u8] {
    let end = b.iter().position(|b| !wanted(*b)).unwrap_or(b.len());
    &b[end..]
}

/// [`skip`], but at least one.
fn some(b: &[u8], wanted: fn(u8) -> bool) -> Option<&[u8]> {
    let rest = skip(b, wanted);
    (rest.len() < b.len()).then_some(rest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize;

    use super::*;

    /// Says what it was given, or refuses.
    struct Fake(bool);

    impl ImportPixels for Fake {
        async fn for_import(&self, photo: Bytes) -> Result<Bytes, PhotoError> {
            self.0
                .then(|| [b"jpeg of ".as_slice(), &photo].concat().into())
                .ok_or_else(|| PhotoError::refused("broken"))
        }
    }

    struct Gone;

    impl ImportPixels for Gone {
        async fn for_import(&self, _: Bytes) -> Result<Bytes, PhotoError> {
            Err(PhotoError::Unavailable("no free place".to_owned()))
        }
    }

    #[tokio::test]
    async fn without_the_photo_process_the_file_is_not_called_wrong() {
        let photo = Bytes::from_static(b"\xff\xd8\xff\xe0 a photo");
        let read = read_import_file(photo, &Gone).await;
        assert_eq!(read, Err(ImportFileError::Unavailable));
        let told = (
            ImportFileError::Unavailable.as_str(),
            ImportFileError::Unavailable.status(),
        );
        assert_eq!(told, ("import_capacity", 503));
    }

    #[derive(Deserialize)]
    struct Case {
        /// One byte in each character.
        file: String,
        pages: usize,
        /// A code, `pdf`, or `image` for whatever sharp was asked to draw.
        read: String,
    }

    /// Recorded by `oracle/pure.ts`, with a stand-in for sharp. `AREA_TEACHERS_3_FULL`: the folder with the whole recordings, unpacked.
    #[tokio::test]
    async fn files_as_the_typescript() {
        let recorded = std::env::var("AREA_TEACHERS_3_FULL").map_or_else(
            |_| include_str!("../tests/fixtures/area-teachers-3-files.jsonl").to_owned(),
            |folder| std::fs::read_to_string(format!("{folder}/files.jsonl")).unwrap(),
        );
        let mut seen = std::collections::HashMap::new();
        for line in recorded.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            let file: Vec<u8> = case
                .file
                .chars()
                .map(|c| u8::try_from(c).unwrap())
                .collect();
            let file = Bytes::from(file);
            assert_eq!(rough_pdf_pages(&file), case.pages, "{line}");
            let read = read_import_file(file.clone(), &Fake(true)).await;
            let name = match &read {
                Ok(ImportFile::Pdf(same)) => {
                    assert_eq!(same, &file);
                    "pdf"
                }
                Ok(ImportFile::Image(drawn)) => {
                    assert_eq!(drawn[..], [b"jpeg of ".as_slice(), &file].concat());
                    let refused = read_import_file(file, &Fake(false)).await;
                    assert_eq!(refused, Err(ImportFileError::Type));
                    "image"
                }
                Err(error) => error.as_str(),
            };
            assert_eq!(name, case.read, "{line}");
            *seen.entry(case.read).or_insert(0) += 1;
        }
        assert_eq!(seen.len(), 6, "{seen:?}");
    }

    #[test]
    fn nothing_prints_a_cv() {
        let file = ImportFile::Pdf(Bytes::from_static(b"%PDF-secret"));
        assert_eq!(format!("{file:?}"), "Pdf");
    }
}
