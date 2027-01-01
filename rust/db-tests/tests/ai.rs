//! The AI helpers through the whole server, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`. The auth
//! server and Next are one stand-in, the model is another, and the photo process is a script.
#![allow(clippy::unwrap_used)]

mod common;
mod signed_in;

use std::{
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::State,
    http::Request,
};
use serde_json::{Value, json};
use signed_in::{ALPHA, By, Stand, run, seed, server_with, session_header};
use tower::ServiceExt;

/// Draws whatever it is given.
const PROGRAM: &str = r#"#!/bin/sh
cat > /dev/null
said='{"Drawn":{"width":100,"height":50,"channels":3}}'
printf "\\$(printf %03o ${#said})\\000\\000\\000%s" "$said"
printf 'small picture'
"#;

type Asked = Arc<Mutex<Vec<Value>>>;

/// The model. It answers by what it is asked.
async fn model(State(asked): State<Asked>, Json(question): Json<Value>) -> Json<Value> {
    let text = question.to_string();
    let said = if text.contains("You classify product photos") {
        json!({ "productClear": true, "category": "electronics", "subcategory": "phones-tablets", "listingType": "sell", "condition": "used",
            "title": "Phone", "brandConfident": true, "brand": "Apple", "model": "iPhone 14" }).to_string()
    } else if text.contains("You identify the main item") {
        json!({ "query": "iPhone 14", "category": "electronics", "brand": "Apple" }).to_string()
    } else if text.contains("professional product listing description") {
        "**A good bike** for the city.".to_owned()
    } else {
        json!({ "intent": "search", "query": "zebra bike", "reply": "Here —" }).to_string()
    };
    asked.lock().unwrap().push(question);
    Json(json!({
        "id": "m", "type": "message", "role": "assistant", "model": "claude", "stop_reason": "end_turn", "stop_sequence": null,
        "content": [{ "type": "text", "text": said }], "usage": { "input_tokens": 1, "output_tokens": 1 },
    }))
}

struct Site {
    app: Router,
    stand: Stand,
    asked: Asked,
}

impl Site {
    async fn start() -> Self {
        seed().await;
        run([
            "DELETE FROM rl_window WHERE name LIKE 'ai-%'".to_owned(),
            // The same words on a listing of a shop, of another one, and of a desk that is not shown here.
            r#"UPDATE "Listing" SET "searchText" = 'zebra bike' WHERE id IN ('own-alphamark-mine', 'own-betamark-mine', 'own-alphamark-sold', 'own-never-shown')"#
                .to_owned(),
        ])
        .await;
        let stand = Stand::start().await;
        let asked = Asked::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let models = Router::new()
            .fallback(axum::routing::post(model))
            .with_state(asked.clone());
        tokio::spawn(async move { axum::serve(listener, models).await });
        let program = std::env::temp_dir().join(format!("eno-ai-{}", std::process::id()));
        std::fs::write(&program, PROGRAM).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let app = server_with(
            &stand,
            &[
                ("ANTHROPIC_API_KEY", "key"),
                ("ANTHROPIC_BASE_URL", &base),
                ("ENO_PHOTO_HELPER", program.to_str().unwrap()),
                ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ],
        );
        Self { app, stand, asked }
    }

    async fn post(&self, path: &str, by: By<'_>, kind: &str, body: Vec<u8>) -> (u16, Value) {
        let mut request = Request::post(path)
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", "203.0.113.9")
            .header("content-type", kind);
        for line in session_header(by).lines() {
            let (name, value) = line.split_once(": ").unwrap();
            request = request.header(name, value);
        }
        let answer = self
            .app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap());
        let answer = answer.await.unwrap();
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn say(&self, path: &str, by: By<'_>, body: Value) -> (u16, Value) {
        let body = body.to_string().into_bytes();
        self.post(path, by, "application/json", body).await
    }

    async fn photo(&self, path: &str, by: By<'_>, photo: &[u8]) -> (u16, Value) {
        let head = b"--b\r\ncontent-disposition: form-data; name=\"file\"; filename=\"1.jpg\"\r\ncontent-type: image/jpeg\r\n\r\n";
        let body = [&head[..], photo, b"\r\n--b--\r\n"].concat();
        let kind = "multipart/form-data; boundary=b";
        self.post(path, by, kind, body).await
    }

    fn asked(&self) -> usize {
        std::mem::take(&mut *self.asked.lock().unwrap()).len()
    }
}

/// `work` without this right, which comes back afterwards.
async fn without<T>(right: &str, work: impl Future<Output = T>) -> T {
    run([format!("REVOKE {right} FROM eno_rust")]).await;
    let done = work.await;
    run([format!("GRANT {right} TO eno_rust")]).await;
    done
}

const PHOTO: &[u8] = b"\xff\xd8\xff\xe0 a photo";

#[tokio::test]
async fn the_helpers_work_with_the_rights_there_are() {
    let site = Site::start().await;
    let token = site.stand.sign_in(ALPHA);
    let me = By::App(&token);
    let turn =
        || json!({ "lang": "en", "messages": [{ "role": "user", "content": "a zebra bike" }] });
    let (chat, better) = ("/api/ai/concierge", "/api/ai/rephrase");
    let (fields, search) = ("/api/ai/classify", "/api/ai/visual-search");
    let guest = (401, json!({ "error": "auth_required" }));

    // Nobody: no model is asked, but for a photo to fields.
    assert_eq!(site.say(chat, By::Nobody, turn()).await, guest);
    assert_eq!(
        site.say(better, By::Nobody, json!({ "text": "bike" }))
            .await,
        guest
    );
    assert_eq!(site.photo(search, By::Nobody, PHOTO).await, guest);
    assert_eq!(site.asked(), 0);

    // Two shops have it; the sold one and that of the desk stay away. Neither the owner's photo nor a number is in the answer.
    let (status, said) = site.say(chat, me, turn()).await;
    assert_eq!((status, &said["reply"]), (200, &json!("Here —")), "{said}");
    assert_eq!(said["source"], "fallback");
    let ids = said["listings"].as_array().unwrap().iter();
    let mut ids: Vec<&str> = ids.map(|l| l["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["own-alphamark-mine", "own-betamark-mine"]);
    let text = said.to_string();
    for hidden in ["-phone", "https://x/", "secret", "never shown", "@own"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
    assert_eq!(site.asked(), 1);

    let done = site.say(better, me, json!({ "text": "good bike" })).await;
    assert_eq!(done, (200, json!({ "text": "A good bike for the city." })));
    let done = site.photo(search, me, PHOTO).await;
    let found = json!({ "query": "iPhone 14", "category": "electronics", "brand": "Apple" });
    assert_eq!(done, (200, found));
    for by in [me, By::Nobody] {
        let (status, said) = site.photo(fields, by, PHOTO).await;
        assert_eq!(status, 200, "{said}");
        assert_eq!(said["subcategorySlug"], "phones-tablets");
        assert_eq!(said["model"], "iPhone 14");
    }
    assert_eq!(site.asked(), 4);

    // Through the guard: a photo as the pages send it, one of the size the routes promise, and one beyond it; and a long talk.
    for (size, status) in [
        (300_000, [200, 200]),
        (12 << 20, [200, 200]),
        (14 << 20, [500, 400]),
    ] {
        let photo = [PHOTO, &vec![b'x'; size - PHOTO.len()]].concat();
        for (path, status) in [fields, search].into_iter().zip(status) {
            let (got, said) = site.photo(path, me, &photo).await;
            assert_eq!(got, status, "{path} {size}: {said}");
        }
    }
    let mut turns = vec![json!({ "role": "user", "content": "x".repeat(10_000) }); 12];
    turns.push(json!({ "role": "user", "content": "a zebra bike" }));
    let long = json!({ "lang": "en", "messages": turns });
    assert_eq!(site.say(chat, me, long).await.0, 200);
    let long = json!({ "text": "good bike ".repeat(10_000) });
    assert_eq!(site.say(better, me, long).await.0, 200);
    assert_eq!(site.asked(), 6);

    // A JPEG whose decoder would never end is refused, and no model hears of it.
    let scans = [
        b"\xff\xd8".to_vec(),
        b"\xff\xda\x00\x02".repeat(101),
        b"\xff\xd9".to_vec(),
    ];
    for path in [fields, search] {
        let (status, said) = site.photo(path, me, &scans.concat()).await;
        assert_eq!((status, &said["error"]), (400, &json!("decode_failed")));
    }
    assert_eq!(site.asked(), 0);

    // Without what it reads the chat fails, and without the counters nobody spends anything.
    for right in [
        r#"SELECT (slug) ON "Category""#,
        r#"SELECT (normalized) ON "Brand""#,
        r#"SELECT ("searchText") ON "Listing""#,
        r#"SELECT ("accountType") ON "Profile""#,
    ] {
        assert_eq!(
            without(right, site.say(chat, me, turn())).await.0,
            500,
            "{right}"
        );
    }
    site.asked();
    let count = "EXECUTE ON FUNCTION public.rl_check(text, text, integer, integer)";
    let limited = (429, json!({ "error": "rate_limited" }));
    assert_eq!(without(count, site.say(chat, me, turn())).await, limited);
    assert_eq!(without(count, site.photo(search, me, PHOTO)).await, limited);
    let none = without(count, site.photo(fields, By::Nobody, PHOTO)).await;
    assert_eq!(none, guest);
    assert_eq!(site.asked(), 0);
}
