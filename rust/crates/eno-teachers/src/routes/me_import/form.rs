//! `new Response(body, { headers: { 'content-type': type } }).formData()`, as Bun 1.5.0 answers it.
//!
//! ⚠️ Nearly the same reading stands in the upload routes of other crates (`eno-account`, `eno-chat`, `eno-concierge`, `eno-partner`): one
//! shared reader would belong into `eno-guard`.

use axum::body::Bytes;

/// `None` as the value: a file, which is no text.
pub(crate) struct Form(Vec<(String, Field)>);

pub(crate) enum Field {
    Text(String),
    /// A part with a `filename`, an empty one too.
    File(Bytes),
}

impl Form {
    /// `None` where `formData()` throws.
    pub(crate) fn read(kind: &[u8], body: &Bytes) -> Option<Self> {
        let small = kind.to_ascii_lowercase();
        let says = |what: &[u8]| find(&small, what).is_some();
        if says(b"application/x-www-form-urlencoded") {
            let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
            let text = String::from_utf8_lossy(body);
            let fields = url::form_urlencoded::parse(text.as_bytes()).into_owned();
            let fields = fields.map(|(name, value)| (name, Field::Text(value)));
            return Some(Self(fields.collect()));
        }
        if !says(b"multipart/form-data") {
            return None;
        }
        // ⚠️ An empty boundary is one like any other here, where Bun has the body whole. `req.formData()`, which reads a stream, takes such
        // a form for urlencoded: a shared reader needs both.
        multipart(boundary(kind)?, body).map(Self)
    }

    /// `form.get(name)`: the first of that name.
    pub(crate) fn get(&self, name: &str) -> Option<&Field> {
        let found = self.0.iter().find(|(known, _)| known == name);
        found.map(|(_, field)| field)
    }

    /// `form.get(name)` where only a text counts.
    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Field::Text(text) => Some(text),
            Field::File(_) => None,
        }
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

fn multipart(boundary: &[u8], body: &Bytes) -> Option<Vec<(String, Field)>> {
    let close = [b"--", boundary, b"--"].concat();
    let end = body.windows(close.len()).rposition(|w| w == close)?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut fields = Vec::new();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(find(part, b"\r\n\r\n")?);
        let mut said = Head::default();
        for line in pieces(head, b"\r\n") {
            let at = line.iter().position(|b| *b == b':')?;
            if line[..at].eq_ignore_ascii_case(b"content-disposition") {
                said.disposition(&line[at + 1..]);
            }
        }
        if said.name.is_empty() {
            continue;
        }
        let value = &value[4..];
        let value = value.strip_suffix(b"\r\n").unwrap_or(value);
        let field = if said.file {
            Field::File(body.slice_ref(value))
        } else {
            Field::Text(String::from_utf8_lossy(value).into_owned())
        };
        let name = String::from_utf8_lossy(said.name).into_owned();
        fields.push((name, field));
    }
    Some(fields)
}

/// Where `mark` begins in `text`. `mark` is never empty.
fn find(text: &[u8], mark: &[u8]) -> Option<usize> {
    let first = *mark.first()?;
    let mut from = 0;
    loop {
        // The first byte is looked for alone: a file has megabytes.
        from += text.get(from..)?.iter().position(|b| *b == first)?;
        if text[from..].starts_with(mark) {
            return Some(from);
        }
        from += 1;
    }
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

fn strip<'a>(text: &'a [u8], set: &[u8]) -> &'a [u8] {
    let kept = |b: &u8| !set.contains(b);
    let from = text.iter().position(kept).unwrap_or(text.len());
    let to = text.iter().rposition(kept).map_or(from, |at| at + 1);
    &text[from..to]
}

/// Bun keeps a string of up to eight bytes in place, where a NUL ends it. A longer one, and one of eight whose last byte is not ASCII, stays
/// whole.
fn kept(value: &[u8]) -> &[u8] {
    let in_place = value.len() < 8 || (value.len() == 8 && value[7].is_ascii());
    let end = value.iter().position(|b| *b == 0).filter(|_| in_place);
    &value[..end.unwrap_or(value.len())]
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Head<'a> {
    name: &'a [u8],
    file: bool,
}

impl<'a> Head<'a> {
    fn disposition(&mut self, line: &'a [u8]) {
        let mut rest = strip(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = strip(parameters, b" \t");
        }
        while let Some(at) = rest.iter().position(|b| *b == b'=') {
            let key = strip(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            if key.eq_ignore_ascii_case(b"name") {
                self.name = kept(&rest[..end]);
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = true;
            }
            if self.file && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = rest.iter().position(|b| *b == b';') else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
