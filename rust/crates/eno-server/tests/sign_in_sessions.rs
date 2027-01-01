//! The routes of a sign-in are in the server when their switch is on and their settings are there, behind the guard, and only then.
#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request},
};
use eno_guard::Guard;
use eno_server::{app, database, pilot, settings, sign_in_sessions};
use tower::ServiceExt;

const EDGE: &str = "s3cret";
const ALL: [&str; 6] = [
    "email-link",
    "password",
    "native-session",
    "signed-out",
    "verify",
    "otp-channel",
];

/// Everything set, and nobody there.
fn env(name: &str) -> Option<String> {
    let value = match name {
        "EDGE_SECRET" => EDGE,
        "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
        "ENO_RS_DATABASE_URL" => "postgres://eno_rust@127.0.0.1:1/x",
        "ENO_RS_OTP_CHANNELS" => "telegram",
        "ENO_RS_SIGN_IN" => "on",
        "ENO_NEXT_URL" | "ENO_RS_FAKE_SERVICES" | "NEXT_PUBLIC_SUPABASE_URL" => {
            "http://127.0.0.1:1"
        }
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY"
        | "RESEND_API_KEY"
        | "SUPABASE_SECRET_KEY"
        | "TURNSTILE_SECRET_KEY" => "not-a-key",
        "SUPABASE_INTERNAL_FETCH" => "true",
        _ => return None,
    };
    Some(value.to_owned())
}

fn server(env: impl Fn(&str) -> Option<String> + Copy) -> Router {
    let guard = Guard::new(settings(env).unwrap()).unwrap();
    app(guard, pilot(env).unwrap(), database(env).unwrap()).unwrap()
}

async fn ask(server: &Router, method: Method, path: &str, body: &str) -> (u16, String) {
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/auth/{path}"))
        .header("host", "eno.vn")
        .header("origin", "https://eno.vn")
        .header("x-eno-edge", EDGE)
        .header("cf-connecting-ip", "203.0.113.5");
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let answer = server.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 65_536).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Which of them the server has.
async fn there(env: impl Fn(&str) -> Option<String> + Copy) -> Vec<&'static str> {
    let server = server(env);
    let mut found = Vec::new();
    for path in ALL {
        match ask(&server, Method::OPTIONS, path, "").await.0 {
            204 => found.push(path),
            status => assert_eq!(status, 404, "{path}"),
        }
    }
    found
}

#[tokio::test]
async fn each_route_answers_through_the_whole_server() {
    let server = server(env);
    for (method, path, body, status, says) in [
        (
            Method::POST,
            "email-link",
            "{",
            400,
            r#"{"error":"Bad request"}"#,
        ),
        (
            Method::POST,
            "password",
            "{",
            400,
            r#"{"error":"Bad request"}"#,
        ),
        (
            Method::POST,
            "native-session",
            "{}",
            400,
            r#"{"error":"missing_tokens"}"#,
        ),
        (
            Method::POST,
            "signed-out",
            "",
            401,
            r#"{"error":"auth_required"}"#,
        ),
        (
            Method::POST,
            "verify",
            "{}",
            400,
            r#"{"code":400,"error_code":"validation_failed","msg":"Verify requires an address, its code and a type"}"#,
        ),
        // Its limit refuses while the database is down.
        (Method::GET, "otp-channel", "", 429, r#"{"channel":null}"#),
    ] {
        let answer = ask(&server, method, path, body).await;
        assert_eq!(answer, (status, says.to_owned()), "{path}");
    }
}

#[tokio::test]
async fn what_lacks_a_setting_is_not_there_and_the_rest_is() {
    assert_eq!(there(env).await, ALL);
    let without = |missing: &'static str| move |name: &str| env(name).filter(|_| name != missing);
    assert!(there(without("ENO_RS_SIGN_IN")).await.is_empty());
    assert!(there(without("ENO_INTERNAL_SECRET")).await.is_empty());
    for secret in ["SUPABASE_SECRET_KEY", "TURNSTILE_SECRET_KEY"] {
        assert_eq!(there(without(secret)).await, ALL[2..], "{secret}");
    }
    assert_eq!(there(without("RESEND_API_KEY")).await, ALL[1..]);
    assert_eq!(
        there(without("SUPABASE_INTERNAL_FETCH")).await,
        [
            "email-link",
            "password",
            "native-session",
            "signed-out",
            "otp-channel"
        ]
    );
    assert_eq!(there(without("ENO_RS_OTP_CHANNELS")).await, ALL[..5]);
}

#[test]
fn a_mistake_in_the_switch_is_named() {
    let wrong = |name: &str| match name {
        "ENO_RS_SIGN_IN" => Some("yes".to_owned()),
        name => env(name),
    };
    let error = sign_in_sessions(wrong).err().unwrap();
    assert!(error.contains("ENO_RS_SIGN_IN"), "{error}");
}
