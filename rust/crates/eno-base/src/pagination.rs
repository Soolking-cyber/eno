//! `src/lib/api/pagination.ts`: pages of the lists of `/api/v1` and of the MCP server.
#![warn(unused, clippy::all)]

use js_compat::{
    base64::{decode_lenient, encode_url},
    number::parse_int,
    url::Query,
};

const PAGE_DEFAULT: u8 = 50;
const PAGE_MAX: u8 = 100;

/// What a request asks for with `limit` and `cursor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// 1 to 100.
    pub limit: u8,
    /// The id of the last item of the page before. The list goes on behind that row in its own order; where there is no such row (any
    /// more), the page is empty, as Prisma answers it. The text is the visitor's.
    pub cursor: Option<String>,
}

impl Page {
    /// How many rows to read: one more than the page has, which shows whether another page follows.
    #[must_use]
    pub fn take(&self) -> i64 {
        i64::from(self.limit) + 1
    }
}

/// Never an error: what cannot be read is the first page, or 50 items.
#[must_use]
pub fn parse_page(query: &Query) -> Page {
    let asked = parse_int(query.get("limit").unwrap_or_default(), Some(10));
    let limit = if asked.is_finite() {
        // In range now, so nothing is cut.
        asked.clamp(1.0, f64::from(PAGE_MAX)) as u8
    } else {
        PAGE_DEFAULT
    };
    let cursor = decode_lenient(query.get("cursor").unwrap_or_default());
    // No text of Postgres can hold a NUL. Replaced, it is an id that no row has.
    let cursor = String::from_utf8_lossy(&cursor).replace('\0', "\u{fffd}");
    Page {
        limit,
        cursor: (!cursor.is_empty()).then_some(cursor),
    }
}

/// Cuts what [`Page::take`] read down to the page. With it the `next_cursor`, `None` on the last page.
pub fn build_page<T>(
    mut rows: Vec<T>,
    limit: u8,
    id: impl Fn(&T) -> &str,
) -> (Vec<T>, Option<String>) {
    let limit = usize::from(limit);
    if rows.len() <= limit {
        return (rows, None);
    }
    rows.truncate(limit);
    let next = rows.last().map(|last| encode_url(id(last).as_bytes()));
    (rows, next)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Written by the TypeScript: `[function, input, answer]`. `ENO_PAGE_CASES=<file>` runs the full recording.
    #[test]
    fn the_same_pages_as_typescript() {
        let full =
            std::env::var("ENO_PAGE_CASES").map(|path| std::fs::read_to_string(path).unwrap());
        let lines = full
            .as_deref()
            .unwrap_or(include_str!("../tests/fixtures/pagination.jsonl"));
        println!("comparing {}", lines.lines().count());
        for line in lines.lines() {
            let [name, input, answer]: [Value; 3] = serde_json::from_str(line).unwrap();
            let got = match name.as_str().unwrap() {
                "parse" => {
                    let page = parse_page(&Query::parse(input.as_str().unwrap()));
                    json!({ "limit": page.limit, "cursorId": page.cursor })
                }
                "take" => {
                    let page = Page {
                        limit: 7,
                        cursor: None,
                    };
                    json!([{ "take": page.take() }, { "take": page.take(), "cursor": { "id": "x" }, "skip": 1 }])
                }
                "build" => {
                    let (rows, limit): (Vec<String>, u8) = serde_json::from_value(input).unwrap();
                    json!(build_page(rows, limit, String::as_str))
                }
                other => panic!("{other}"),
            };
            // The one difference: in TypeScript this id reaches Postgres, which refuses it.
            let answer = answer.to_string().replace("\\u0000", "\u{fffd}");
            assert_eq!(got.to_string(), answer, "{line}");
        }
    }
}
