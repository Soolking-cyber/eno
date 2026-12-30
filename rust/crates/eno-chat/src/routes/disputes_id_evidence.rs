//! `src/app/api/disputes/[id]/evidence/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! Pictures for a statement that is still to be written. Each is made anew by the photo process and stored in the private bucket; the answer is
//! the paths, which the statement names, and links for a preview.
//!
//! ⛔ Nothing here is public, and a party stores no more than [`MOST`] pictures a case: the bucket shares its disk with the database.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Bytes,
    extract::{Path, Request, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::EVIDENCE_BUCKET,
};
use eno_db::DbTime;
use eno_guard::{Json, Limit, RateLimiter, code, exports, read_bytes};
use eno_session::admin::Own;
use eno_trust::{
    dispute::{IMAGES_MAX, SIGNED_FOR_S, sign_evidence_urls},
    media::{
        IMG_MAX_BYTES, ImageType, Pixels, img_allowed, sniff_image_type, store_evidence_image,
    },
    storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones},
};
use memchr::{memchr, memmem};
use serde::Serialize;
use serde_json::json;

use super::disputes::{Door, Stop, bad, log_failure, may_write, party, too_often};

/// The case holds the real bound, [`MOST`].
pub(super) const PER_PERSON: Limit = Limit {
    bucket: "dispute-evidence",
    max: 10,
    window_sec: 3600,
    strict: true,
};
/// Three statements' worth: enough for every new try and every picture taken back.
const MOST: usize = IMAGES_MAX * 3;
/// Longer than the window of a case, so that nobody starts anew by waiting.
const COUNTED_FOR: Duration = Duration::from_secs(8 * 24 * 3600);
/// The pictures of one statement, and a frame around them.
const MAX_BODY: usize = IMAGES_MAX * IMG_MAX_BYTES + 1024 * 1024;

/// `pixels`: the photo process, `eno_photos::Photos`. `to_next` hands the request on.
pub fn routes(pixels: impl Pixels + Send + 'static, to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(to_next));
    let pixels = Arc::new(pixels);
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let own = cx.clone();
        let work = async move |me, request| upload(own, pixels, &id, me, request).await;
        door.person(&cx, request, work).await
    };
    let post = exports().post(post).done();
    Router::new().route("/api/disputes/{id}/evidence", post)
}

#[derive(Serialize)]
struct Stored {
    paths: Vec<String>,
    /// Links to them. ⚠️ One that could not be made is missing, so the places are not those of `paths`.
    previews: Vec<String>,
    /// Of the first [`IMAGES_MAX`] files.
    failed: usize,
    /// For each file sent, in its place: the path, or null.
    results: Vec<Option<String>>,
}

async fn upload(
    cx: Cx,
    pixels: Arc<impl Pixels + Send + 'static>,
    id: &str,
    me: Own,
    request: Request,
) -> Result<Response, Stop> {
    let case = party(&cx, id, me).await?;
    may_write(&case)?;
    let (report, me) = (case.report, me.id);
    if !cx.db.check(&PER_PERSON, &me.to_string()).await.allowed {
        return Err(too_often(code!("rate_limited")).into());
    }
    let headers = request.headers().clone();
    // One that says it is too long is refused unread.
    let body = read_bytes(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("invalid_body")))?;
    let files = files(&headers, &body).ok_or(bad(code!("invalid_body")))?;
    if files.is_empty() {
        return Err(bad(code!("empty")).into());
    }
    // To its end, also when the visitor leaves: what is counted is given back, and a stored picture is written down.
    let db = cx.db.clone();
    db.run_to_end(async move {
        let batch = Batch {
            key: format!("dispute-evid:{}:{me}", report.id),
            case: report.id,
            until: report.evidence_until.unwrap_or_else(DbTime::now),
            cx,
        };
        let stored = eno_photos::for_one_request(batch.store(&*pixels, &files)).await?;
        Ok(Json(stored).into_response())
    })
    .await
}

struct Batch {
    cx: Cx,
    case: String,
    /// The count of this party's pictures in this case.
    key: String,
    /// The end of the window.
    until: DbTime,
}

/// How many of the wanted files still fit, when `total` counts them already.
fn fit(want: usize, total: i64) -> usize {
    let over = total.saturating_sub_unsigned(MOST as u64).max(0);
    want.saturating_sub(usize::try_from(over).unwrap_or(usize::MAX))
}

impl Batch {
    async fn store(&self, pixels: &impl Pixels, files: &[File]) -> Result<Stored, Stop> {
        let want = files.len().min(IMAGES_MAX);
        // Counted before anything is stored, so that two requests at once cannot both take the last place.
        let kv = self.cx.db.kv();
        let total = kv.incr_by(&self.key, want as i64, Some(COUNTED_FOR));
        let allowed = fit(want, total.await?);
        if allowed == 0 {
            self.give_back(want).await;
            return Err(too_often(code!("limit_reached")).into());
        }
        let mut results = vec![None; files.len()];
        let done = self.put(pixels, &files[..allowed], &mut results).await;
        let paths: Vec<String> = results.iter().flatten().cloned().collect();
        self.give_back(want - paths.len()).await;
        // Also before an error: nobody learns the names of the files that went in before it.
        if !paths.is_empty()
            && let Err(error) = self.until_attached(&paths).await
        {
            log_failure(&error, "dispute.evidence.tombstone");
        }
        done?;
        Ok(Stored {
            previews: sign_evidence_urls(&self.cx, paths.clone(), SIGNED_FOR_S).await,
            failed: want - paths.len(),
            paths,
            results,
        })
    }

    /// One after the other: each is taken apart in memory.
    async fn put(
        &self,
        pixels: &impl Pixels,
        files: &[File],
        results: &mut [Option<String>],
    ) -> Result<(), Error> {
        let storage = self.cx.storage.as_ref();
        for (file, result) in files.iter().zip(results) {
            let size = file.bytes.len();
            if img_allowed(&file.kind) && size > 0 && size <= IMG_MAX_BYTES {
                *result = store_evidence_image(storage, pixels, &file.bytes, &self.case).await?;
            }
        }
        Ok(())
    }

    /// Without a new end, so that the count ends when it would have.
    async fn give_back(&self, places: usize) {
        if places == 0 {
            return;
        }
        let kv = self.cx.db.kv();
        if let Err(error) = kv.incr_by(&self.key, -(places as i64), None).await {
            log_failure(&error, "dispute.evidence.capRelease");
        }
    }

    /// ⛔ On the list of files to delete at once, because a statement may never come: receipts would stay for good. The hour of grace starts
    /// when the window closes, and the statement takes its pictures off the list.
    async fn until_attached(&self, paths: &[String]) -> Result<(), Error> {
        let file = |path: &String| TombstoneRef {
            bucket: EVIDENCE_BUCKET.to_owned(),
            path: path.clone(),
        };
        let files: Vec<TombstoneRef> = paths.iter().map(file).collect();
        let (cx, until) = (self.cx.clone(), self.until);
        let write = self.cx.db.transaction(move |tx| {
            Box::pin(async move {
                let reason = TombstoneReason::EvidenceUploadPending;
                write_tombstones(&cx, tx, &files, &reason, until, &json!({})).await
            })
        });
        write.await?;
        Ok(())
    }
}

// ── The form ──

/// A file of a form.
#[derive(Clone, Debug, PartialEq, Eq)]
struct File {
    /// What the form calls it, in small letters; empty when nobody can say.
    kind: String,
    bytes: Bytes,
}

/// The files called `files` of `await req.formData()`, as Bun reads one from the stream Next hands over. None where Bun throws.
///
/// ⚠️ The same reader as in `upload.rs` of eno-account, for files only.
fn files(headers: &HeaderMap, body: &Bytes) -> Option<Vec<File>> {
    let kind = headers.get(header::CONTENT_TYPE)?.as_bytes();
    let small = kind.to_ascii_lowercase();
    let says = |what: &[u8]| memmem::find(&small, what).is_some();
    if says(b"application/x-www-form-urlencoded") {
        return Some(Vec::new());
    }
    if !says(b"multipart/form-data") {
        return None;
    }
    match boundary(kind)? {
        // Read as if it were urlencoded, which holds no file.
        [] => Some(Vec::new()),
        boundary => multipart(boundary, body, b"files"),
    }
}

/// The value of the parameter, which may be empty; None if the header ends at its `=`. Quotes count until it is found, and in it a `;`
/// ends it all the same.
fn boundary(kind: &[u8]) -> Option<&[u8]> {
    let (mut quoted, mut escaped) = (false, false);
    let mut parameters = kind.split(|byte| {
        if escaped {
            escaped = false;
        } else if quoted && *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            quoted = !quoted;
        }
        *byte == b';' && !quoted
    });
    parameters.next();
    let value = parameters.find_map(|parameter| {
        let (name, value) = parameter
            .trim_ascii_start()
            .split_at_checked(b"boundary=".len())?;
        name.eq_ignore_ascii_case(b"boundary=").then_some(value)
    })?;
    if value.is_empty() {
        parameters.next()?;
    }
    let value = value.split(|byte| *byte == b';').next()?;
    let bare = match value.strip_prefix(b"\"") {
        Some(rest) => rest.strip_suffix(b"\"")?,
        None => value,
    };
    (bare.len() <= 72).then_some(bare)
}

/// The files of that name. A part without a name is none.
fn multipart(boundary: &[u8], body: &Bytes, wanted: &[u8]) -> Option<Vec<File>> {
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut files = Vec::new();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(memmem::find(part, b"\r\n\r\n")?);
        let mut said = Head::default();
        for line in pieces(head, b"\r\n") {
            let (name, value) = line.split_at(memchr(b':', line)?);
            if name.eq_ignore_ascii_case(b"content-disposition") {
                said.disposition(&value[1..]);
            } else if name.eq_ignore_ascii_case(b"content-type") && said.kind.is_none() {
                said.kind = media_type(&value[1..]);
            }
        }
        if let Some(name) = said.file.filter(|_| said.name == wanted) {
            let value = &value[4..];
            let value = value.strip_suffix(b"\r\n").unwrap_or(value);
            files.push(File {
                kind: file_type(said.kind, name, value),
                bytes: body.slice_ref(value),
            });
        }
    }
    Some(files)
}

/// None for one that names nothing or has a character no media type has.
fn media_type(value: &[u8]) -> Option<String> {
    let value = trim(value, b" ;\t");
    let plain = value.iter().all(|b| (0x20..=0x7e).contains(b));
    let text = std::str::from_utf8(value).ok()?;
    (plain && !text.is_empty()).then(|| text.to_ascii_lowercase())
}

/// Bun keeps a string of up to eight bytes in place, where a NUL ends it. A longer one, and one of eight whose last byte is not ASCII, stays
/// whole.
fn kept(value: &[u8]) -> &[u8] {
    let in_place = value.len() < 8 || (value.len() == 8 && value[7].is_ascii());
    let end = memchr(0, value).filter(|_| in_place);
    &value[..end.unwrap_or(value.len())]
}

/// What the form says, else the ending of the name, else the first bytes. ⚠️ Bun knows a thousand endings; of a file without a type only
/// those of a photo are known here, and the rest are judged by their bytes.
fn file_type(said: Option<String>, name: &[u8], bytes: &[u8]) -> String {
    if let Some(said) = said.filter(|said| !said.starts_with("application/octet-stream")) {
        return said;
    }
    let name = name.rsplit(|b| *b == b'/').next().unwrap_or_default();
    // A dot in front makes no ending.
    let dot = name.iter().rposition(|b| *b == b'.').filter(|at| *at > 0);
    let ending = dot.map_or(&[][..], |at| &name[at + 1..]);
    let by_name = match &*ending.to_ascii_lowercase() {
        b"jpg" | b"jpeg" | b"jpe" => Some(ImageType::Jpeg),
        b"png" => Some(ImageType::Png),
        b"webp" => Some(ImageType::Webp),
        _ => None,
    };
    // By its bytes Bun knows no WebP.
    let by_bytes = || sniff_image_type(bytes).filter(|kind| *kind != ImageType::Webp);
    let kind = by_name.or_else(by_bytes);
    kind.map(ImageType::mime).unwrap_or_default().to_owned()
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = memmem::find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Head<'a> {
    name: &'a [u8],
    file: Option<&'a [u8]>,
    kind: Option<String>,
}

impl<'a> Head<'a> {
    fn disposition(&mut self, line: &'a [u8]) {
        let mut rest = trim(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = trim(parameters, b" \t");
        }
        while let Some(at) = memchr(b'=', rest) {
            let key = trim(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            let value = kept(&rest[..end]);
            if key.eq_ignore_ascii_case(b"name") {
                self.name = value;
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = Some(value);
            }
            if self.file.is_some() && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = memchr(b';', rest) else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

fn trim<'a>(text: &'a [u8], what: &[u8]) -> &'a [u8] {
    let kept = |byte: &u8| !what.contains(byte);
    let start = text.iter().position(kept).unwrap_or(text.len());
    let end = text.iter().rposition(kept).map_or(start, |last| last + 1);
    &text[start..end]
}

#[cfg(test)]
#[path = "disputes_id_evidence_tests.rs"]
mod tests;
