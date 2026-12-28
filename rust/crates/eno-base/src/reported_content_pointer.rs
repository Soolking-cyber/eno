//! `src/lib/reported-content-pointer.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! Which review, help comment or help post a report is about: `[[reported <kind> <id>]]` at the start of the case's first system row.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::is_space;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContentKind {
    Review,
    HelpComment,
    HelpPost,
}

/// `CONTENT_KINDS`, in its order.
pub const CONTENT_KINDS: [ContentKind; 3] = [
    ContentKind::Review,
    ContentKind::HelpComment,
    ContentKind::HelpPost,
];

impl ContentKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::HelpComment => "help-comment",
            Self::HelpPost => "help-post",
        }
    }
}

/// `^[a-z0-9]{8,40}$`. SQL finds the token by its start, so no id may hold a wildcard of LIKE.
#[must_use]
pub fn is_content_id(s: &str) -> bool {
    (8..=40).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The exact start of a pointer row, which is also what tells two reports of one thing apart. The id is not checked here.
#[must_use]
pub fn content_token(kind: ContentKind, id: &str) -> String {
    format!("[[reported {} {id}]]", kind.as_str())
}

/// The token at the start of `body`, and what follows it without the first white space.
fn split_token(body: &str) -> Option<(ContentKind, &str, &str)> {
    let (token, rest) = body.strip_prefix("[[reported ")?.split_once("]]")?;
    let (kind, id) = token.split_once(' ')?;
    let kind = CONTENT_KINDS.into_iter().find(|k| k.as_str() == kind)?;
    is_content_id(id).then(|| (kind, id, rest.strip_prefix(is_space).unwrap_or(rest)))
}

/// The pointer in the body of a system row; `None` when the row is none.
#[must_use]
pub fn parse_content_pointer(body: Option<&str>) -> Option<(ContentKind, String)> {
    split_token(body?).map(|(kind, id, _)| (kind, id.to_owned()))
}

/// The body as a moderator reads it: without the token.
#[must_use]
pub fn strip_content_pointer(body: &str) -> &str {
    split_token(body).map_or(body, |(_, _, rest)| rest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case {
        #[serde(rename = "in")]
        body: Option<String>,
        id: bool,
        pointer: Option<(ContentKind, String)>,
        strip: String,
    }

    #[test]
    fn as_typescript() {
        let mut lines = include_str!("../tests/fixtures/shared-lib-47-pointer.jsonl").lines();
        let tokens: Vec<(ContentKind, String, String)> =
            serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_eq!(
            tokens.iter().map(|t| t.0).collect::<Vec<_>>(),
            CONTENT_KINDS
        );
        for (kind, id, token) in tokens {
            assert_eq!(content_token(kind, &id), token);
        }
        let (mut n, mut found) = (0, 0);
        for line in lines {
            let case: Case = serde_json::from_str(line).unwrap();
            let body = case.body.as_deref();
            assert_eq!(body.is_some_and(is_content_id), case.id, "{line}");
            assert_eq!(parse_content_pointer(body), case.pointer, "{line}");
            assert_eq!(
                strip_content_pointer(body.unwrap_or("")),
                case.strip,
                "{line}"
            );
            found += u32::from(case.pointer.is_some());
            n += 1;
        }
        assert!(n > 300 && found > 50, "{n} {found}");
    }
}
