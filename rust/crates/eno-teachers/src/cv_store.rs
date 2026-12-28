//! `src/lib/teachers/cv-store.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! Teacher CVs: PDF only, in a private bucket, read only through a short signed link that downloads. The type and the name a
//! browser sends are never trusted.

use std::sync::LazyLock;

use axum::body::Bytes;
use eno_base::teachers_constants::TEACHER_CV_MAX_BYTES;
use eno_core::supabase_admin::TEACHER_CVS_BUCKET;
use eno_fetch::storage::{Download, Storage, Upload};
use js_compat::text::{to_lower_case, trim, utf16_truncate};
use regress::Regex;

pub const MAX_CV_BYTES: usize = TEACHER_CV_MAX_BYTES;

const LINK_SECONDS: u32 = 600;

/// In UTF-16 units, without the ending that may follow.
const NAME_LENGTH: usize = 80;

/// The first bytes of a PDF.
pub fn looks_like_pdf(b: &[u8]) -> bool {
    b.starts_with(b"%PDF-")
}

/// Under the caller's own profile id: the prefix is the proof of ownership. A token of another account names a file this one never
/// uploaded.
pub fn cv_path_for(profile_id: &str, token: &str) -> String {
    format!("{profile_id}/{token}.pdf")
}

/// What a file name may not keep. `None` only if it does not compile, and a test says it does.
static NOT_IN_A_NAME: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[^\p{L}\p{N} ._()-]+", "u").ok());

/// A name to show and to save under, that cannot carry a path, a header break or a script. `None` for a value that is no text.
pub fn safe_cv_file_name(raw: Option<&str>) -> String {
    let base = raw
        .and_then(|name| name.rsplit(['/', '\\']).next())
        .unwrap_or_default();
    let kept = NOT_IN_A_NAME
        .as_ref()
        .map(|not| not.replace_all(base, ""))
        .unwrap_or_default();
    // The only white space left is the space.
    let words: Vec<&str> = kept.split(' ').filter(|word| !word.is_empty()).collect();
    let clean = utf16_truncate(trim(&words.join(" ")), NAME_LENGTH);
    if clean.is_empty() {
        "cv.pdf".to_owned()
    } else if to_lower_case(&clean).ends_with(".pdf") {
        clean
    } else {
        format!("{clean}.pdf")
    }
}

/// Stores a checked PDF at a path chosen before, so that the caller can note it for deletion first. `false` when it is not stored, also
/// when the path is taken.
pub async fn upload_teacher_cv(st: &Storage, path: &str, bytes: Bytes) -> bool {
    let how = Upload {
        content_type: "application/pdf",
        // Never in a cache for longer than its link.
        cache_seconds: 0,
        upsert: false,
    };
    let bucket = st.bucket(TEACHER_CVS_BUCKET);
    bucket.upload(path, bytes, how).await.is_ok()
}

/// A link for ten minutes. The caller has checked that this person may read the CV.
pub async fn sign_teacher_cv(st: &Storage, path: &str, file_name: &str) -> Option<String> {
    let download = if file_name.is_empty() {
        Download::Show
    } else {
        Download::SaveAs(file_name)
    };
    let bucket = st.bucket(TEACHER_CVS_BUCKET);
    bucket.signed_url(path, LINK_SECONDS, download).await.ok()
}

/// The cases of `f` that `oracle/cv.ts` recorded. With `ENO_TEACHERS_1_CV` the full recording, unpacked.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) fn recorded(f: &str) -> Vec<serde_json::Value> {
    let full = std::env::var("ENO_TEACHERS_1_CV").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    full.as_deref()
        .unwrap_or(include_str!(
            "../tests/fixtures/shared-lib_teachers-1-cv.jsonl"
        ))
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .filter(|case| case["f"] == f)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn names_paths_and_first_bytes() {
        assert!(NOT_IN_A_NAME.is_some());
        let cases = recorded("name");
        assert!(cases.len() >= 100);
        for case in cases {
            assert_eq!(
                safe_cv_file_name(case["in"].as_str()),
                case["out"],
                "{case}"
            );
        }
        for case in recorded("pdf") {
            let bytes = case["in"].as_str().unwrap().as_bytes();
            assert_eq!(looks_like_pdf(bytes), case["out"], "{case}");
        }
        for case in recorded("path") {
            let part = |i: usize| case["in"][i].as_str().unwrap();
            assert_eq!(cv_path_for(part(0), part(1)), case["out"]);
        }
    }

    /// Answers one request and gives back what was asked. Status 0: hangs up without an answer.
    fn stand_in(reply: &Value) -> (String, thread::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (status, body) = (
            reply["status"].as_u64().unwrap(),
            reply["body"].as_str().unwrap().to_owned(),
        );
        let served = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let (head, content) = loop {
                let mut some = [0; 4096];
                let n = stream.read(&mut some).unwrap();
                got.extend_from_slice(&some[..n]);
                let text = String::from_utf8(got.clone()).unwrap();
                if let Some((head, content)) = text.split_once("\r\n\r\n") {
                    let length = header(head, "content-length");
                    let length: usize = length.as_str().unwrap().parse().unwrap();
                    if content.len() == length {
                        break (head.to_owned(), content.to_owned());
                    }
                }
                assert!(n > 0, "the request was cut");
            };
            if status > 0 {
                let length = body.len();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\r\n{body}"
                )
                .unwrap();
            }
            let names = [
                "apikey",
                "authorization",
                "content-type",
                "cache-control",
                "x-upsert",
            ];
            let headers: serde_json::Map<_, _> = names
                .iter()
                .map(|name| ((*name).to_owned(), header(&head, name)))
                .collect();
            let mut line = head.split(' ');
            json!({ "method": line.next(), "path": line.next(), "headers": headers, "body": content })
        });
        (url, served)
    }

    fn header(head: &str, name: &str) -> Value {
        let value = head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .find(|(n, _)| n.eq_ignore_ascii_case(name));
        value.map_or(Value::Null, |(_, v)| json!(v))
    }

    /// The same answers of the storage server, and it was asked the same as by `storage-js`.
    #[tokio::test]
    async fn the_storage_is_asked_as_by_the_typescript() {
        let mut cases = recorded("upload");
        cases.extend(recorded("sign"));
        assert_eq!(cases.len(), 18);
        for case in cases {
            let reply = &case["in"]["reply"];
            let (url, served) = stand_in(reply);
            let storage =
                Storage::new("https://files.example", Some(&url), "a-login-for-files").unwrap();
            let arg = |i: usize| case["in"]["args"][i].as_str().unwrap().to_owned();
            let result = if case["f"] == "upload" {
                json!(upload_teacher_cv(&storage, &arg(0), arg(1).into()).await)
            } else {
                json!(sign_teacher_cv(&storage, &arg(0), &arg(1)).await)
            };
            assert_eq!(result, case["out"]["result"], "{case}");
            let asked = served.join().unwrap();
            if reply["status"] != 0 {
                assert_eq!(json!([asked]), case["out"]["asked"], "{case}");
            }
        }
    }
}
