//! `src/app/api/seller/verification/documents/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! A shop owner adds one paper to their business case.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, BodyFault, Json, Limit, code, exports};
use eno_trust::{
    business_verification_service::{append_verification_doc, get_or_create_draft},
    business_verification_store::{
        DocMime, MAX_VERIFICATION_DOC_BYTES, VerificationDocKind, sniff_verification_mime,
        store_verification_doc,
    },
    storage_tombstones::TombstoneReason,
};
use memchr::{memchr, memmem};
use serde_json::json;
use uuid::Uuid;

use super::seller::{Door, Refusal, invalid_body, large_body, own_shop, tombstone};

const PATH: &str = "/api/seller/verification/documents";
const LIMIT: Limit = Limit {
    bucket: "business-verif-doc",
    max: 20,
    window_sec: 3600,
    strict: true,
};
/// The largest paper with the form around it (DECISIONS-2 26).
const MAX_FORM: usize = MAX_VERIFICATION_DOC_BYTES + 64 * 1024;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let add = |me, request| add(own, me, request);
        door.person(&cx, Some(&LIMIT), request, add).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn add(cx: Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let seller = own_shop(&cx.db, me).await?;
    let content_type = request.headers().get(header::CONTENT_TYPE);
    let content_type = content_type.map(|kind| kind.as_bytes().to_vec());
    let (body, taken) = large_body(me, request, MAX_FORM).await?;
    let body = match body {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return Err(too_large()),
        Err(_) => return Err(invalid_body()),
    };
    let form = Form::read(&content_type.unwrap_or_default(), &body).ok_or_else(invalid_body)?;
    let kind = form.text("kind").and_then(VerificationDocKind::parse);
    let bad = |code| ApiError::new(code, StatusCode::BAD_REQUEST);
    let kind = kind.ok_or(bad(code!("invalid_kind")))?;
    let paper = form.file("file").ok_or(bad(code!("invalid_document")))?;
    if paper.len() > MAX_VERIFICATION_DOC_BYTES {
        return Err(too_large());
    }
    // The bytes say what it is, never the name or the type the browser sent.
    let mime = sniff_verification_mime(paper).ok_or(ApiError::new(
        code!("unsupported_file_type"),
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
    ))?;
    let paper = body.slice_ref(paper);
    // It goes on if the visitor leaves: a stored paper must not stay without its case or its note for the sweep.
    let db = cx.db.clone();
    let kept = db.run_to_end(async move {
        let _taken = taken;
        keep(&cx, me, &seller, kind, paper, mime).await
    });
    match kept.await? {
        Kept::Yes => {
            let answer = json!({ "ok": true, "kind": kind });
            Ok((StatusCode::CREATED, Json(answer)).into_response())
        }
        Kept::Locked => {
            let locked = ApiError::new(code!("verification_locked"), StatusCode::CONFLICT);
            Err(locked.into())
        }
        Kept::NotStored => {
            Err(ApiError::new(code!("store_failed"), StatusCode::BAD_GATEWAY).into())
        }
    }
}

/// 400, not 413.
fn too_large() -> Refusal {
    ApiError::new(code!("file_too_large"), StatusCode::BAD_REQUEST).into()
}

enum Kept {
    Yes,
    /// The case is under review, or the shop has its badge.
    Locked,
    NotStored,
}

async fn keep(
    cx: &Cx,
    me: Uuid,
    seller: &str,
    kind: VerificationDocKind,
    paper: Bytes,
    mime: DocMime,
) -> Result<Kept, Error> {
    let Some((case, _)) = get_or_create_draft(&cx.db, seller).await? else {
        return Ok(Kept::Locked);
    };
    let storage = cx.storage.as_ref();
    let storage = storage.ok_or_else(|| Error::Other("no login for files".to_owned()))?;
    let Some(paper) = store_verification_doc(storage, me, kind, paper, mime).await else {
        return Ok(Kept::NotStored);
    };
    let path = paper.path.clone();
    let added = append_verification_doc(&cx.db, &case, paper).await;
    if !matches!(added, Ok(true)) {
        // ⛔ A scan of somebody's papers is in the bucket and nothing names it. The sweep finds this note.
        let reason = TombstoneReason::VerificationDocOrphaned;
        if let Err(error) = tombstone(cx, &path, reason, DbTime::now()).await {
            tracing::error!(op = "business-verification.orphan-tombstone", %error, "a paper without its tombstone");
        }
    }
    Ok(if added? { Kept::Yes } else { Kept::Locked })
}

/// `await request.formData()` as Bun reads it from the stream Next hands over, its liberties included. The twin with texts alone is in
/// `eno-partner`, `routes/oauth_authorize.rs`.
#[derive(Debug, PartialEq)]
struct Form<'a>(Vec<(String, Field<'a>)>);

#[derive(Debug, PartialEq)]
enum Field<'a> {
    Text(String),
    File(&'a [u8]),
}

impl<'a> Form<'a> {
    fn first(&self, name: &str) -> Option<&Field<'a>> {
        Some(&self.0.iter().find(|field| field.0 == name)?.1)
    }

    /// The first field of that name, unless it is a file.
    fn text(&self, name: &str) -> Option<&str> {
        match self.first(name)? {
            Field::Text(text) => Some(text),
            Field::File(_) => None,
        }
    }

    /// The first field of that name, unless it is a text.
    fn file(&self, name: &str) -> Option<&'a [u8]> {
        match self.first(name)? {
            Field::Text(_) => None,
            Field::File(file) => Some(file),
        }
    }

    /// `kind`: the content type. None where JavaScript throws.
    fn read(kind: &[u8], body: &'a [u8]) -> Option<Self> {
        let says = |what: &[u8]| memmem::find(&kind.to_ascii_lowercase(), what).is_some();
        let boundary = if says(b"application/x-www-form-urlencoded") {
            &[]
        } else if says(b"multipart/form-data") {
            boundary(kind)?
        } else {
            return None;
        };
        // Bun reads a multipart form with an empty boundary as urlencoded too.
        if boundary.is_empty() {
            let text = String::from_utf8_lossy(body);
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let fields = url::form_urlencoded::parse(text.as_bytes()).into_owned();
            let fields = fields.map(|(name, value)| (name, Field::Text(value)));
            return Some(Self(fields.collect()));
        }
        multipart(boundary, body).map(Self)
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

fn multipart<'a>(boundary: &[u8], body: &'a [u8]) -> Option<Vec<(String, Field<'a>)>> {
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut fields = Vec::new();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(memmem::find(part, b"\r\n\r\n")?);
        let mut field = Disposition::default();
        for line in pieces(head, b"\r\n") {
            let (name, value) = line.split_at(memchr(b':', line)?);
            if name.eq_ignore_ascii_case(b"content-disposition") {
                field.read(&value[1..]);
            }
        }
        if !field.name.is_empty() {
            let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
            let value = &value[4..];
            let value = value.strip_suffix(b"\r\n").unwrap_or(value);
            let found = if field.file {
                Field::File(value)
            } else {
                Field::Text(text(value))
            };
            fields.push((text(field.name), found));
        }
    }
    Some(fields)
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &[u8]) -> impl Iterator<Item = &'a [u8]> {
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
struct Disposition<'a> {
    name: &'a [u8],
    file: bool,
}

impl<'a> Disposition<'a> {
    fn read(&mut self, line: &'a [u8]) {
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
            if key.eq_ignore_ascii_case(b"name") {
                self.name = &rest[..end];
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = true;
            }
            if self.file && !self.name.is_empty() {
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
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn latin1(text: &str) -> Vec<u8> {
        text.chars().map(|c| u8::try_from(c).unwrap()).collect()
    }

    /// `oracle/forms.ts`: content type, body, and the fields Bun finds, a file as `{"file": bytes}`; null where it throws.
    /// `AREA_SELLER_1_FORMS=<file>`: the whole recording too.
    #[test]
    fn forms_as_bun_reads_them() {
        let mut all = include_str!("../../tests/fixtures/area-seller-1-forms.jsonl").to_owned();
        if let Ok(file) = std::env::var("AREA_SELLER_1_FORMS") {
            all += &std::fs::read_to_string(file).unwrap();
        }
        let (mut count, mut files, mut thrown) = (0, 0, 0);
        for line in all.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let kind = latin1(case[0].as_str().unwrap());
            let body = latin1(case[1].as_str().unwrap());
            let got = Form::read(&kind, &body);
            let shown = got.as_ref().map(|Form(fields)| {
                let fields = fields.iter().map(|(name, field)| match field {
                    Field::Text(text) => json!([name, text]),
                    Field::File(file) => {
                        let file: String = file.iter().copied().map(char::from).collect();
                        json!([name, { "file": file }])
                    }
                });
                fields.collect::<Value>()
            });
            assert_eq!(shown.unwrap_or(Value::Null), case[2], "{line}");
            count += 1;
            thrown += u32::from(got.is_none());
            files += u32::from(got.is_some_and(|form| form.file("file").is_some()));
        }
        println!("{count} forms, {files} with a file, {thrown} thrown");
        assert!(count >= 330 && files >= 19 && thrown >= 130);
    }

    /// A large file is found without a copy, and marks that are nearly a boundary cost no time.
    #[test]
    fn a_large_paper() {
        let mut body =
            b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n\r\n"
                .to_vec();
        let paper = b"\r\n--".repeat(MAX_VERIFICATION_DOC_BYTES / 4);
        body.extend_from_slice(&paper);
        body.extend_from_slice(b"\r\n--x--\r\n");
        let form = Form::read(b"multipart/form-data; boundary=x", &body).unwrap();
        assert!(form.file("file") == Some(&paper[..]));
        assert_eq!(form.text("file"), None);
    }
}
