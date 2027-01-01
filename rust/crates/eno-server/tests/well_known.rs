//! The public names of the well-known documents and their neighbours, asked of the whole server: the guard rewrites each and a
//! route answers. What they say is held to the TypeScript beside each route.
#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_guard::{Guard, Settings};
use eno_server::{app, pilot};
use tower::ServiceExt;

const KEY: &str = "abcd1234abcd1234";

fn server() -> Router {
    let var = |name: &str| {
        let value = match name {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
            "APPLE_TEAM_ID" => "CONTRACT00",
            "INDEXNOW_KEY" => KEY,
            _ => return None,
        };
        Some(value.to_owned())
    };
    let guard = Guard::new(Settings {
        edge_secret: None,
        app_review_gates: String::new(),
    })
    .unwrap();
    let db = DbConfig::new("postgres://nobody@127.0.0.1:9/none").unwrap();
    let db = Db::open(&db.role_check(RoleCheck::Off)).unwrap();
    app(guard, pilot(var).unwrap(), Some(db)).unwrap()
}

async fn get(server: &Router, path: &str) -> (StatusCode, String, String) {
    let request = Request::builder().uri(path).header(header::HOST, "eno.vn");
    let request = request.body(Body::empty()).unwrap();
    let response = server.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("", |value| value.to_str().unwrap()).to_owned();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, kind, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn every_public_name_answers() {
    let server = server();
    for (path, has) in [
        ("/.well-known/agent-card.json", "\"name\":"),
        ("/.well-known/agent.json", "\"name\":"),
        ("/.well-known/ai-catalog.json", "\"specVersion\":"),
        ("/.well-known/ucp", "\"ucp\":"),
        ("/.well-known/api-catalog", "\"linkset\":"),
        ("/.well-known/apple-app-site-association", "\"applinks\":"),
        (
            "/.well-known/http-message-signatures-directory",
            "\"keys\":",
        ),
        ("/.well-known/mcp.json", "\"name\":"),
        ("/.well-known/mcp-server-card", "\"name\":"),
        ("/.well-known/mcp-server-card.json", "\"name\":"),
        ("/.well-known/mcp/server-card", "\"name\":"),
        ("/.well-known/mcp/server-card.json", "\"name\":"),
        ("/api/mcp/server-card", "\"name\":"),
        (
            "/.well-known/muse-challenge/bdbd554b70789a33184fa5931210498ed27535f6a3524a4c77fff7d4df019627",
            "muse-challenge=",
        ),
        ("/.well-known/openai-apps-challenge", "gcgUUJR1"),
        ("/.well-known/oauth-authorization-server", "\"issuer\":"),
        ("/.well-known/oauth-protected-resource", "\"resource\":"),
        ("/.well-known/oauth-protected-resource/api/v1", "/api/v1\""),
        (
            "/.well-known/oauth-protected-resource/api/mcp",
            "/api/mcp\"",
        ),
        (
            "/.well-known/oauth-protected-resource/api/mcp/chatgpt",
            "/api/mcp/chatgpt\"",
        ),
        (
            "/.well-known/oauth-protected-resource/api/mcp/ads",
            "/api/mcp/ads\"",
        ),
        (
            "/.well-known/oauth-protected-resource/api/mcp/pilot",
            "/api/mcp/pilot\"",
        ),
        ("/.well-known/poppy.json", "\"protocol_version\":"),
        ("/webmcp.js", "registerTool"),
        ("/llms.txt", "# eno.vn"),
    ] {
        let (status, _, body) = get(&server, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(body.contains(has), "{path}");
    }
}

/// `/<key>.txt` is rewritten to the key file's route. Without the key of the path, and with it only in the query, it is a 404.
#[tokio::test]
async fn the_indexnow_key_file_is_the_keys_own_path() {
    let server = server();
    let text = "text/plain; charset=utf-8";
    for path in [
        format!("/{KEY}.txt"),
        format!("/{KEY}.txt?k=wrong"),
        format!("/api/indexnow-key?k={KEY}"),
    ] {
        let (status, kind, body) = get(&server, &path).await;
        assert_eq!(
            (status, kind.as_str(), body.as_str()),
            (StatusCode::OK, text, KEY),
            "{path}"
        );
    }
    for path in [
        format!("/zzzzzzzz.txt?k={KEY}"),
        "/zzzzzzzz.txt".to_owned(),
        "/api/indexnow-key".to_owned(),
    ] {
        let (status, _, body) = get(&server, &path).await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found"),
            "{path}"
        );
    }
}
