//! `src/lib/kyc/store.ts`: where the photo of a document or a face lives, in the private bucket under its person.
//!
//! The person comes first in the path (`<profile>/identity/…`), so that one prefix finds everything of theirs when an account is erased.

use eno_core::supabase_admin::BUSINESS_VERIFICATION_BUCKET;
use eno_fetch::storage::{Storage, Upload};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::kyc_image::{KycImageError, KycImageKind, normalize_kyc_image};
use crate::visa_image_normalization::Pixels;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredKycImage {
    pub path: String,
    /// Of the stored bytes, not of the upload.
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

/// Always made anew, never stored as uploaded: that drops the place it was taken at and anything hidden in the file.
///
/// `None`: the storage did not take it, and the log says why.
///
/// # Errors
/// What [`normalize_kyc_image`] refuses.
pub async fn store_kyc_image(
    pixels: &impl Pixels,
    storage: &Storage,
    profile: Uuid,
    kind: KycImageKind,
    bytes: &[u8],
) -> Result<Option<StoredKycImage>, KycImageError> {
    let made = normalize_kyc_image(pixels, bytes, kind).await?;
    let mut random = [0; 16];
    if let Err(error) = getrandom::fill(&mut random) {
        tracing::error!(%error, "[kyc] store failed");
        return Ok(None);
    }
    let path = format!(
        "{}{}-{}.jpg",
        kyc_path_prefix(&profile.to_string()),
        kind.as_str(),
        uuid::Builder::from_random_bytes(random).into_uuid()
    );
    let sha256 = Sha256::digest(&made.bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let how = Upload {
        content_type: "image/jpeg",
        cache_seconds: 0,
        upsert: false,
    };
    let bucket = storage.bucket(BUSINESS_VERIFICATION_BUCKET);
    if let Err(error) = bucket.upload(&path, made.bytes, how).await {
        tracing::error!(%error, "[kyc] store failed");
        return Ok(None);
    }
    Ok(Some(StoredKycImage {
        path,
        sha256,
        width: made.width,
        height: made.height,
    }))
}

#[must_use]
pub fn kyc_path_prefix(profile: &str) -> String {
    format!("{profile}/identity/")
}

/// Whether this module wrote the path, for this person. ⛔ An authorisation check: the path comes from the request, and a reviewer later opens
/// what it names. So it describes exactly the names made above and nothing else.
///
/// With a kind only that kind passes: a document sent as the selfie too would match itself perfectly.
#[must_use]
pub fn owns_kyc_path(profile: &str, path: &str, kind: Option<KycImageKind>) -> bool {
    if profile.is_empty() {
        return false;
    }
    let Some(name) = path.strip_prefix(&kyc_path_prefix(profile)) else {
        return false;
    };
    let named = |kind: KycImageKind| {
        name.strip_prefix(kind.as_str())
            .and_then(|rest| rest.strip_prefix('-')?.strip_suffix(".jpg"))
            .is_some_and(is_lower_uuid)
    };
    match kind {
        Some(kind) => named(kind),
        None => KycImageKind::ALL.into_iter().any(named),
    }
}

/// `[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}`
fn is_lower_uuid(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_photos::PhotoError;

    use super::*;
    use crate::kyc_image::tests::Scripted;
    use crate::visa_image_normalization::{Jpeg, Probe};
    use serde_json::Value;
    use std::io::{Read, Write};

    /// `oracle/pure.ts`: the prefix, then person, path, kind, answer. `KYC_PATHS` names the full recording.
    #[test]
    fn every_path_gets_the_answer_of_the_typescript() {
        let text = std::env::var("KYC_PATHS").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_kyc-1-paths.json").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let mut cases: Vec<Vec<Value>> = serde_json::from_str(&text).unwrap();
        let prefix = cases.remove(0);
        assert_eq!(
            prefix[0],
            kyc_path_prefix("6f1a2b3c-1111-4222-8333-444455556666")
        );
        let mut owned = 0;
        for case in &cases {
            let kind = case[2].as_str().map(|k| KycImageKind::parse(k).unwrap());
            let got = owns_kyc_path(case[0].as_str().unwrap(), case[1].as_str().unwrap(), kind);
            assert_eq!(got, case[3].as_bool().unwrap(), "{case:?}");
            owned += u32::from(got);
        }
        assert!(owned > 5 && cases.len() > 300);
    }

    /// A storage server for one upload; returns the head and the body it got.
    fn server(answer: String) -> (Storage, std::thread::JoinHandle<(String, Vec<u8>)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let got = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut all, mut some) = (Vec::new(), [0; 4096]);
            loop {
                let n = stream.read(&mut some).unwrap();
                all.extend_from_slice(&some[..n]);
                let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8(all[..end].to_vec())
                    .unwrap()
                    .to_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "));
                if n == 0 || all.len() >= end + 4 + length.unwrap().parse::<usize>().unwrap() {
                    stream.write_all(answer.as_bytes()).unwrap();
                    return (head, all[end + 4..].to_vec());
                }
            }
        });
        let storage = Storage::new("https://files.example", Some(&url), "a-login").unwrap();
        (storage, got)
    }

    /// The answers beside which `storeKycImage` was run with the real supabase-js (`oracle/upload.ts`), and what it sent.
    #[tokio::test]
    async fn the_jpeg_is_stored_under_its_person() {
        const PERSON: &str = "6f1a2b3c-1111-4222-8333-444455556666";
        let pixels = Scripted {
            probe: Ok(Probe {
                width: Some(900),
                height: Some(1200),
                ..Probe::default()
            }),
            first: Ok(Jpeg {
                bytes: b"abc".to_vec(),
                width: 900,
                height: 1200,
            }),
        };
        for (status, body, stored) in [
            ("200 OK", r#"{"Id":"1","Key":"k"}"#, true),
            ("200 OK", "{}", true),
            ("201 Created", "[]", true),
            ("200 OK", "<html>", false),
            ("400 Bad", r#"{"error":"Duplicate"}"#, false),
            ("500 Oops", "no", false),
            ("403 No", "{}", false),
        ] {
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status}
content-length: {length}

{body}"
            );
            let (storage, got) = server(answer);
            let person = Uuid::parse_str(PERSON).unwrap();
            let made = store_kyc_image(&pixels, &storage, person, KycImageKind::Selfie, b"x")
                .await
                .unwrap();
            let (head, sent) = got.join().unwrap();
            assert_eq!(sent, b"abc");
            let first = head.lines().next().unwrap();
            let path = first
                .strip_prefix("post /storage/v1/object/business-verification/")
                .and_then(|rest| rest.strip_suffix(" http/1.1"))
                .unwrap();
            assert!(owns_kyc_path(PERSON, path, Some(KycImageKind::Selfie)));
            // Version 4, as `randomUUID`.
            assert_eq!(path.as_bytes()[path.len() - 26], b'4', "{path}");
            for line in [
                "content-type: image/jpeg",
                "cache-control: max-age=0",
                "x-upsert: false",
            ] {
                assert!(head.lines().any(|l| l == line), "{line}");
            }
            let expected = StoredKycImage {
                path: path.to_owned(),
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                    .to_owned(),
                width: 900,
                height: 1200,
            };
            assert_eq!(made, stored.then_some(expected), "{status} {body}");
        }
    }

    #[tokio::test]
    async fn a_refused_picture_is_never_sent() {
        let pixels = Scripted {
            probe: Err(PhotoError::refused("no picture")),
            first: Err(PhotoError::refused("not asked")),
        };
        let storage = Storage::new("https://files.example", None, "a-login").unwrap();
        let got =
            store_kyc_image(&pixels, &storage, Uuid::nil(), KycImageKind::Document, b"x").await;
        assert_eq!(got.unwrap_err().message(), "image_decode_failed");
    }
}
