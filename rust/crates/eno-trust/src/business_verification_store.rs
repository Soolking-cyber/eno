//! `src/lib/business-verification-store.ts`: the papers a business sends to be verified, in the private bucket under its owner.
//!
//! They are stored as they came, because a legal document must not be made anew, and many are PDFs. So the leading bytes decide what a file
//! is, never the name or the type the browser says. Only a signed link of ten minutes opens one.
//!
//! `VERIFICATION_DOC_KINDS` is [`VerificationDocKind::parse`]. Without a login for files ([`eno_core::cx::Cx::storage`]) the caller answers
//! as for a failed storage.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use axum::body::Bytes;
use eno_core::supabase_admin::BUSINESS_VERIFICATION_BUCKET;
use eno_db::DbTime;
use eno_fetch::storage::{Download, Storage, StorageError, Upload};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// The bucket has the same limit.
pub const MAX_VERIFICATION_DOC_BYTES: usize = 15 * 1024 * 1024;
/// How long a link opens a paper where the caller names no time.
pub const LINK_SECONDS: u32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerificationDocKind {
    Identity,
    Bank,
    Authorization,
}

impl VerificationDocKind {
    #[must_use]
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "identity" => Some(Self::Identity),
            "bank" => Some(Self::Bank),
            "authorization" => Some(Self::Authorization),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DocMime {
    #[serde(rename = "image/jpeg")]
    Jpeg,
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "application/pdf")]
    Pdf,
}

impl DocMime {
    #[must_use]
    pub fn parse(mime: &str) -> Option<Self> {
        [Self::Jpeg, Self::Png, Self::Pdf]
            .into_iter()
            .find(|known| known.as_str() == mime)
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Pdf => "application/pdf",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Pdf => "pdf",
        }
    }
}

/// One paper, as `SellerVerification.documents` keeps it. The order of the fields is the stored one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationDoc {
    pub kind: VerificationDocKind,
    pub path: String,
    pub mime: DocMime,
    pub sha256: String,
    pub uploaded_at: String,
}

/// What the leading bytes say. `None` for anything but the three types a paper may have.
#[must_use]
pub fn sniff_verification_mime(bytes: &[u8]) -> Option<DocMime> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some(DocMime::Jpeg),
        [0x89, b'P', b'N', b'G', ..] => Some(DocMime::Png),
        [b'%', b'P', b'D', b'F', ..] => Some(DocMime::Pdf),
        _ => None,
    }
}

/// Stores a paper whose type [`sniff_verification_mime`] has found. The owner's id is the folder. `None`: the storage did not take it, and
/// the log says why.
pub async fn store_verification_doc(
    storage: &Storage,
    profile: Uuid,
    kind: VerificationDocKind,
    bytes: Bytes,
    mime: DocMime,
) -> Option<VerificationDoc> {
    let mut random = [0; 16];
    if let Err(error) = getrandom::fill(&mut random) {
        tracing::error!(%error, "[business-verification] store failed");
        return None;
    }
    let name = uuid::Builder::from_random_bytes(random).into_uuid();
    let path = format!("{profile}/{name}.{}", mime.extension());
    let sha256 = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let how = Upload {
        content_type: mime.as_str(),
        // Kept by no cache, where it would outlive its link.
        cache_seconds: 0,
        upsert: false,
    };
    let bucket = storage.bucket(BUSINESS_VERIFICATION_BUCKET);
    if let Err(error) = bucket.upload(&path, bytes, how).await {
        tracing::error!(%error, "[business-verification] store failed");
        return None;
    }
    Some(VerificationDoc {
        kind,
        path,
        mime,
        sha256,
        uploaded_at: DbTime::now().to_string(),
    })
}

/// ⛔ `Unknown` is not `Absent`: a storage that does not answer must never look like a person's paper that is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Present,
    Absent,
    Unknown,
}

pub async fn verification_doc_exists(storage: &Storage, path: &str) -> Presence {
    let bucket = storage.bucket(BUSINESS_VERIFICATION_BUCKET);
    match bucket.exists(path).await {
        Ok(true) => Presence::Present,
        Ok(false) => Presence::Absent,
        Err(error) => {
            tracing::error!(%error, "[business-verification] exists failed");
            Presence::Unknown
        }
    }
}

/// A link for the reviewer that saves the file: a PDF opened in the page could run what is in it.
pub async fn sign_verification_doc(storage: &Storage, path: &str, seconds: u32) -> Option<String> {
    let bucket = storage.bucket(BUSINESS_VERIFICATION_BUCKET);
    match bucket.signed_url(path, seconds, Download::Save).await {
        Ok(link) => Some(link),
        Err(error) => {
            tracing::error!(%error, "[business-verification] sign failed");
            None
        }
    }
}

/// At least one paper may still be there.
#[derive(Debug)]
pub struct RemoveDocsError(StorageError);

impl fmt::Display for RemoveDocsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "verification_docs_remove_failed: {}", self.0)
    }
}

impl std::error::Error for RemoveDocsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// Deletes the papers of a case. One that is gone already is no failure.
///
/// # Errors
/// When the storage fails. ⛔ The caller clears the row's `documents` only after this returns `Ok`: nothing else knows the names.
pub async fn remove_verification_docs(
    storage: &Storage,
    paths: &[String],
) -> Result<(), RemoveDocsError> {
    let bucket = storage.bucket(BUSINESS_VERIFICATION_BUCKET);
    let removed = bucket.remove(paths, &mut Vec::new()).await;
    removed.map_err(RemoveDocsError)
}

/// The stored list, without what is no paper.
#[must_use]
pub fn parse_verification_docs(stored: &Value) -> Vec<VerificationDoc> {
    let docs = stored.as_array().map(Vec::as_slice).unwrap_or_default();
    docs.iter()
        .filter_map(|doc| {
            let text = |name: &str| doc.get(name).and_then(Value::as_str);
            let or_empty = |name: &str| text(name).unwrap_or_default().to_owned();
            Some(VerificationDoc {
                kind: VerificationDocKind::parse(text("kind")?)?,
                path: text("path").filter(|path| !path.is_empty())?.to_owned(),
                mime: DocMime::parse(text("mime")?)?,
                sha256: or_empty("sha256"),
                uploaded_at: or_empty("uploadedAt"),
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread::JoinHandle,
    };

    use serde_json::json;

    use super::*;

    const PERSON: &str = "6f1a2b3c-1111-4222-8333-444455556666";

    fn lines(text: &str) -> impl Iterator<Item = Value> {
        text.lines().map(|line| serde_json::from_str(line).unwrap())
    }

    #[test]
    fn types_as_in_typescript() {
        for case in lines(include_str!("../tests/fixtures/shared-lib-7-sniff.jsonl")) {
            let hex = case[0].as_str().unwrap();
            let bytes: Vec<u8> = (0..hex.len() / 2)
                .map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).unwrap())
                .collect();
            let got = sniff_verification_mime(&bytes).map(DocMime::as_str);
            assert_eq!(got, case[1].as_str(), "{hex}");
        }
    }

    #[test]
    fn lists_as_in_typescript() {
        let mut kept = 0;
        for case in lines(include_str!("../tests/fixtures/shared-lib-7-docs.jsonl")) {
            let got = parse_verification_docs(&case[0]);
            // As text, which holds the order of the fields too.
            assert_eq!(
                serde_json::to_string(&got).unwrap(),
                case[1].to_string(),
                "{case}"
            );
            kept += got.len();
        }
        assert!(kept > 30);
    }

    /// Gives one answer and returns the question: method, address, five headers, body.
    fn server(status: u64, body: String) -> (String, JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let head: Vec<String> = reader
                .by_ref()
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect();
            let header = |name: &str| {
                head.iter()
                    .filter_map(|line| line.split_once(": "))
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value)
            };
            let length = header("content-length").map_or(0, |n| n.parse().unwrap());
            let mut sent = vec![0; length];
            reader.read_exact(&mut sent).unwrap();
            let mut first = head[0].split(' ');
            let asked = json!([
                first.next(),
                first.next(),
                header("content-type"),
                header("cache-control"),
                header("x-upsert"),
                header("apikey"),
                header("authorization"),
                String::from_utf8(sent).unwrap()
            ]);
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
            )
            .unwrap();
            asked
        });
        (origin, asked)
    }

    /// `oracle/storage.ts`: what the real supabase-js asked, was told, and what came of it.
    #[tokio::test]
    async fn asks_and_answers_as_typescript() {
        // The storage client decides on its own when a file is gone (`only_the_servers_own_word_makes_a_file_missing`). ⚠️ These answers are
        // read differently from supabase-js 2.121: the old way to say it (400 with a 404 inside) counts, a bare 404 of a gateway does not.
        let other = [
            (
                400,
                r#"{"statusCode":"404","error":"not_found","message":"Object not found"}"#,
                Presence::Absent,
            ),
            (404, r#"{"message":"gone"}"#, Presence::Unknown),
            (404, "<html>", Presence::Unknown),
            (
                500,
                r#"{"code":"NoSuchKey","message":"m"}"#,
                Presence::Absent,
            ),
        ];
        let (mut compared, mut differed) = (0, 0);
        for case in lines(include_str!("../tests/fixtures/shared-lib-7-storage.jsonl")) {
            let (args, want) = (&case[1], &case[3]);
            let (status, body) = (case[2][0].as_u64().unwrap(), case[2][1].as_str().unwrap());
            let (origin, asked) = server(status, body.to_owned());
            let storage = Storage::new(&origin, Some(&origin), "a-login").unwrap();
            let first = args[0].as_str().unwrap_or_default();
            let mut uuid = String::new();
            let got = match case[0].as_str().unwrap() {
                "store" => {
                    let kind = VerificationDocKind::parse(first).unwrap();
                    let mime = DocMime::parse(args[1].as_str().unwrap()).unwrap();
                    let person = Uuid::parse_str(PERSON).unwrap();
                    let bytes = Bytes::from_static(b"abc");
                    let doc = store_verification_doc(&storage, person, kind, bytes, mime).await;
                    doc.map_or(Value::Null, |mut doc| {
                        let at = std::mem::take(&mut doc.uploaded_at);
                        let ms = js_compat::date::parse(&at).unwrap();
                        #[allow(clippy::cast_possible_truncation)]
                        let written = DbTime::from_millis(ms as i64).unwrap().to_string();
                        uuid = doc.path[PERSON.len() + 1..][..36].to_owned();
                        let mut doc = json!(doc);
                        doc["path"] = doc["path"].as_str().unwrap().replace(&uuid, "UUID").into();
                        doc["uploadedAt"] = (written == at).into();
                        doc
                    })
                }
                "exists" => {
                    let got = verification_doc_exists(&storage, first).await;
                    let known = other.iter().find(|o| (o.0, o.1) == (status, body));
                    if let Some((_, _, answer)) = known {
                        assert_eq!(got, *answer, "{case}");
                        differed += 1;
                        want.clone()
                    } else {
                        json!(format!("{got:?}").to_lowercase())
                    }
                }
                "sign" => {
                    let seconds = u32::try_from(args[1].as_u64().unwrap()).unwrap();
                    let link = sign_verification_doc(&storage, first, seconds).await;
                    json!(link.map(|link| link.replace(&origin, "ORIGIN")))
                }
                "remove" => {
                    let paths: Vec<String> = serde_json::from_value(args[0].clone()).unwrap();
                    match remove_verification_docs(&storage, &paths).await {
                        Ok(()) => Value::Null,
                        Err(error) => {
                            let text = error.to_string();
                            assert!(text.starts_with("verification_docs_remove_failed: "));
                            json!({ "throws": text })
                        }
                    }
                }
                call => panic!("{call}"),
            };
            // An answer without a link is an exception there and `None` here; the free text of an error is ours.
            let want = match (case[0].as_str().unwrap(), &want["throws"]) {
                ("sign", Value::String(_)) => &Value::Null,
                ("remove", Value::String(_)) if got["throws"].is_string() => &got,
                _ => want,
            };
            assert_eq!(got, *want, "{case}");
            compared += 1;
            let Some(question) = case[4].get(0) else {
                continue; // no call, and the server still waits
            };
            let mut asked = asked.join().unwrap();
            let path = asked[1].as_str().unwrap().to_owned();
            if let Some((folder, file)) = path.rsplit_once('/').filter(|_| case[0] == "store") {
                let (name, extension) = file.split_once('.').unwrap();
                let random = Uuid::parse_str(name).unwrap();
                assert_eq!(random.get_version_num(), 4);
                assert!(uuid.is_empty() || uuid == name);
                asked[1] = format!("{folder}/UUID.{extension}").into();
            }
            assert_eq!(asked, *question, "{case}");
        }
        assert!(compared > 60 && differed == other.len(), "{compared}");
    }
}
