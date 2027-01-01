#![allow(clippy::unwrap_used)]
//! The AI helpers are here with all their settings or not at all, whatever stands in routes.toml.
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use eno_guard::Guard;
use eno_server::{ai_helpers, app, database, pilot, settings};
use tower::ServiceExt;

const PATHS: [&str; 4] = [
    "/api/ai/concierge",
    "/api/ai/rephrase",
    "/api/ai/classify",
    "/api/ai/visual-search",
];

/// Everything they need, with nobody there.
fn env(name: &str) -> Option<String> {
    let value = match name {
        "EDGE_SECRET" => "s3cret",
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
        "ENO_RS_DATABASE_URL" => "postgres://eno_rust@127.0.0.1:1/x",
        "ENO_NEXT_URL" | "NEXT_PUBLIC_SUPABASE_URL" => "http://127.0.0.1:1",
        "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "public",
        "ANTHROPIC_API_KEY" => "nobody asks",
        "ENO_PHOTO_HELPER" => return Some(std::env::current_exe().unwrap().display().to_string()),
        _ => return None,
    };
    Some(value.to_owned())
}

fn server(var: impl Fn(&str) -> Option<String>) -> axum::Router {
    let guard = Guard::new(settings(&var).unwrap()).unwrap();
    app(guard, pilot(&var).unwrap(), database(&var).unwrap()).unwrap()
}

async fn ask(app: &axum::Router, method: &str, path: &str) -> (u16, String, String) {
    let request = Request::builder().method(method).uri(path);
    let request = request
        .header("host", "eno.vn")
        .header("x-eno-edge", "s3cret")
        .header("cf-connecting-ip", "203.0.113.9")
        .body(Body::empty());
    let answer = app.clone().oneshot(request.unwrap()).await.unwrap();
    let allow = answer.headers().get("allow");
    let allow = allow.map_or("", |allow| allow.to_str().unwrap()).to_owned();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 4096).await.unwrap();
    (status, allow, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn a_guest_is_refused_and_only_a_post_is_answered() {
    let app = server(env);
    for path in PATHS {
        let (status, _, body) = ask(&app, "POST", path).await;
        let refused = r#"{"error":"auth_required"}"#;
        assert_eq!((status, body.as_str()), (401, refused), "{path}");
        for method in ["GET", "HEAD", "PUT", "PATCH", "DELETE"] {
            assert_eq!(ask(&app, method, path).await.0, 405, "{method} {path}");
        }
        let (status, allow, _) = ask(&app, "OPTIONS", path).await;
        assert_eq!((status, allow.as_str()), (204, "OPTIONS, POST"), "{path}");
    }
}

#[tokio::test]
async fn they_are_here_with_all_their_settings_or_not_at_all() {
    let with = |name: &'static str, value: Option<&'static str>| {
        move |asked: &str| match asked {
            asked if asked == name => value.map(str::to_owned),
            asked => env(asked),
        }
    };
    let here = async |app: axum::Router| {
        let mut here = Vec::new();
        for path in PATHS {
            if ask(&app, "PROBE", path).await.0 == 405 {
                here.push(path);
            }
        }
        here
    };
    assert_eq!(here(server(env)).await, PATHS);
    for name in [
        "ENO_NEXT_URL",
        "ENO_INTERNAL_SECRET",
        "NEXT_PUBLIC_ENO_EDITION",
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
        "ANTHROPIC_API_KEY",
    ] {
        for value in [None, Some("")] {
            let error = ai_helpers(with(name, value)).err().unwrap();
            assert!(error.contains(name), "{name}: {error}");
            assert!(here(server(with(name, value))).await.is_empty(), "{name}");
        }
    }
    // Without the list of desks Next takes its own; with one that names nobody it refuses every listing.
    let nobody = ai_helpers(with("HIDDEN_DESK_OWNER_EMAILS", Some(" , ")));
    let error = nobody.err().unwrap();
    assert!(error.contains("HIDDEN_DESK_OWNER_EMAILS"), "{error}");
    let blind = server(with("ENO_PHOTO_HELPER", Some("/no/such/program")));
    assert_eq!(here(blind).await, PATHS[..2]);
}
