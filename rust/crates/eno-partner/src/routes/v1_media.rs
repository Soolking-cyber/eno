//! `src/app/api/v1/media/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! One photo of a partner, as the field `file` of a form or as the whole body. The photo process makes it anew, eno stores it, and the
//! answer is its address, for `images` of a listing.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_db::RateLimit;
use eno_guard::{BodyFault, ClientIp, bare_500, exports, read_bytes};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_trust::media::{
    IMG_MAX_BYTES, ImageType, Pixels, PutOptions, img_allowed, sniff_image_type,
    store_listing_image,
};
use js_compat::text;
use memchr::{memchr, memmem};
use serde_json::json;

use super::oauth_authorize::{boundary, pieces, trim};

/// Around the photo in a form.
const FRAME: usize = 1 << 20;

const WRONG_FILE: &str = "Image must be JPEG/PNG/WebP and ≤12MB.";
const WRONG_BODY: &str = "Image must be a non-empty JPEG/PNG/WebP ≤12MB.";
const NO_IMAGE: &str = "Send an image as multipart `file` or a raw JPEG/PNG/WebP body.";
const OTHER_BYTES: &str = "The bytes are not a JPEG, PNG or WebP image.";
/// ⚠️ Also when the storage failed, as in TypeScript.
const NOT_STORED: &str = "Could not decode/process the image.";

/// `pixels`: the photo process (package P1). ⚠️ Nothing in the workspace implements it yet, so the server hands it in.
pub fn routes(pixels: impl Pixels + Send + 'static) -> Router<Cx> {
    let pixels = Arc::new(pixels);
    let post = async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, r: Request| {
        post(cx, api, ip, r, pixels).await
    };
    Router::new().route("/api/v1/media", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    pixels: Arc<impl Pixels + Send + 'static>,
) -> Response {
    let headers = request.headers();
    let asked = resolve_api_key(&grants, headers, &ip, Some("media:write"), None).await;
    let (_, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let photo = match photo(request).await {
        Ok(photo) => photo,
        Err(Fault::Refused(message)) => return invalid(&reply, &rate, message),
        Err(Fault::CutOff) => {
            tracing::error!(op = "v1.media", "the body could not be read");
            return bare_500();
        }
    };
    // ⛔ The bytes, not the label, before the photo process sees one.
    if sniff_image_type(&photo).is_none() {
        return invalid(&reply, &rate, OTHER_BYTES);
    }
    keep(cx, pixels, photo, &reply, &rate).await
}

/// Its address, or that it could not be made or stored.
async fn keep(
    cx: Cx,
    pixels: Arc<impl Pixels + Send + 'static>,
    photo: Bytes,
    reply: &PartnerReply,
    rate: &RateLimit,
) -> Response {
    let db = cx.db.clone();
    let stored = db.run_to_end(async move {
        let how = PutOptions {
            path_prefix: "api/",
            before_upload: None,
        };
        let url = store_listing_image(&cx, &*pixels, &photo, true, how).await?;
        Ok::<_, Error>(url)
    });
    let answer = stored.await.map(|url| match url {
        Some(url) => reply.ok(&json!({ "url": url }), Some(rate), StatusCode::OK),
        None => invalid(reply, rate, NOT_STORED),
    });
    or_500(answer, "v1.media")
}

fn invalid(reply: &PartnerReply, rate: &RateLimit, message: &str) -> Response {
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    reply.error(status, "invalid_image", message, Some(rate))
}

#[derive(Debug, PartialEq, Eq)]
enum Fault {
    Refused(&'static str),
    /// The partner's connection ended before the photo did.
    CutOff,
}

async fn photo(request: Request) -> Result<Bytes, Fault> {
    let kind = kind_of(request.headers());
    let (form, most, too_large) = if kind.starts_with("multipart/") {
        (true, IMG_MAX_BYTES + FRAME, WRONG_FILE)
    } else if img_allowed(&kind) {
        (false, IMG_MAX_BYTES, WRONG_BODY)
    } else {
        return Err(Fault::Refused(NO_IMAGE));
    };
    let header = request.headers().get(header::CONTENT_TYPE).cloned();
    let body = match read_bytes(request, most).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return Err(Fault::Refused(too_large)),
        // A form that breaks off is none.
        Err(_) if form => return Err(Fault::Refused(NO_IMAGE)),
        Err(_) => return Err(Fault::CutOff),
    };
    if !form {
        return if body.is_empty() {
            Err(Fault::Refused(WRONG_BODY))
        } else {
            Ok(body)
        };
    }
    let header = header.as_ref().map_or(&[][..], |kind| kind.as_bytes());
    let Some(Some(File { kind, bytes })) = file_of(header, &body) else {
        return Err(Fault::Refused(NO_IMAGE));
    };
    if !img_allowed(&kind) || bytes.is_empty() || bytes.len() > IMG_MAX_BYTES {
        return Err(Fault::Refused(WRONG_FILE));
    }
    Ok(body.slice_ref(bytes))
}

/// The content type without its parameters.
fn kind_of(headers: &HeaderMap) -> String {
    let kind = headers.get(header::CONTENT_TYPE);
    let kind = kind.map_or(&[][..], |kind| kind.as_bytes());
    let kind: String = kind.iter().copied().map(char::from).collect();
    let kind = kind.split(';').next().unwrap_or_default();
    text::to_lower_case(text::trim(kind))
}

// ── The form, as Bun reads it ──

#[derive(Debug, PartialEq, Eq)]
struct File<'a> {
    kind: String,
    bytes: &'a [u8],
}

/// `form.get('file')`: the first field of that name, None if it is a text or missing. Outside, None where Bun throws: for what is no
/// form, and for one that is broken anywhere.
fn file_of<'a>(kind: &[u8], body: &'a [u8]) -> Option<Option<File<'a>>> {
    let form = b"multipart/form-data";
    memmem::find(&kind.to_ascii_lowercase(), form)?;
    let boundary = boundary(kind)?;
    if boundary.is_empty() {
        // Bun reads such a form as if it were urlencoded, and that has no file.
        return Some(None);
    }
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut first = None;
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
        if said.name != b"file" || first.is_some() {
            continue;
        }
        let bytes = &value[4..];
        let bytes = bytes.strip_suffix(b"\r\n").unwrap_or(bytes);
        first = Some(said.file.map(|name| File {
            kind: file_type(said.kind, name, bytes),
            bytes,
        }));
    }
    Some(first.flatten())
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "v1_media_tests.rs"]
mod tests;
