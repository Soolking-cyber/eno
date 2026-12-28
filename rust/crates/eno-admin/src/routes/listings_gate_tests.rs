//! Both routes as a visitor meets them: who is let in, by a stand-in auth server on this machine that knows one person whatever token is
//! shown. TypeScript asks `getAdmin()` before anything else (`route()`, `photo-override/route.ts`): cookies only, 403 `Forbidden`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request},
};
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tower::ServiceExt;

use super::{super::listings_photo_override, tests};

const LISTINGS: &str = "/api/admin/listings";
const OVERRIDE: &str = "/api/admin/listings/photo-override";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:9/none";
const ADMIN: &str = "admin@example.test";

fn serve_auth(email: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buffer = [0; 8192];
            assert!(stream.read(&mut buffer).unwrap() > 0);
            let body = json!({
                "id": "11111111-1111-4111-8111-111111111111", "aud": "authenticated", "email": email,
            })
            .to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all((head + &body).as_bytes()).unwrap();
        }
    });
    address
}

fn cx(database: &str, settings: &[(&str, &str)]) -> super::Cx {
    let settings = settings
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()));
    super::Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A site where the token belongs to `email`.
fn site(database: &str, email: &'static str) -> super::Cx {
    let auth = serve_auth(email);
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth.as_str()),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "key"),
        ("ADMIN_EMAILS", ADMIN),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    cx(database, &settings)
}

/// The two ways to show a session, made while the test runs: in the cookie, or in the header alone.
fn session() -> [(&'static str, String); 2] {
    let part = |v: Value| js_compat::base64::encode_url(v.to_string().as_bytes());
    let id = "11111111-1111-4111-8111-111111111111";
    let head = part(json!({ "alg": "HS256", "typ": "JWT" }));
    let claims = part(json!({ "sub": id, "exp": 4_102_444_800_u64 }));
    let token = format!("{head}.{claims}.c2ln");
    let cookie = part(json!({
        "access_token": token, "refresh_token": "r", "token_type": "bearer",
        "expires_at": 4_102_444_800_u64, "expires_in": 3600
    }));
    [
        ("cookie", format!("sb-127-auth-token=base64-{cookie}")),
        ("authorization", format!("Bearer {token}")),
    ]
}

async fn send(
    cx: &super::Cx,
    method: Method,
    path: &str,
    header: Option<&(&str, String)>,
    body: &str,
) -> (u16, String) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some((name, value)) = header {
        request = request.header(*name, value);
    }
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let routes = super::routes().merge(listings_photo_override::routes());
    let answer = routes.with_state(cx.clone()).oneshot(request).await;
    let answer = answer.unwrap();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn only_an_admins_cookie_opens_the_routes() {
    let [cookie, bearer] = session();
    let (admin, other) = (site(NOWHERE, ADMIN), site(NOWHERE, "other@example.test"));
    let unreadable = "{";
    // Past the gate each of these is answered in another way than 403: no database, a body that is no JSON, no listing named.
    for (method, path, body, inside) in [
        (
            Method::GET,
            LISTINGS,
            "",
            (500, r#"{"error":"internal_error"}"#),
        ),
        (
            Method::POST,
            LISTINGS,
            unreadable,
            (400, r#"{"error":"bad_request"}"#),
        ),
        (
            Method::POST,
            LISTINGS,
            r#"{"ids":[]}"#,
            (400, r#"{"error":"no_ids"}"#),
        ),
        (
            Method::POST,
            OVERRIDE,
            unreadable,
            (400, r#"{"error":"bad_request"}"#),
        ),
    ] {
        for (who, cx, header) in [
            ("nobody", &admin, None),
            ("not an admin", &other, Some(&cookie)),
            ("a token in the header", &admin, Some(&bearer)),
        ] {
            let got = send(cx, method.clone(), path, header, body).await;
            let refused = (403, r#"{"error":"Forbidden"}"#.to_owned());
            assert_eq!(got, refused, "{who}: {method} {path} {body}");
        }
        let got = send(&admin, method.clone(), path, Some(&cookie), body).await;
        assert_eq!(
            got,
            (inside.0, inside.1.to_owned()),
            "{method} {path} {body}"
        );
    }
}

#[tokio::test]
async fn without_sign_in_settings_the_error_is_the_wrappers() {
    let cx = cx(NOWHERE, &[]);
    for (method, path) in [
        (Method::GET, LISTINGS),
        (Method::POST, LISTINGS),
        (Method::POST, OVERRIDE),
    ] {
        let got = send(&cx, method, path, None, "{}").await;
        assert_eq!(got, (500, r#"{"error":"internal_error"}"#.to_owned()));
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_refused_visitor_changes_nothing() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut raw = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(tests::SEED.to_owned()))
        .execute(&mut raw)
        .await
        .unwrap();
    let audits = r#"INSERT INTO compliance_audit("actorType",action,"subjectType","subjectId",detail,"rowHash")
        SELECT 'system', 'listing.photo.held', 'listing', $1, '{"photos":[{"key":"x/a.webp","rule":"flyer"}]}', 'h'"#;
    let listing = "a".repeat(24);
    sqlx::query(r#"UPDATE "Listing" SET id = $1 WHERE id = 'l03'"#)
        .bind(&listing)
        .execute(&mut raw)
        .await
        .unwrap();
    sqlx::query(audits)
        .bind(&listing)
        .execute(&mut raw)
        .await
        .unwrap();
    let dump = r#"SELECT (SELECT json_agg(l ORDER BY id) FROM "Listing" l)::text || (SELECT json_agg(r ORDER BY id) FROM "Report" r)::text"#;
    let before: String = sqlx::query_scalar(dump).fetch_one(&mut raw).await.unwrap();

    let [cookie, bearer] = session();
    let (admin, other) = (site(&url, ADMIN), site(&url, "other@example.test"));
    let photo = json!({ "listingId": listing, "key": "x/a.webp" }).to_string();
    let asks: Vec<(&str, String)> = ["delete", "hide", "feature", "unverify"]
        .into_iter()
        .map(|action| {
            (
                LISTINGS,
                json!({ "action": action, "ids": ["l01", "l02"] }).to_string(),
            )
        })
        .chain([(OVERRIDE, photo.clone())])
        .collect();
    for (path, body) in &asks {
        for (cx, header) in [
            (&admin, None),
            (&other, Some(&cookie)),
            (&admin, Some(&bearer)),
        ] {
            assert_eq!(
                send(cx, Method::POST, path, header, body).await.0,
                403,
                "{body}"
            );
        }
    }
    let after: String = sqlx::query_scalar(dump).fetch_one(&mut raw).await.unwrap();
    assert_eq!(before, after);
    tests::neighbours::WORLD.with_borrow(|w| assert!(w.calls.is_empty(), "{:?}", w.calls));

    // The same requests of an admin do what they ask.
    let hide = &asks[1].1;
    let got = send(&admin, Method::POST, LISTINGS, Some(&cookie), hide).await;
    assert_eq!(got, (200, r#"{"ok":true,"affected":2}"#.to_owned()));
    let hidden = r#"SELECT count(*) FROM "Listing" WHERE id IN ('l01','l02') AND status = 'hidden' AND NOT verified"#;
    let hidden: i64 = sqlx::query_scalar(hidden)
        .fetch_one(&mut raw)
        .await
        .unwrap();
    assert_eq!(hidden, 2);
    listings_photo_override::tests::neighbours::WORLD.with_borrow_mut(|w| {
        w.case = json!({ "restores": [["u"]], "pass": { "skip": "gone" } });
    });
    let got = send(&admin, Method::POST, OVERRIDE, Some(&cookie), &photo).await;
    let done = r#"{"ok":true,"restored":1,"pass":{"skip":"gone"}}"#;
    assert_eq!(got, (200, done.to_owned()));
}
