//! `src/lib/webmcp-script.ts`; unit `area:page-webmcp_js#1`, note `area-page-webmcp_js-1.md`.
//!
//! The script of `/webmcp.js`: fixed text from `rust/contract/webmcp.json`, with one `register({…})` line between for each tool that
//! the search server marks read-only.
#![warn(clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    http::header,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::mcp_search_tools::search_tool_descriptors;

/// Chrome's cap on a tool's description. Nothing cuts at run time: the tests hold the served tools to it.
pub const WEBMCP_DESCRIPTION_MAX: usize = 500;

/// `WEBMCP_HEADERS`.
pub const WEBMCP_HEADERS: [(header::HeaderName, &str); 3] = [
    (
        header::CONTENT_TYPE,
        "application/javascript; charset=utf-8",
    ),
    (header::CACHE_CONTROL, "public, max-age=300, s-maxage=3600"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
];

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    head: String,
    /// The lines of the two tools that act for the visitor.
    writes: String,
    tail: String,
    descriptions: Map<String, Value>,
    /// `WEBMCP_OUTPUTS`: what each read tool answers, as the script cuts it.
    outputs: Map<String, Value>,
    site_text_only: Vec<String>,
}

/// The file is compiled in and a test reads it, so the empty one is never served.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/webmcp.json")).unwrap_or_default()
});

/// One `register({…})` call: the tool as a JSON literal, and the `execute` that sends it to the server.
fn registration(tool: &Value) -> String {
    let name = tool.get("name");
    let text = name.and_then(Value::as_str);
    let description = text
        .and_then(|name| CONTRACT.descriptions.get(name))
        .or_else(|| tool.get("description"));
    let exempt = text.is_some_and(|name| CONTRACT.site_text_only.iter().any(|own| own == name));
    let annotations = if exempt {
        tool.get("annotations").cloned()
    } else {
        let own = tool.get("annotations").and_then(Value::as_object);
        let mut own = own.cloned().unwrap_or_default();
        own.insert("untrustedContentHint".to_owned(), Value::Bool(true));
        Some(Value::Object(own))
    };
    let literal: Map<String, Value> = [
        ("name", name.cloned()),
        ("title", tool.get("title").cloned()),
        ("description", description.cloned()),
        ("inputSchema", tool.get("inputSchema").cloned()),
        (
            "outputSchema",
            text.and_then(|name| CONTRACT.outputs.get(name)).cloned(),
        ),
        ("annotations", annotations),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_owned(), value?)))
    .collect();
    // A `Value` always serialises.
    let json = js_compat::json::stringify(&literal).unwrap_or_default();
    let open = json.strip_suffix('}').unwrap_or(&json);
    let name = name.map_or_else(|| "undefined".to_owned(), Value::to_string);
    format!(
        r#"    register({open},"execute":function (input, opts) {{ return call({name}, input, opts); }}}});"#
    )
}

/// `buildWebmcpScript`. `tools` is the list of descriptors.
#[must_use]
pub fn build_webmcp_script(tools: &Value) -> String {
    let reads: Vec<String> = tools
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| tool["annotations"]["readOnlyHint"] == Value::Bool(true))
        .map(registration)
        .collect();
    let Contract {
        head, writes, tail, ..
    } = &*CONTRACT;
    format!("{head}{}\n{writes}{tail}", reads.join("\n"))
}

/// `GET /webmcp.js`: nothing of the request is read, and the script is built once, the tools being code.
pub async fn webmcp_js() -> Response {
    static SCRIPT: LazyLock<String> =
        LazyLock::new(|| build_webmcp_script(search_tool_descriptors()));
    (WEBMCP_HEADERS, SCRIPT.as_str()).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// One case a line: a list of tools, and the lines TypeScript wrote for it (`w/area-page-webmcp_js-1/oracle/x.ts`).
    const CASES: &str = include_str!("../tests/fixtures/area-page-webmcp_js-1.jsonl");

    #[test]
    fn the_same_as_typescript_for_every_list_of_tools() {
        let Contract {
            head, writes, tail, ..
        } = &*CONTRACT;
        assert!(!head.is_empty() && !writes.is_empty() && !tail.is_empty());
        let mut cases = 0;
        for line in CASES.lines() {
            let case = js_compat::json::parse(line).unwrap();
            let reads = case[1].as_str().unwrap();
            assert_eq!(
                build_webmcp_script(&case[0]),
                format!("{head}{reads}\n{writes}{tail}"),
                "{}",
                case[0]
            );
            cases += 1;
        }
        assert_eq!(cases, 18);
    }

    #[test]
    fn a_short_description_fits_chromes_cap() {
        assert_eq!(CONTRACT.descriptions.len(), 3);
        assert_eq!(CONTRACT.outputs.len(), 3);
        for text in CONTRACT.descriptions.values() {
            assert!(text.as_str().unwrap().encode_utf16().count() <= WEBMCP_DESCRIPTION_MAX);
        }
    }
}
