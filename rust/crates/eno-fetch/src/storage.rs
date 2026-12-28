//! Supabase Storage, as `@supabase/storage-js` asks it: the calls the TypeScript app makes, no others.
//!
//! The files of a bucket are asked for at the address the app calls (`call_at`, usually the container next door), and every address that
//! leaves the app is built from the public one.

use std::{fmt, time::Duration};

use js_compat::{json, url::encode_uri};
use serde_json::{Value, json};

use crate::{Bounds, Call, Failure, Fetch, HangUp, Reply};

/// List, remove, sign and download.
const LIMIT: Duration = Duration::from_secs(30);
const UPLOAD_LIMIT: Duration = Duration::from_secs(120);
/// More names than this in one delete are not measured yet.
const NAMES_A_CALL: usize = 100;
/// An answer that is not a file: names, sizes and links.
const ANSWER: usize = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("storage: {0}")]
    Call(#[from] Failure),
    /// The words of the storage server. They can name a file, so they are not part of the printed text.
    #[error("storage answered {status} ({code})")]
    Answered {
        status: u16,
        /// `NoSuchKey`, `Duplicate` and so on, or its own `statusCode`. Empty when the body names none: a gateway in between has answered.
        code: String,
        message: String,
    },
    /// A name that would lead out of its bucket, or none at all.
    #[error("not a file name for storage")]
    BadName,
    #[error("storage gave an answer of another shape")]
    BadAnswer,
}

impl StorageError {
    /// The file is not there, as far as the storage server says so itself.
    #[must_use]
    pub fn is_missing(&self) -> bool {
        match self {
            // Older servers say only 404, also for a bucket that does not exist.
            Self::Answered { code, message, .. } if code == "404" => {
                !message.to_ascii_lowercase().contains("bucket")
            }
            Self::Answered { code, .. } => code == "NoSuchKey",
            _ => false,
        }
    }
}

/// How a file is stored.
#[derive(Clone, Copy, Debug)]
pub struct Upload<'a> {
    pub content_type: &'a str,
    /// Seconds. `0` for everything private: it must not outlive its link in a cache.
    pub cache_seconds: u32,
    /// Replace a file of the same name. The app never does: names are new.
    pub upsert: bool,
}

/// What a browser does with a signed link.
#[derive(Clone, Copy, Debug, Default)]
pub enum Download<'a> {
    #[default]
    Show,
    /// Saves it under the name it is stored under.
    Save,
    SaveAs(&'a str),
}

/// One entry of a folder. A folder in it has no `id`.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub id: Option<String>,
    /// ISO 8601, as the server writes it.
    pub created_at: Option<String>,
    /// `metadata.size`
    pub size: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedUpload {
    pub signed_url: String,
    pub token: String,
}

#[derive(Clone)]
pub struct Storage {
    fetch: Fetch,
    /// `<origin>/storage/v1`
    api: String,
    public: String,
    key: String,
}

impl fmt::Debug for Storage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Storage")
    }
}

impl Storage {
    /// `public`: `NEXT_PUBLIC_SUPABASE_URL`. `call_at`: the storage gateway on our own network, or `None` to use the public address.
    ///
    /// `key` is a login for files only. The key that opens the whole database is refused: this service must never hold it.
    pub fn new(public: &str, call_at: Option<&str>, key: &str) -> Result<Self, String> {
        let key = js_compat::text::trim(key);
        if opens_everything(key) {
            return Err("the storage login must not be the service key".to_owned());
        }
        let fetch = match call_at {
            Some(inside) => Fetch::inside(HangUp::Fails, &[inside])?,
            None => Fetch::public()?,
        };
        let base = |origin: &str| format!("{}/storage/v1", origin.trim_end_matches('/'));
        Ok(Self {
            fetch,
            api: base(call_at.unwrap_or(public)),
            public: base(public),
            key: key.to_owned(),
        })
    }

    #[must_use]
    pub fn bucket<'a>(&'a self, name: &'a str) -> Bucket<'a> {
        Bucket {
            storage: self,
            name,
        }
    }

    async fn ask(&self, call: Call, bounds: Bounds) -> Result<Reply, StorageError> {
        let call = call.secret("apikey", &self.key).bearer(&self.key);
        let reply = self.fetch.send(call, bounds).await?;
        if reply.ok() {
            return Ok(reply);
        }
        let status = reply.status();
        let body = reply
            .json()
            .await
            .ok()
            .filter(Value::is_object)
            .unwrap_or(Value::Null);
        let word = |names: &[&str]| {
            names
                .iter()
                .find_map(|name| body.get(name)?.as_str())
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
        };
        Err(StorageError::Answered {
            status,
            code: word(&["code", "statusCode"]).unwrap_or_default(),
            message: word(&["msg", "message", "error_description", "error"])
                .unwrap_or_else(|| format!("HTTP {status} error")),
        })
    }

    async fn ask_json(&self, call: Call) -> Result<Value, StorageError> {
        let reply = self.ask(call, Bounds::new(LIMIT, ANSWER)).await?;
        Ok(reply.json().await?)
    }
}

/// A Supabase secret of the new kind, or a token whose role passes every row rule.
fn opens_everything(key: &str) -> bool {
    let role = || {
        let claims = js_compat::base64::decode_lenient(key.split('.').nth(1)?);
        let claims = json::parse(&String::from_utf8_lossy(&claims)).ok()?;
        Some(claims.get("role")?.as_str() == Some("service_role"))
    };
    key.starts_with("sb_secret_") || role().unwrap_or(false)
}

/// The files of one bucket: `storage.from(name)`.
#[derive(Clone, Copy, Debug)]
pub struct Bucket<'a> {
    storage: &'a Storage,
    name: &'a str,
}

impl Bucket<'_> {
    pub async fn upload(
        &self,
        path: &str,
        bytes: impl Into<bytes::Bytes>,
        how: Upload<'_>,
    ) -> Result<(), StorageError> {
        // `_removeEmptyFolders`
        let path = path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        let call = Call::post(self.address("object", &path)?)
            .body(how.content_type, bytes)
            .header("cache-control", &format!("max-age={}", how.cache_seconds))
            .header("x-upsert", if how.upsert { "true" } else { "false" });
        let bounds = Bounds::new(UPLOAD_LIMIT, ANSWER);
        self.storage.ask(call, bounds).await?.json().await?;
        Ok(())
    }

    /// The head of the answer: read it with [`Reply::bytes`] or [`Reply::save`]. `most` is the largest file the caller takes.
    pub async fn download(&self, path: &str, most: usize) -> Result<Reply, StorageError> {
        let call = Call::get(self.address("object", path)?);
        // The bound of the call holds for a refusal too, whose words must fit.
        let reply = self.storage.ask(call, Bounds::new(LIMIT, most.max(ANSWER)));
        Ok(reply.await?.at_most(most))
    }

    /// Whether the file is there. `StorageError` when the server did not say.
    pub async fn exists(&self, path: &str) -> Result<bool, StorageError> {
        let call = Call::get(self.address("object/info", path)?);
        match self.storage.ask_json(call).await {
            Ok(_) => Ok(true),
            Err(error) if error.is_missing() => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Deletes and returns the names the server really deleted: a file that was gone already is not among them.
    ///
    /// At most 100 names a call. After an error in a later call the earlier files are gone, so `done` says which.
    pub async fn remove<S: AsRef<str>>(
        &self,
        paths: &[S],
        done: &mut Vec<String>,
    ) -> Result<(), StorageError> {
        // An empty name would mean the whole bucket to some versions of the server. Looked at before the first file goes.
        if paths.iter().any(|path| path.as_ref().is_empty()) {
            return Err(StorageError::BadName);
        }
        let url = self.root("object")?;
        for some in paths.chunks(NAMES_A_CALL) {
            let names: Vec<&str> = some.iter().map(AsRef::as_ref).collect();
            let call =
                Call::new(reqwest::Method::DELETE, url.clone()).json(&json!({ "prefixes": names }));
            let gone = self.storage.ask_json(call).await?;
            let gone = gone.as_array().ok_or(StorageError::BadAnswer)?;
            let names = gone.iter().filter_map(|file| file.get("name")?.as_str());
            done.extend(names.map(str::to_owned));
        }
        Ok(())
    }

    /// The entries of one folder (`""` is the bucket itself) by name.
    pub async fn list(
        &self,
        folder: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Entry>, StorageError> {
        let call = Call::post(self.root("object/list")?).json(&json!({
            "limit": limit, "offset": offset, "sortBy": { "column": "name", "order": "asc" }, "prefix": folder,
        }));
        let found = self.storage.ask_json(call).await?;
        let found = found.as_array().ok_or(StorageError::BadAnswer)?;
        found
            .iter()
            .map(|entry| {
                let word = |name: &str| entry.get(name)?.as_str().map(str::to_owned);
                Ok(Entry {
                    name: word("name").ok_or(StorageError::BadAnswer)?,
                    id: word("id"),
                    created_at: word("created_at"),
                    size: entry.pointer("/metadata/size").and_then(Value::as_f64),
                })
            })
            .collect()
    }

    /// A link to a private file for `seconds`.
    pub async fn signed_url(
        &self,
        path: &str,
        seconds: u32,
        download: Download<'_>,
    ) -> Result<String, StorageError> {
        let call =
            Call::post(self.address("object/sign", path)?).json(&json!({ "expiresIn": seconds }));
        let answer = self.storage.ask_json(call).await?;
        let signed = answer.get("signedURL").and_then(Value::as_str);
        signed
            .map(|signed| self.signed(signed, download))
            .ok_or(StorageError::BadAnswer)
    }

    /// One link per path in the same order; `None` for a file the server does not have.
    pub async fn signed_urls<S: AsRef<str>>(
        &self,
        paths: &[S],
        seconds: u32,
    ) -> Result<Vec<Option<String>>, StorageError> {
        let names: Vec<&str> = paths.iter().map(AsRef::as_ref).collect();
        let call = Call::post(self.root("object/sign")?)
            .json(&json!({ "expiresIn": seconds, "paths": names }));
        let answer = self.storage.ask_json(call).await?;
        let links = answer.as_array().ok_or(StorageError::BadAnswer)?;
        // Matched by name and not by place, so that an answer in another order cannot swap two private files.
        let link = |name: &&str| {
            let of_name = |link: &&Value| link.get("path").and_then(Value::as_str) == Some(name);
            let signed = links.iter().find(of_name)?.get("signedURL")?.as_str()?;
            Some(self.signed(signed, Download::Show))
        };
        Ok(names.iter().map(link).collect())
    }

    /// Lets a browser upload one file under this name.
    pub async fn signed_upload_url(&self, path: &str) -> Result<SignedUpload, StorageError> {
        let call = Call::post(self.address("object/upload/sign", path)?).json(&json!({}));
        let answer = self.storage.ask_json(call).await?;
        let url = answer.get("url").and_then(Value::as_str);
        let url = format!(
            "{}{}",
            self.storage.public,
            url.ok_or(StorageError::BadAnswer)?
        );
        let url = url::Url::parse(&url).map_err(|_| StorageError::BadAnswer)?;
        let token = url.query_pairs().find(|(name, _)| name == "token");
        match token {
            Some((_, token)) if !token.is_empty() => Ok(SignedUpload {
                token: token.into_owned(),
                signed_url: url.into(),
            }),
            _ => Err(StorageError::BadAnswer),
        }
    }

    /// The address of a file in a public bucket. Asks nobody.
    #[must_use]
    pub fn public_url(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        encode_uri(&format!(
            "{}/object/public/{}/{path}",
            self.storage.public, self.name
        ))
    }

    fn root(&self, route: &str) -> Result<String, StorageError> {
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        if self.name.is_empty() || !self.name.bytes().all(plain) {
            return Err(StorageError::BadName);
        }
        Ok(format!("{}/{route}/{}", self.storage.api, self.name))
    }

    /// Refuses a name that a URL parser would turn into another place: `..`, a query, a fragment, also in their encoded forms.
    fn address(&self, route: &str, path: &str) -> Result<String, StorageError> {
        let path = path.trim_start_matches('/');
        let decoded = percent_encoding::percent_decode_str(path).decode_utf8_lossy();
        let steps = |text: &str| {
            text.split(['/', '\\'])
                .any(|part| matches!(part, "." | ".."))
        };
        let odd = |c: char| c.is_control() || matches!(c, '?' | '#' | '\\');
        if path.is_empty() || steps(path) || steps(&decoded) || path.contains(odd) {
            return Err(StorageError::BadName);
        }
        Ok(format!("{}/{path}", self.root(route)?))
    }

    /// `_toSignedUrl`
    fn signed(&self, signed: &str, download: Download<'_>) -> String {
        let (path, query) = signed.split_once('?').unwrap_or((signed, ""));
        let url = unencode_twice(&encode_uri(&format!("{}{path}", self.storage.public)));
        let extra = match download {
            Download::Show => String::new(),
            Download::Save => "download=".to_owned(),
            Download::SaveAs(name) => js_compat::url::stringify_query(&[("download", name)]),
        };
        let query: Vec<&str> = [query, &extra]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        if query.is_empty() {
            url
        } else {
            format!("{url}?{}", query.join("&"))
        }
    }
}

/// `.replace(/%25([0-9A-Fa-f]{2})/g, '%$1')`: the server had encoded that part already.
fn unencode_twice(url: &str) -> String {
    let mut parts = url.split("%25");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let hex = part
            .as_bytes()
            .get(..2)
            .is_some_and(|two| two.iter().all(u8::is_ascii_hexdigit));
        out.push_str(if hex { "%" } else { "%25" });
        out.push_str(part);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tests::{Asked, recording};

    const LOGIN: &str = "a-login-for-files";

    async fn storage(answers: Vec<String>) -> (Storage, Asked) {
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        let (url, asked) = recording(&answers).await;
        let storage = Storage::new("https://files.example", Some(&url), LOGIN).unwrap();
        (storage, asked)
    }

    fn answer(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn a_file_is_stored_with_its_type_and_life() {
        let (storage, asked) =
            storage(vec![answer("200 OK", r#"{"Id":"1","Key":"b/a/x.webp"}"#)]).await;
        let how = Upload {
            content_type: "image/webp",
            cache_seconds: 0,
            upsert: false,
        };
        let bucket = storage.bucket("listings");
        bucket.upload("/a//x.webp", &b"abc"[..], how).await.unwrap();
        let asked = asked.lock().unwrap()[0].to_lowercase();
        assert!(
            asked.starts_with("post /storage/v1/object/listings/a/x.webp http/1.1\r\n"),
            "{asked}"
        );
        for line in [
            "content-type: image/webp",
            "cache-control: max-age=0",
            "x-upsert: false",
            "apikey: a-login-for-files",
            "authorization: bearer a-login-for-files",
        ] {
            assert!(asked.contains(&format!("\r\n{line}\r\n")), "{line}");
        }
        assert!(asked.ends_with("\r\n\r\nabc"));
    }

    #[tokio::test]
    async fn names_are_deleted_a_hundred_at_a_time() {
        let (storage, asked) = storage(vec![
            answer("200 OK", r#"[{"name":"0"},{"name":"7"}]"#),
            answer("200 OK", r#"[{"name":"100"}]"#),
            answer("500 Oops", "no"),
        ])
        .await;
        let names: Vec<String> = (0..201).map(|n| n.to_string()).collect();
        let mut done = Vec::new();
        let error = storage.bucket("listings").remove(&names, &mut done).await;
        assert!(matches!(
            error,
            Err(StorageError::Answered { status: 500, .. })
        ));
        assert_eq!(done, ["0", "7", "100"]);
        let asked = asked.lock().unwrap();
        assert!(asked[0].starts_with("DELETE /storage/v1/object/listings HTTP/1.1"));
        let sizes: Vec<usize> = asked
            .iter()
            .map(|asked| {
                let body = json::parse(asked.split_once("\r\n\r\n").unwrap().1).unwrap();
                body["prefixes"].as_array().unwrap().len()
            })
            .collect();
        assert_eq!(sizes, [100, 100, 1]);
    }

    #[tokio::test]
    async fn only_the_servers_own_word_makes_a_file_missing() {
        for (reply, expected) in [
            (answer("200 OK", "{}"), Some(true)),
            (
                answer(
                    "400 Bad",
                    r#"{"statusCode":"404","code":"NoSuchKey","message":"m"}"#,
                ),
                Some(false),
            ),
            (answer("404 Not Found", "<html>"), None),
            (
                answer(
                    "404 Not Found",
                    r#"{"statusCode":"404","error":"not_found"}"#,
                ),
                Some(false),
            ),
            (answer("404 Not Found", r#"{"code":"NoSuchBucket"}"#), None),
            (
                answer("400 Bad", r#"{"statusCode":"404","error":"not_found"}"#),
                Some(false),
            ),
            (
                answer(
                    "400 Bad",
                    r#"{"statusCode":"404","error":"Bucket not found","message":"Bucket not found"}"#,
                ),
                None,
            ),
            (answer("503 Busy", "{}"), None),
        ] {
            let (storage, _) = storage(vec![reply.clone()]).await;
            assert_eq!(
                storage.bucket("cvs").exists("a.pdf").await.ok(),
                expected,
                "{reply}"
            );
        }
    }

    #[tokio::test]
    async fn links_are_built_from_the_public_address() {
        let (storage, asked) = storage(vec![
            answer("200 OK", r#"{"signedURL":"/object/sign/cvs/a b%20c.pdf?token=t"}"#),
            answer(
                "200 OK",
                r#"[{"path":"b","signedURL":"/object/sign/cvs/b?token=2"},{"path":"a","signedURL":"/object/sign/cvs/a?token=1"},{"path":"c","signedURL":null}]"#,
            ),
            answer("200 OK", r#"{"url":"/object/upload/sign/cvs/a?token=t%2B"}"#),
        ])
        .await;
        let cvs = storage.bucket("cvs");
        assert_eq!(
            cvs.signed_url("a b c.pdf", 600, Download::SaveAs("My CV.pdf"))
                .await
                .unwrap(),
            "https://files.example/storage/v1/object/sign/cvs/a%20b%20c.pdf?token=t&download=My+CV.pdf"
        );
        let link = |name| format!("https://files.example/storage/v1/object/sign/cvs/{name}");
        assert_eq!(
            cvs.signed_urls(&["a", "b", "c"], 60).await.unwrap(),
            [Some(link("a?token=1")), Some(link("b?token=2")), None]
        );
        let upload = cvs.signed_upload_url("a").await.unwrap();
        assert_eq!(upload.token, "t+");
        assert_eq!(
            upload.signed_url,
            "https://files.example/storage/v1/object/upload/sign/cvs/a?token=t%2B"
        );
        assert!(asked.lock().unwrap()[0].ends_with(r#"{"expiresIn":600}"#));
        assert_eq!(
            cvs.public_url("/a/é b.webp"),
            "https://files.example/storage/v1/object/public/cvs/a/%C3%A9%20b.webp"
        );
    }

    #[tokio::test]
    async fn a_name_cannot_leave_its_bucket() {
        let (storage, asked) = storage(vec![]).await;
        for name in [
            "",
            "/",
            "../kyc/x",
            "a/../../kyc/x",
            "a/%2e%2E/x",
            "a/%2e./x",
            "a\\..\\x",
            "x?y",
            "x#y",
            "a\nb",
        ] {
            let refused = storage.bucket("listings").download(name, 10).await;
            assert!(matches!(refused, Err(StorageError::BadName)), "{name}");
        }
        let refused = storage.bucket("a/b").download("x", 10).await;
        assert!(matches!(refused, Err(StorageError::BadName)));
        let refused = storage.bucket("a").remove(&["x", ""], &mut vec![]).await;
        assert!(matches!(refused, Err(StorageError::BadName)));
        assert!(asked.lock().unwrap().is_empty());
    }

    #[test]
    fn the_service_key_is_refused() {
        // {"role":"service_role"} and {"role":"storage"}
        for (key, taken) in [
            ("h.eyJyb2xlIjoic2VydmljZV9yb2xlIn0.s", false),
            ("sb_secret_abc", false),
            ("h.eyJyb2xlIjoic3RvcmFnZSJ9.s", true),
        ] {
            let made = Storage::new("https://files.example", None, key);
            assert_eq!(made.is_ok(), taken, "{key}");
        }
    }
}
