#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use axum::http::HeaderValue;
use serde_json::{Value, json};

use super::*;
use crate::facebook_connect::{
    is_pkce_verifier,
    tests::{Service, call_cases, calls, cases, config, config_of, named},
};

#[tokio::test]
async fn addresses_and_names_are_those_of_typescript() {
    let fetch = Fetch::public().unwrap();
    for (name, settings, args, answer) in cases(&[
        "googleConfigured",
        "authorizeUrl",
        "txCookie",
        "stateMatches",
    ]) {
        let it = GoogleOauth::new(&named(&settings), fetch.clone());
        let got = match name.as_str() {
            "googleConfigured" => json!(it.configured()),
            "authorizeUrl" => {
                let part = |name: &str| args[0][name].as_str().unwrap().to_owned();
                let tx = Transaction {
                    state: part("state"),
                    nonce_raw: part("nonceRaw"),
                    nonce_hash: part("nonceHash"),
                    code_verifier: part("codeVerifier"),
                    code_challenge: part("codeChallenge"),
                };
                assert_eq!(format!("{tx:?}"), "Transaction { .. }");
                json!(it.authorize_url(&tx, args[1].as_str().unwrap()))
            }
            "txCookie" => json!(tx_cookie_name(args[0].as_str().unwrap())),
            _ => json!(state_matches(args[0].as_str(), args[1].as_str())),
        };
        assert_eq!(got, answer, "{name} {settings} {args:?}");
    }
}

#[test]
fn a_transaction_fits_together() {
    let (one, two) = (new_transaction().unwrap(), new_transaction().unwrap());
    assert_eq!(
        (
            one.state.len(),
            one.nonce_raw.len(),
            one.code_verifier.len()
        ),
        (43, 43, 86)
    );
    assert!(is_pkce_verifier(&one.code_verifier));
    assert_eq!(one.nonce_hash, sha256_hex(&one.nonce_raw));
    assert_eq!(one.code_challenge, pkce_challenge(&one.code_verifier));
    assert!(one.state != two.state && one.nonce_raw != two.nonce_raw);
    assert!(one.code_verifier != two.code_verifier && one.state != one.nonce_raw);
}

#[tokio::test]
async fn a_code_is_exchanged_as_in_typescript() {
    let service = Service::start();
    let usual = json!({ "NEXT_PUBLIC_GOOGLE_CLIENT_ID": "12-é.apps.example", "GOOGLE_CLIENT_SECRET": "g s+&" });
    for case in call_cases("exchange") {
        service.answers(&case["answers"]);
        let settings = config_of(case.get("env").unwrap_or(&usual));
        let mut it = GoogleOauth::new(&settings, service.fetch.clone());
        assert_eq!(it.token_url, "https://oauth2.googleapis.com/token");
        it.token_url = format!("{}/token", service.url);
        let text = |at: usize| case["args"][at].as_str().unwrap();
        let got = match it.exchange(text(0), text(1), text(2)).await {
            Ok(token) => json!({ "ok": true, "idToken": token }),
            Err(failure) => json!({ "ok": false, "reason": match failure {
                ExchangeFailure::NotConfigured => "not_configured",
                ExchangeFailure::HttpError => "http_error",
                ExchangeFailure::NoIdToken => "no_id_token",
                ExchangeFailure::Network => "network",
            } }),
        };
        // Where TypeScript throws, or passes on something that is no text (question set 6).
        let odd = case["got"].get("threw").is_some()
            || case["got"]["idToken"].as_str().is_none() && case["got"]["ok"] == true;
        let expected = if odd {
            json!({ "ok": false, "reason": "no_id_token" })
        } else {
            case["got"].clone()
        };
        assert_eq!(got, expected, "{case}");
        assert_eq!(
            service.asked(),
            calls(&case, "https://oauth2.googleapis.com")
        );
    }
    assert_eq!(BOUNDS.time, Duration::from_secs(10));
}

/// Settings, `Host`, address of the request, answer.
type Origin = (Value, (Option<String>, String), String);

fn origins(local: bool) -> usize {
    let cases = include_str!("../tests/fixtures/auth-2-origin.jsonl").lines();
    let cases = cases.map(|line| serde_json::from_str::<Origin>(line).unwrap());
    let mut seen = 0;
    for (settings, (host, url), answer) in cases {
        if local != (settings["LOCAL_AUTH"] == "1" || settings["NODE_ENV"] == "development") {
            continue;
        }
        let mut headers = HeaderMap::new();
        if let Some(host) = &host {
            headers.insert(HOST, HeaderValue::from_str(host).unwrap());
        }
        let got = AuthOrigin::new(&config_of(&settings)).canonical(&headers, &url);
        assert_eq!(got, answer, "{settings} {host:?} {url}");
        seen += 1;
    }
    seen
}

#[test]
fn a_sign_in_stays_on_the_hosts_typescript_allows() {
    assert_eq!(origins(false), 200);
    let live = AuthOrigin::new(&config(&[]));
    let mut headers = HeaderMap::new();
    headers.insert(HOST, HeaderValue::from_bytes(b"eno.vn\xe9").unwrap());
    assert_eq!(
        live.canonical(&headers, "https://x.test/"),
        "https://eno.vn"
    );
}

#[test]
fn a_preview_stays_on_this_machine_as_in_typescript() {
    assert_eq!(origins(true), 87);
}
