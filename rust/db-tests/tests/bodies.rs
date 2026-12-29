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
    let more = [
        ("ENO_RS_COUNT_BEACONS", "true"),
        ("ENO_RS_FILES_KEY", "files"),
        ("ENO_RS_PARTNER_KEYS", "on"),
        ("ANTHROPIC_API_KEY", "nobody asks"),
        ("ENO_PHOTO_HELPER", helper.to_str().expect("its path")),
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
            let status = app.clone().oneshot(request).await.expect("answer").status();
            // A guest is asked to sign in before anything is looked up. Only a webhook of a shop is not there for one, as in Next.
            let hidden = path.starts_with("/api/webhooks/");
            assert!(
                status != 404 || by != By::Nobody || hidden,
                "{method} {path} is not there"
            );
            let most = match &*path {
                "/api/translate" => 1 << 20,
                // It keeps nothing of a body that is no form; tests/uploads.rs has the forms.
                "/api/upload" => SENT,
                // Read to its end for Next, and not kept.
                "/api/mcp" => SENT,
                // The same for a token that is no API key. What a key sends: tests/partner_reads.rs.
                path if path.starts_with("/api/v1/") => SENT,
                "/api/mcp/search" => 128 * 1024,
                _ => JSON_BODY_CAP,
            };
            let read = read.load(Ordering::Relaxed);
            assert!(
                read <= most + 2 * PIECE,
                "{method} {path} {by:?}: {read}, {status}"
            );
            println!("{method} {path} {status} {read}");
        }
    }
}
