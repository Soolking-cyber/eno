//! Answers and rows of `POST /api/auth/signed-out`, recorded from TypeScript (`oracle/route.ts`). There the claims of the token were handed
//! in; here a token carries them and the stand-in auth server accepts it, or refuses it.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::time::Duration;

use axum::{
    body::Body,
    http::{
        HeaderValue, Method,
        header::{ALLOW, AUTHORIZATION, CONTENT_TYPE, SET_COOKIE},
    },
};
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde_json::Value;

use super::{
    super::providers::tests::{NOWHERE, cases, cx, request, send},
    *,
};
use crate::facebook_connect::tests::Service;

const PATH: &str = "/api/auth/signed-out";

/// Of the kind only the auth server can judge. Made here, so that no file holds a text shaped like a key.
fn token(claims: &Value) -> String {
    let part = |value: &Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = claims.clone();
    if claims.is_null() {
        claims = json!({});
    }
    claims["exp"] = json!(4_102_444_800_u64);
    let head = part(&json!({ "alg": "HS256" }));
    format!("Bearer {head}.{}.c2ln", part(&claims))
}

fn asks(case: &Value) -> Request {
    let mut request = request(Method::POST, PATH);
    *request.body_mut() = Body::from(case["body"].as_str().unwrap().to_owned());
    if case["token"] == true {
        let token = HeaderValue::try_from(token(&case["claims"])).unwrap();
        request.headers_mut().insert(AUTHORIZATION, token);
    }
    // Without an address the guard writes "anon".
    let ip = case["ip"].as_str().unwrap_or("anon");
    request.extensions_mut().insert(ClientIp(ip.into()));
    request
}

/// Whether the auth server takes the token of the case.
fn judges(service: &Service, case: &Value) {
    let user = json!({ "id": "00000000-0000-4000-8000-000000000091", "app_metadata": {}, "user_metadata": {} });
    let answer = if case["claims"].is_null() {
        json!({ "status": 403, "body": r#"{"code":"bad_jwt"}"# })
    } else {
        json!({ "body": user.to_string() })
    };
    service.answers(&json!({ "user": answer }));
}

async fn same_answer(routes: &Router, case: &Value) {
    let (status, headers, text) = send(routes, asks(case)).await;
    assert_eq!(
        json!([status, text]),
        json!([case["status"], case["text"]]),
        "{case}"
    );
    assert_eq!(headers[CONTENT_TYPE], JSON_CONTENT_TYPE);
    assert!(!headers.contains_key(SET_COOKIE) && case["cookie"].is_null());
}

/// The record that cannot be written changes no answer.
#[tokio::test]
async fn the_answers_of_the_typescript_without_a_database() {
    let service = Service::start();
    let routes = routes().with_state(cx(Some(&service), NOWHERE, &[]));
    let cases = cases("token");
    assert!(cases.len() >= 25);
    for case in cases {
        judges(&service, &case);
        same_answer(&routes, &case).await;
    }
}

#[tokio::test]
async fn nobody_is_signed_in_without_an_auth_server() {
    let routes = routes().with_state(cx(None, NOWHERE, &[]));
    let case = json!({ "token": true, "claims": { "sub": "x" }, "body": "" });
    let (status, _, text) = send(&routes, asks(&case)).await;
    assert_eq!(
        (status, text.as_str()),
        (401, r#"{"error":"auth_required"}"#)
    );
    for (method, status) in [
        (Method::OPTIONS, 204),
        (Method::GET, 405),
        (Method::HEAD, 405),
    ] {
        let (got, headers, _) = send(&routes, request(method.clone(), PATH)).await;
        assert_eq!(got, status, "{method}");
        if method == Method::OPTIONS {
            assert_eq!(headers[ALLOW], "OPTIONS, POST");
        }
    }
}

/// `AUTH_2_DB="$(fleetdb area-auth-2)"`: a throwaway database with the site's tables. The record is made anew in it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rows_of_the_typescript() {
    let url = std::env::var("AUTH_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let head = cases("setup").remove(0);
    for sql in head["setup"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let service = Service::start();
    let on = routes().with_state(cx(Some(&service), &url, &[]));
    let off = routes().with_state(cx(Some(&service), &url, &[("SIGN_IN_RECORD", "0")]));
    for case in cases("token") {
        judges(&service, &case);
        same_answer(if case["off"] == true { &off } else { &on }, &case).await;
        // Written after the answer: long enough for a row that must not come, longer for one that must.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let mut left = Value::Null;
        for _ in 0..50 {
            let rows = AssertSqlSafe(head["state"].as_str().unwrap().to_owned());
            let rows: String = sqlx::query_scalar(rows)
                .fetch_one(&mut admin)
                .await
                .unwrap();
            left = serde_json::from_str(&rows).unwrap();
            if left == case["left"] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(left, case["left"], "{case}");
    }
}
