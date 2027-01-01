//! The identity check of a person and the papers of a business as the server mounts them, behind the guard: which addresses are there with
//! which settings, and one seller's way through all of them. The way needs `SELLER_ID_DB`, a throwaway database as its owner, and
//! `SELLER_ID_LOGIN`, the same with the service's login.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{os::unix::fs::PermissionsExt, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, header},
};
use eno_guard::Guard;
use eno_server::{app, database, pilot, seller_identity, settings};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const ME: &str = "00000000-0000-4000-8000-00000000abcd";
const NOWHERE: &str = "http://127.0.0.1:1";
const STATUS: &str = "/api/seller/identity/status";
const CHALLENGE: &str = "/api/seller/identity/challenge";
const PHOTO: &str = "/api/seller/identity/documents";
const SUBMIT: &str = "/api/seller/identity/submit";
const CASE: &str = "/api/seller/verification";
const PAPER: &str = "/api/seller/verification/documents";
const ALL: [(&str, &str); 7] = [
    ("GET", STATUS),
    ("POST", CHALLENGE),
    ("POST", PHOTO),
    ("POST", SUBMIT),
    ("GET", CASE),
    ("POST", CASE),
    ("POST", PAPER),
];

/// Made here, so that no file holds text in the shape of a token.
fn token(claims: &Value) -> String {
    let part = |value: &Value| js_compat::base64::encode_url(value.to_string().as_bytes());
    let head = part(&json!({ "alg": "HS256", "typ": "JWT" }));
    format!("{head}.{}.{}", part(claims), part(&json!("signed")))
}

fn files_key(role: &str) -> String {
    token(&json!({ "role": role, "exp": 4_102_444_800_u64 }))
}

fn env(name: &str, outside: &str, database: &str) -> Option<String> {
    let value = match name {
        "ENO_RS_SELLER_IDENTITY" => "on",
        "EDGE_SECRET" => "edge",
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
        "ENO_RS_DATABASE_URL" => database,
        "ENO_RS_FAKE_SERVICES" | "NEXT_PUBLIC_SUPABASE_URL" => outside,
        "ENO_NEXT_URL" => NOWHERE,
        "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
        "ADMIN_EMAILS" => "staff@example.com",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "public",
        "IDENTITY_HASH_PEPPER" => "pepper-pepper-pepper-pepper-pepper-",
        "PERSON_BEFORE_BUSINESS" => "1",
        // It is only looked for; the way of one seller names another.
        "ENO_PHOTO_HELPER" => {
            return Some(std::env::current_exe().unwrap().display().to_string());
        }
        "ENO_RS_IDENTITY_FILES_KEY" => return Some(files_key("eno_rust_identity_files")),
        _ => return None,
    };
    Some(value.to_owned())
}

fn server(env: impl Fn(&str) -> Option<String>) -> Router {
    let guard = Guard::new(settings(&env).unwrap()).unwrap();
    app(guard, pilot(&env).unwrap(), database(&env).unwrap()).unwrap()
}

async fn ask(app: &Router, method: &str, path: &str, me: bool, body: Vec<u8>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", "203.0.113.7")
        .header("origin", "https://eno.vn")
        .header(header::CONTENT_LENGTH, body.len());
    if path == PAPER {
        request = request.header(header::CONTENT_TYPE, "multipart/form-data; boundary=x");
    }
    if me {
        let claims = json!({ "sub": ME, "session_id": ME, "exp": 4_102_444_800_u64 });
        let bearer = format!("Bearer {}", token(&claims));
        request = request.header(header::AUTHORIZATION, bearer);
    }
    let request = request.body(Body::from(body)).unwrap();
    let answer = app.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    if status != 404 && status != 405 {
        assert_eq!(
            answer.headers()[header::CACHE_CONTROL],
            "private, no-store",
            "{path}"
        );
    }
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

const NO_DATABASE: &str = "postgres://eno_rust@127.0.0.1:1/x";

/// The addresses that are there: a guest hears that he is one. Of an address that is away nothing is here.
async fn there(app: &Router) -> Vec<(&'static str, &'static str)> {
    let mut there = Vec::new();
    for (method, path) in ALL {
        match ask(app, method, path, false, Vec::new()).await {
            (401, body) => {
                assert_eq!(body, r#"{"error":"auth_required"}"#, "{path}");
                there.push((method, path));
            }
            (status, _) => assert_eq!(status, 404, "{method} {path}"),
        }
    }
    there
}

#[tokio::test]
async fn each_address_is_there_with_what_it_needs() {
    let with = |other: &'static str, value: Option<String>| {
        server(move |name| {
            if name == other {
                value.clone()
            } else {
                env(name, NOWHERE, NO_DATABASE)
            }
        })
    };
    let without = |away: &[&str]| -> Vec<_> {
        let kept = ALL.into_iter().filter(|(_, path)| !away.contains(path));
        kept.collect()
    };
    assert_eq!(there(&with("", None)).await, ALL);
    for (name, value, away) in [
        ("ENO_RS_SELLER_IDENTITY", None, ""),
        ("ENO_RS_SELLER_IDENTITY", Some("off".to_owned()), ""),
        ("ENO_RS_SELLER_IDENTITY", Some("yes".to_owned()), ""),
        ("ENO_INTERNAL_SECRET", None, ""),
        ("ENO_RS_DATABASE_URL", None, ""),
        ("IDENTITY_HASH_PEPPER", None, SUBMIT),
        ("IDENTITY_HASH_PEPPER", Some(String::new()), SUBMIT),
        ("ENO_PHOTO_HELPER", Some("/no/program".to_owned()), PHOTO),
    ] {
        let expected = if away.is_empty() {
            Vec::new()
        } else {
            without(&[away])
        };
        assert_eq!(there(&with(name, value)).await, expected, "{name}");
    }
    for key in [
        None,
        Some(files_key("eno_rust_files")),
        Some(files_key("service_role")),
    ] {
        let app = with("ENO_RS_IDENTITY_FILES_KEY", key);
        assert_eq!(there(&app).await, without(&[PHOTO, PAPER]));
    }
}

#[tokio::test]
async fn what_is_wrong_is_named_and_nothing_else() {
    let with = |missing: &'static str| {
        seller_identity(move |name| {
            (name != missing)
                .then(|| env(name, NOWHERE, NO_DATABASE))
                .flatten()
        })
        .map(|made| made.is_some())
    };
    assert_eq!(with(""), Ok(true));
    assert_eq!(with("ENO_RS_SELLER_IDENTITY"), Ok(false));
    for missing in [
        "ENO_NEXT_URL",
        "ENO_INTERNAL_SECRET",
        "ADMIN_EMAILS",
        "NEXT_PUBLIC_APP_URL",
        "NEXT_PUBLIC_ENO_EDITION",
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    ] {
        let error = with(missing).unwrap_err();
        assert!(error.contains(missing), "{missing}: {error}");
    }
}

#[tokio::test]
async fn other_methods_are_refused() {
    let app = server(|name| env(name, NOWHERE, NO_DATABASE));
    for path in [STATUS, CHALLENGE, PHOTO, SUBMIT, CASE, PAPER] {
        for method in ["PUT", "PATCH", "DELETE"] {
            let (status, _) = ask(&app, method, path, false, Vec::new()).await;
            assert_eq!(status, 405, "{method} {path}");
        }
    }
}

/// Whether all of the body is there that the head names.
fn is_whole(asked: &[u8]) -> bool {
    let Some(end) = asked.windows(4).position(|four| four == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&asked[..end]).to_lowercase();
    let size = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"));
    asked.len() - end - 4 >= size.map_or(0, |size| size.trim().parse().unwrap())
}

/// The auth server and the storage in one: yes to every token, and every file is taken.
async fn outside() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut asked = Vec::new();
                while !is_whole(&asked) && stream.read_buf(&mut asked).await.is_ok_and(|n| n > 0) {}
                let body = json!({ "id": ME, "aud": "authenticated", "Key": "k" }).to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes()).await;
            });
        }
    });
    url
}

fn throwaway(name: &str) -> String {
    let url = std::env::var(name).unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{name}");
    url
}

/// In the place of the photo process: it writes down how much it was given, and gives no answer.
fn photo_process() -> (String, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("eno-seller-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (program, given) = (folder.join("process"), folder.join("given"));
    let script = format!("#!/bin/sh\n/usr/bin/wc -c > '{}'\n", given.display());
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    (program.display().to_string(), given)
}

/// A PDF of `size` bytes in its form.
fn paper(kind: &str, size: usize) -> Vec<u8> {
    let mut pdf = b"%PDF-1.7 paper".to_vec();
    pdf.resize(size, b' ');
    let head = format!(
        "--x\r\nContent-Disposition: form-data; name=\"kind\"\r\n\r\n{kind}\r\n--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n\r\n"
    );
    [head.as_bytes(), &pdf, b"\r\n--x--\r\n"].concat()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_seller_all_the_way_with_the_rights_of_the_service() {
    let owner = throwaway("SELLER_ID_DB");
    let login = throwaway("SELLER_ID_LOGIN");
    let mut admin = PgConnection::connect(&owner).await.unwrap();
    let empty = r#"DELETE FROM kv_store; DELETE FROM rl_window; DELETE FROM "StorageTombstone"; DELETE FROM "SellerVerification";
        DELETE FROM identity_verifications; DELETE FROM "TrustEvent"; DELETE FROM "Listing"; DELETE FROM "Seller"; DELETE FROM "Profile";"#;
    let world = format!(
        r#"{empty} INSERT INTO "Profile" (id, "displayName", "updatedAt") VALUES ('{ME}', 'Anna Maria Eriksson', now());
        INSERT INTO "Seller" (id, "ownerId", name, "legalName", "legalAddress", "idNumber", "taxCode")
            VALUES ('s1', '{ME}', 'Shop', 'Shop Ltd', 'Street 1', '079123456789', '0319679107');
        INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('cat', 'c', 'c', 'c', 'i', 'c') ON CONFLICT DO NOTHING;
        INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", verified, status, "sellerTrustScore", "updatedAt")
            VALUES ('l1', 't', 'd', 5, '', '', '[]', 'cat', 's1', true, 'active', 7, now());"#
    );
    sqlx::raw_sql(AssertSqlSafe(world))
        .execute(&mut admin)
        .await
        .unwrap();
    let outside = outside().await;
    let (program, given) = photo_process();
    let app = Arc::new(server(move |name| match name {
        "ENO_PHOTO_HELPER" => Some(program.clone()),
        _ => env(name, &outside, &login),
    }));
    let ask = async |method: &str, path: &str, body: Vec<u8>| {
        let (status, body) = ask(&app, method, path, true, body).await;
        let body: Value = serde_json::from_str(&body).unwrap();
        (status, body)
    };
    let json = |body: Value| body.to_string().into_bytes();

    let none = json!({ "status": "unverified", "gate": true });
    assert_eq!(ask("GET", STATUS, Vec::new()).await, (200, none));
    let photo = format!("{PHOTO}?kind=document");
    let early = ask("POST", &photo, b"x".to_vec()).await;
    assert_eq!(early, (403, json!({ "error": "forbidden" })));
    let yes = json!({ "version": "identity-v2", "accepted": true });
    let (status, issued) = ask("POST", CHALLENGE, json(yes.clone())).await;
    assert_eq!(status, 200, "{issued}");
    let (status, again) = ask("POST", CHALLENGE, json(yes)).await;
    assert_eq!((status, &again["error"]), (429, &json!("cooldown")));
    let none = ask("POST", &photo, Vec::new()).await;
    let too_large = json!({ "error": "file_too_large" });
    assert_eq!(none, (413, too_large.clone()));
    // As much as the route promises gets to the photo process, through the guard too.
    let most = 25 << 20;
    let unread = ask("POST", &photo, vec![0; most]).await;
    assert_eq!(unread, (503, json!({ "error": "internal_error" })));
    let given = std::fs::read_to_string(&given).unwrap();
    assert!(given.trim().parse::<usize>().unwrap() > most, "{given}");
    let more = ask("POST", &photo, vec![0; most + 1]).await;
    assert_eq!(more, (413, too_large.clone()));

    let file =
        |kind: &str| format!("{ME}/identity/{kind}-a1111111-2222-4333-8444-555555555555.jpg");
    let filed = json!({
        "challengeCode": issued["code"], "documentPath": file("document"), "selfiePath": file("selfie"), "consentVersion": "v1",
        "tier": "B", "surname": "ERIKSSON", "givenNames": "ANNA MARIA", "passportNumber": "X1234567",
        "documentExpiry": "2035-12-31", "nationality": "SWE",
    });
    let (status, filed) = ask("POST", SUBMIT, json(filed)).await;
    assert_eq!(
        (status, &filed["status"]),
        (201, &json!("pending")),
        "{filed}"
    );
    let waits = json!({ "status": "pending", "gate": true });
    assert_eq!(ask("GET", STATUS, Vec::new()).await, (200, waits));
    // What follows from a filed case, all of it with the rights of the service.
    let follows: (String, bool) = sqlx::query_as(
        r#"SELECT p."verificationStatus", s."trustScore" = p."trustScore" AND l."sellerTrustScore" = p."trustScore" AND l."rankScore" > 0
           FROM "Profile" p JOIN "Seller" s ON s."ownerId" = p.id JOIN "Listing" l ON l."sellerId" = s.id"#,
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(follows, ("pending".to_owned(), true));

    let most = 15 << 20;
    let more = ask("POST", PAPER, paper("identity", most + 1)).await;
    assert_eq!(more, (400, too_large));
    for (kind, size) in [("identity", 100), ("bank", most)] {
        let taken = ask("POST", PAPER, paper(kind, size)).await;
        assert_eq!(taken, (201, json!({ "ok": true, "kind": kind })));
    }
    let consent = json!({ "consent": true });
    // The person is not verified yet, and the gate is on.
    let early = ask("POST", CASE, json(consent.clone())).await;
    assert_eq!(early, (400, json!({ "error": "person_unverified" })));
    let decided = r#"UPDATE identity_verifications SET status = 'verified', "decidedAt" = now() AT TIME ZONE 'utc'"#;
    sqlx::raw_sql(decided).execute(&mut admin).await.unwrap();
    let handed = ask("POST", CASE, json(consent.clone())).await;
    assert_eq!(handed, (200, json!({ "ok": true })));
    let twice = ask("POST", CASE, json(consent)).await;
    assert_eq!(twice, (400, json!({ "error": "already_open" })));
    let locked = ask("POST", PAPER, paper("bank", 100)).await;
    assert_eq!(locked, (409, json!({ "error": "verification_locked" })));
    let (status, case) = ask("GET", CASE, Vec::new()).await;
    assert_eq!(status, 200);
    assert_eq!(
        (
            &case["view"],
            &case["case"]["status"],
            &case["personVerified"]
        ),
        (&json!("pending"), &json!("pending"), &json!(true))
    );
    assert_eq!(case["case"]["documentKinds"], json!(["identity", "bank"]));
    sqlx::raw_sql(empty).execute(&mut admin).await.unwrap();
}
