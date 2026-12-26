//! Documents that are the same for everybody, as the Next routes gave them to `scripts/contract/export.ts`.

use std::collections::BTreeMap;

use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
};
use eno_guard::only_get;
use serde::Deserialize;

#[derive(Deserialize)]
struct Document {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

/// By the address the guard rewrites the public one to: `/.well-known/x` is `/api/well-known/x` here, as in Next.
pub(crate) fn routes() -> Result<Router, String> {
    let bad = |error: &dyn std::fmt::Display| format!("rust/contract/documents.json: {error}");
    let text = include_str!("../../../contract/documents.json");
    let documents: BTreeMap<String, Document> =
        serde_json::from_str(text).map_err(|error| bad(&error))?;
    let mut routes = Router::new();
    for (path, document) in documents {
        let status = StatusCode::from_u16(document.status).map_err(|error| bad(&error))?;
        let mut headers = HeaderMap::new();
        for (name, value) in &document.headers {
            let name = HeaderName::try_from(name).map_err(|error| bad(&error))?;
            let value = HeaderValue::try_from(value).map_err(|error| bad(&error))?;
            headers.insert(name, value);
        }
        let body = Bytes::from(document.body);
        let answer = move || async move { (status, headers, body) };
        routes = routes.route(&path, only_get(answer));
    }
    Ok(routes)
}
