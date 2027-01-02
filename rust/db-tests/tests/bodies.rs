//! How much of a body a route reads, for every route of the table that takes one. A guest and somebody who is signed in send a list of numbers
//! without end; in memory it would take many times what it takes on the line.

mod common;
mod signed_in;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{body::Body, extract::Request};
use eno_guard::JSON_BODY_CAP;
use futures_util::{StreamExt, stream};
use signed_in::*;
use tower::ServiceExt;

const PIECE: usize = 4096;
const SENT: usize = 12 << 20;

/// Next answers a long body here.
const LONG_ONES_TO_NEXT: [&str; 4] = [
    "/api/mcp",
    "/api/mcp/ads",
    "/api/mcp/chatgpt",
    "/api/mcp/docs",
];

/// Method and path of each route that may be sent something.
fn writes() -> Vec<(String, String)> {
    let table: &str = include_str!("../../routes.toml");
    let mut found = Vec::new();
    for group in table.split("[[group]]").skip(1) {
        let words = |name: &str| -> Vec<String> {
            let after = group
                .split_once(&format!("\n{name} = ["))
                .map(|(_, rest)| rest);
            let list = after.and_then(|rest| rest.split_once(']'));
            let list = list.unwrap_or_default().0.split('"');
            list.skip(1).step_by(2).map(str::to_owned).collect()
        };
        for method in words("methods") {
            if ["GET", "HEAD", "OPTIONS"].contains(&&*method) {
                continue;
            }
            for path in words("paths") {
                let path = path
                    .replace("{id}", "own-alphamark-sells")
                    .replace("{mid}", "x");
                assert!(!path.contains('{'), "{path}");
                found.push((method.clone(), path));
            }
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn no_route_reads_a_body_without_end() {
    seed().await;
    run(["DELETE FROM rl_window".to_owned()]).await;
    let stand = Stand::start().await;
    let helper = std::env::current_exe().expect("this program");
    let helper = helper.to_str().expect("its path");
    // The encode of a clip looks for `nice` there.
    let path = std::env::var("PATH").expect("PATH");
    let key = "5e".repeat(32);
    let more = [
        ("ENO_RS_COUNT_BEACONS", "true"),
        ("ENO_RS_FILES_KEY", "files"),
        ("ENO_RS_PARTNER_KEYS", "on"),
        ("ENO_RS_SIGN_IN_HELPERS", "on"),
        ("ENO_RS_HANDOFF_PAIR_KEY", &key),
        ("ANTHROPIC_API_KEY", "nobody asks"),
        ("CF_TURN_KEY_ID", "nobody asks"),
        ("CF_TURN_KEY_API_TOKEN", "nobody asks"),
        ("ENO_RS_UCP_CHECKOUT", "on"),
        ("ENO_RS_SIGN_IN", "on"),
        ("ENO_RS_OTP_CHANNELS", "none"),
        ("SUPABASE_INTERNAL_FETCH", "true"),
        ("SUPABASE_SECRET_KEY", "nobody asks"),
        ("TURNSTILE_SECRET_KEY", "nobody asks"),
        ("RESEND_API_KEY", "nobody asks"),
        ("ENO_PHOTO_HELPER", helper),
        ("FFMPEG_BIN", helper),
        ("PATH", &path),
        ("ENO_RS_ACCOUNT", "type,export,delete"),
        ("ENO_RS_ERASURE_FILES_KEY", "files"),
        ("ENO_RS_CLASSROOM", "on"),
        ("ENO_RS_PARTNER_WRITES", "on"),
        ("ENO_RS_SANDBOX_KEY", &key),
        ("ENO_RS_SELLER_IDENTITY", "on"),
        ("ENO_RS_IDENTITY_FILES_KEY", "files"),
        ("IDENTITY_HASH_PEPPER", "nobody asks"),
    ];
    let app = server_with(&stand, &more);
    let token = stand.sign_in(ALPHA);
    let routes = writes();
    assert!(routes.len() > 20, "{routes:?}");
    for (method, path) in routes {
        for by in [By::Nobody, By::App(&token)] {
            let read = Arc::new(AtomicUsize::new(0));
            let counted = read.clone();
            let pieces = stream::iter(0..SENT / PIECE).map(move |n| {
                counted.fetch_add(PIECE, Ordering::Relaxed);
                let piece = if n == 0 { "[0,0" } else { ",0,0" };
                Ok::<_, std::io::Error>(piece.to_owned() + &",0".repeat(PIECE / 2 - 2))
            });
            let mut request = Request::builder()
                .method(&*method)
                .uri(&path)
                .header("host", "eno.vn")
                .header("x-eno-edge", "edge")
                .header("cf-connecting-ip", "203.0.113.9")
                .header("content-type", "application/json");
            for line in session_header(by).lines() {
                let (name, value) = line.split_once(": ").expect("header");
                request = request.header(name, value);
            }
            let request = request.body(Body::from_stream(pieces)).expect("request");
            let answer = app.clone().oneshot(request).await.expect("answer");
            let status = answer.status();
            // A guest is asked to sign in before anything is looked up. The root of the partner API has a 404 of its own for every write.
            assert!(
                status != 404 || by != By::Nobody || path == "/api/v1",
                "{method} {path} is not there"
            );
            let most = match (&*method, &*path) {
                (_, "/api/translate") => 1 << 20,
                // A draft itself may have 64 KB.
                ("PUT", "/api/teachers/me/draft") => 2 * JSON_BODY_CAP,
                // It keeps nothing of a body that is no form; tests/uploads.rs has the forms.
                (_, "/api/upload") => SENT,
                // Forms with a photo or a paper, each for somebody the route knows.
                (_, "/api/ai/classify" | "/api/ai/visual-search" | "/api/classroom/backgrounds") => {
                    SENT
                }
                (_, path) if path.starts_with("/api/seller/") && path.ends_with("/documents") => {
                    SENT
                }
                (_, "/api/ai/concierge" | "/api/ai/rephrase") => 1 << 20,
                (_, "/api/classroom/own-voice/recording") => 6 << 20,
                // Read to its end for Next, and not kept.
                (_, path) if LONG_ONES_TO_NEXT.contains(&path) => SENT,
                (_, "/api/mcp/search") => 128 * 1024,
                // What one phone of a call tells the other.
                (_, path) if path.ends_with("/signal") => 3 * 96 * 1024,
                _ => JSON_BODY_CAP,
            };
            let read = read.load(Ordering::Relaxed);
            assert!(
                read <= most + 2 * PIECE,
                "{method} {path} {by:?}: {read}, {status}"
            );
            // What is Next's is read whole and handed on: a limit on the way would answer instead of it.
            if LONG_ONES_TO_NEXT.contains(&&*path) {
                let to = answer.headers().get("x-accel-redirect");
                assert!(
                    to.is_some_and(|to| to == "@eno_rs_to_next"),
                    "{path} {by:?}: {status}"
                );
                assert_eq!((status.as_u16(), read), (200, SENT), "{path} {by:?}");
            }
            println!("{method} {path} {status} {read}");
        }
    }
}
