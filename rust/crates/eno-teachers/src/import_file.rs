//! `src/lib/teachers/import-file.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.

use axum::body::Bytes;

#[derive(Clone, Debug, PartialEq)]
pub enum ImportFile {
    Pdf(Bytes),
    Image(Bytes),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportFileError {
    Type,
    TooLong,
    Locked,
    Empty,
}

pub async fn read_import_file(raw: Bytes) -> Result<ImportFile, ImportFileError> {
    todo!()
}

pub fn rough_pdf_pages(b: &[u8]) -> usize {
    todo!()
}
