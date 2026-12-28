//! `src/lib/nlweb.ts`; unit `area:page-ask#1`, note `area-page-ask-1.md`.

use crate::ucp_ad_item::Lang;
use eno_fetch::Failure;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingRow {}

#[derive(Clone, Debug)]
pub struct AskRequest {
    pub text: String,
    pub lang: Lang,
    pub streaming: bool,
    pub summarize: bool,
}

pub fn wants_stream(prefer: Option<&Map<String, Value>>, accept: Option<&str>) -> bool {
    todo!()
}

pub fn parse_ask(
    body: &Value,
    accept: Option<&str>,
    accept_language: Option<&str>,
) -> Result<AskRequest, Failure> {
    todo!()
}

pub fn to_item(r: &ListingRow) -> Value {
    todo!()
}

pub fn to_results(total: f64, rows: &[ListingRow], req: &AskRequest, site: &str) -> Vec<Value> {
    todo!()
}

pub fn failure_body(f: &Failure) -> Value {
    todo!()
}

pub fn sse_failure(f: &Failure) -> String {
    todo!()
}

pub fn sse_body(results: &[Value]) -> String {
    todo!()
}
