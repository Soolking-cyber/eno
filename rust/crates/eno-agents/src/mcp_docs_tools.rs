//! `src/lib/mcp/docs-tools.ts`; unit `shared:lib/mcp#2`, note `shared-lib_mcp-2.md`.
//!
//! Others also import `DOCS_TOOLS_BY_NAME`.

use eno_core::cx::Cx;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Doc {
    pub id: &'static str,
    pub title: String,
    pub url: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DocHit {
    pub doc_id: String,
    pub doc_title: String,
    pub section: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct DocsToolError {
    pub code: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocsTool {
    SearchDocs,
    GetDoc,
}

impl DocsTool {
    pub fn by_name(name: &str) -> Option<Self> {
        todo!()
    }
    /// zod step: `arguments` None/Null = {}; Err = the joined issue string (route wraps it as invalid_input).
    pub fn parse_args(self, arguments: Option<&Value>) -> Result<String, String> {
        todo!()
    }
    pub async fn call(self, st: &Cx, arg: &str, origin: &str) -> Result<Value, DocsToolError> {
        todo!()
    }
}

pub async fn load_docs(st: &Cx, origin: &str, now_ms: i64) -> Arc<Vec<Doc>> {
    todo!()
}

pub fn search_docs(docs: &[Doc], query: &str, limit: usize) -> Vec<DocHit> {
    todo!()
}

pub fn docs_tool_descriptors() -> &'static [Value] {
    todo!()
}
