//! A message as a mail server takes it: what nodemailer composes for `lib/mail.ts`. Resend gets JSON and does this itself.

use js_compat::{base64, text::is_space};
use time::OffsetDateTime;

use super::MailMessage;

pub(super) struct Envelope {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) message: String,
}

/// The longest line of a body or a header.
const LINE: usize = 76;

/// Written here, never taken from [`MailMessage::headers`].
const OWN: [&str; 8] = [
    "from",
    "to",
    "subject",
    "date",
    "message-id",
    "mime-version",
    "content-type",
    "content-transfer-encoding",
];

/// `None` for an address or a header name that cannot be written. `id` is random: the message's name and what separates its parts.
pub(super) fn compose(
    from: &str,
    message: &MailMessage,
    id: &str,
    now: OffsetDateTime,
) -> Option<Envelope> {
    let (from, to) = (Mailbox::parse(from)?, Mailbox::parse(&message.to)?);
    let mut out = String::new();
    for (name, value) in &message.headers {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic() && b != b':') {
            return None;
        }
        if !OWN.iter().any(|own| name.eq_ignore_ascii_case(own)) {
            header(&mut out, name, value);
        }
    }
    let domain = from.address.rsplit('@').next().unwrap_or_default();
    out.push_str(&format!("From: {}\r\n", from.written("From".len())));
    out.push_str(&format!("To: {}\r\n", to.written("To".len())));
    header(&mut out, "Subject", &message.subject);
    out.push_str(&format!("Message-ID: <{id}@{domain}>\r\n"));
    out.push_str(&format!("Date: {}\r\nMIME-Version: 1.0\r\n", date(now)));

    let text = message.text.as_deref().filter(|text| !text.is_empty());
    let html = Some(message.html.as_str()).filter(|html| !html.is_empty());
    let mut body = match (text, html) {
        (Some(text), Some(html)) => multipart(
            "alternative",
            id,
            &[written("text/plain", text), written("text/html", html)],
        ),
        (None, Some(html)) => written("text/html", html),
        (text, None) => written("text/plain", text.unwrap_or_default()),
    };
    if !message.attachments.is_empty() {
        let files = message.attachments.iter().map(|file| {
            let kind = file.content_type.as_deref().filter(|kind| {
                !kind.is_empty() && kind.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
            });
            let kind = kind.unwrap_or("application/octet-stream");
            let bytes = base64::encode(&base64::decode_lenient(&file.content_b64));
            format!(
                "Content-Type: {kind}\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; {}\r\n\r\n{}",
                file_name(&file.filename),
                in_lines(&bytes)
            )
        });
        let parts: Vec<String> = std::iter::once(body).chain(files).collect();
        body = multipart("mixed", id, &parts);
    }
    out.push_str(&body);
    Some(Envelope {
        from: from.address,
        to: to.address,
        message: out,
    })
}

struct Mailbox {
    name: String,
    address: String,
}

impl Mailbox {
    /// `Name <address>` or the address alone. One address, never a list.
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (name, address) = match text.strip_suffix('>').and_then(|t| t.rsplit_once('<')) {
            Some((name, address)) => (name.trim().trim_matches('"'), address.trim()),
            None => ("", text),
        };
        let (local, domain) = address.rsplit_once('@')?;
        let plain = |b: u8| b.is_ascii_graphic() && !br#"<>()[],;:@"\"#.contains(&b);
        if local.is_empty() || !local.bytes().all(plain) {
            return None;
        }
        let domain = if domain.is_ascii() {
            domain.to_owned()
        } else {
            url::Host::parse(domain).ok()?.to_string()
        };
        if domain.is_empty() || !domain.bytes().all(plain) {
            return None;
        }
        Some(Self {
            name: name.to_owned(),
            address: format!("{local}@{domain}"),
        })
    }

    fn written(&self, header: usize) -> String {
        let name = one_line(&self.name);
        if name.is_empty() {
            self.address.clone()
        } else if name.is_ascii() {
            let name = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{name}\" <{}>", self.address)
        } else {
            format!("{}\r\n <{}>", encoded_words(&name, header), self.address)
        }
    }
}

/// A line break in a value would start a header of its own.
fn one_line(value: &str) -> String {
    let value = value.replace("\r\n", " ");
    value.replace(|c: char| c.is_control(), " ")
}

fn header(out: &mut String, name: &str, value: &str) {
    let value = one_line(value);
    let value = value.trim();
    out.push_str(name);
    out.push_str(": ");
    if value.is_ascii() {
        let mut length = name.len() + 2;
        for (place, word) in value.split(' ').enumerate() {
            // The space stays: it begins the next line.
            if place > 0 && !word.is_empty() && length + 1 + word.len() > LINE {
                out.push_str("\r\n");
                length = 0;
            }
            if place > 0 {
                out.push(' ');
                length += 1;
            }
            out.push_str(word);
            length += word.len();
        }
    } else {
        out.push_str(&encoded_words(value, name.len()));
    }
    out.push_str("\r\n");
}

/// RFC 2047, letter by letter so that none is cut. `before`: the length of the header's name.
fn encoded_words(value: &str, before: usize) -> String {
    // Room for `=?UTF-8?Q?` and `?=`; one letter takes up to 12 characters.
    let mut room = (LINE - 14).saturating_sub(before + 2).max(12);
    let mut words = vec![String::new()];
    for letter in value.chars() {
        let written = match letter {
            ' ' => "_".to_owned(),
            letter if letter.is_ascii_alphanumeric() => letter.to_string(),
            letter => hex(letter.encode_utf8(&mut [0; 4]).as_bytes(), '='),
        };
        if words
            .last()
            .is_some_and(|word| word.len() + written.len() > room)
        {
            words.push(String::new());
            room = LINE - 14;
        }
        if let Some(word) = words.last_mut() {
            word.push_str(&written);
        }
    }
    let words: Vec<String> = words
        .iter()
        .map(|word| format!("=?UTF-8?Q?{word}?="))
        .collect();
    words.join("\r\n ")
}

fn hex(bytes: &[u8], mark: char) -> String {
    bytes.iter().map(|b| format!("{mark}{b:02X}")).collect()
}

fn file_name(name: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b" ._-".contains(&b);
    if name.bytes().all(safe) {
        return format!("filename=\"{name}\"");
    }
    let name: String = name
        .bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"._-".contains(&b) => char::from(b).to_string(),
            b => hex(&[b], '%'),
        })
        .collect();
    format!("filename*=utf-8''{name}")
}

fn multipart(kind: &str, id: &str, parts: &[String]) -> String {
    // No line of quoted-printable or base64 can hold "=_".
    let boundary = format!("=_{kind}-{id}");
    let mut out = format!("Content-Type: multipart/{kind};\r\n boundary=\"{boundary}\"\r\n\r\n");
    for part in parts {
        out.push_str(&format!("--{boundary}\r\n{part}\r\n"));
    }
    out.push_str(&format!("--{boundary}--\r\n"));
    out
}

/// A text with its headers.
fn written(kind: &str, text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let plain = |line: &str| {
        line.len() <= LINE
            && !line.ends_with(is_space)
            && line.bytes().all(|b| b == b'\t' || (32..127).contains(&b))
    };
    let (encoding, body) = if text.split('\n').all(plain) && !text.contains("=_") {
        ("7bit", text.replace('\n', "\r\n"))
    } else {
        let lines: Vec<String> = text.split('\n').map(quoted_printable).collect();
        ("quoted-printable", lines.join("\r\n"))
    };
    format!(
        "Content-Type: {kind}; charset=utf-8\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n{body}"
    )
}

fn quoted_printable(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + line.len() / 8);
    let mut length = 0;
    for (place, byte) in line.bytes().enumerate() {
        let last = place + 1 == line.len();
        let as_it_is =
            matches!(byte, b'!'..=b'<' | b'>'..=b'~') || (matches!(byte, b' ' | b'\t') && !last);
        let size = if as_it_is { 1 } else { 3 };
        // One place is left for the "=" of a soft break.
        if length + size >= LINE {
            out.push_str("=\r\n");
            length = 0;
        }
        if as_it_is {
            out.push(char::from(byte));
        } else {
            out.push_str(&hex(&[byte], '='));
        }
        length += size;
    }
    out
}

fn in_lines(base64: &str) -> String {
    let mut out = String::with_capacity(base64.len() + base64.len() / 38 + 2);
    for (place, letter) in base64.chars().enumerate() {
        if place > 0 && place % LINE == 0 {
            out.push_str("\r\n");
        }
        out.push(letter);
    }
    out
}

/// `Fri, 25 Dec 2026 19:36:17 +0000`, for a time in UTC.
fn date(now: OffsetDateTime) -> String {
    let (day, month) = (now.weekday().to_string(), now.month().to_string());
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} +0000",
        &day[..3],
        now.day(),
        &month[..3],
        now.year(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::MailAttachment;
    use super::*;

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_798_227_377).unwrap()
    }

    fn message(to: &str) -> MailMessage {
        MailMessage {
            to: to.into(),
            subject: "Sign in".into(),
            html: "<p>h</p>".into(),
            text: Some("t".into()),
            ..MailMessage::default()
        }
    }

    #[test]
    fn a_plain_message() {
        let sent = compose("no-reply@eno.vn", &message("u@example.com"), "1", at()).unwrap();
        assert_eq!(
            (sent.from.as_str(), sent.to.as_str()),
            ("no-reply@eno.vn", "u@example.com")
        );
        assert_eq!(
            sent.message.replace("\r\n", "\n"),
            "From: no-reply@eno.vn\nTo: u@example.com\nSubject: Sign in\nMessage-ID: <1@eno.vn>\n\
             Date: Fri, 25 Dec 2026 19:36:17 +0000\nMIME-Version: 1.0\nContent-Type: multipart/alternative;\n boundary=\"=_alternative-1\"\n\n\
             --=_alternative-1\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: 7bit\n\nt\n\
             --=_alternative-1\nContent-Type: text/html; charset=utf-8\nContent-Transfer-Encoding: 7bit\n\n<p>h</p>\n--=_alternative-1--\n"
        );
    }

    #[test]
    fn nothing_starts_a_header_of_its_own() {
        let evil = "a\r\nBcc: z@example.com";
        let mut mail = message("u@example.com");
        mail.subject = evil.into();
        mail.headers = vec![("X-A".into(), evil.into()), ("Subject".into(), "no".into())];
        mail.attachments = vec![MailAttachment {
            filename: evil.into(),
            content_b64: "aGk=".into(),
            content_type: Some(evil.into()),
        }];
        let sent = compose("\"a\nBcc: b\" <no-reply@eno.vn>", &mail, "1", at()).unwrap();
        assert!(!sent.message.contains("\nBcc"), "{}", sent.message);
        assert!(sent.message.contains("\r\naGk=\r\n"));
        mail.headers = vec![("X-A: b\r\nBcc".into(), "z".into())];
        assert!(compose("no-reply@eno.vn", &mail, "1", at()).is_none());
        for to in [
            "",
            "garbage",
            "a@x.com, b@y.com",
            "a@x.com\r\nRCPT",
            "a b@x.com",
            "@x.com",
            "a@",
            "người@x.vn",
            "<>",
        ] {
            assert!(
                compose("no-reply@eno.vn", &message(to), "1", at()).is_none(),
                "{to}"
            );
        }
    }

    #[test]
    fn letters_beyond_ascii_and_long_lines() {
        let to = Mailbox::parse("Ann <u@tên.vn>").unwrap();
        assert_eq!(to.written(2), "\"Ann\" <u@xn--tn-eja.vn>");
        assert_eq!(quoted_printable("ế = \t"), "=E1=BA=BF =3D =09");
        assert_eq!(
            file_name("tệp 1.pdf"),
            "filename*=utf-8''t%E1%BB%87p%201.pdf"
        );
        let mut mail = message("u@example.com");
        mail.subject = "Mã đăng nhập eno.vn của bạn là 123456 🛵 ".repeat(5);
        mail.html = "ế = ".repeat(200) + "\r.dot\n";
        mail.headers = vec![("X-Long".into(), "word ".repeat(60))];
        let sent = compose("\"Đà Nẵng\" <no-reply@eno.vn>", &mail, "1", at()).unwrap();
        assert!(sent.message.is_ascii());
        assert!(sent.message.split("\r\n").all(|line| line.len() <= LINE));
        assert!(!sent.message.replace("\r\n", "").contains(['\r', '\n']));
    }
}
