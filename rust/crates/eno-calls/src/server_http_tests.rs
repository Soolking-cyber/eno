use axum::http::HeaderValue;
use serde_json::json;

use super::*;
use crate::server_relay::tests::recorded;

fn bytes(hex: &str) -> Vec<u8> {
    let digits = hex.as_bytes().chunks(2);
    let byte = |pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    digits.map(byte).collect()
}

/// That reading stops at the limit is tested where it is written, at `eno_guard::read_bytes`.
#[tokio::test]
async fn bodies_as_in_typescript() {
    let (mut good, mut bad) = (0, 0);
    for line in recorded("body") {
        let input = &line["in"];
        let mut headers = HeaderMap::new();
        if let Some(length) = input[0].as_str() {
            headers.insert(CONTENT_LENGTH, HeaderValue::from_str(length).unwrap());
        }
        let pieces = input[1].as_array().unwrap().iter();
        let body: Vec<u8> = pieces
            .flat_map(|hex| bytes(hex.as_str().unwrap()))
            .collect();
        let most = usize::try_from(input[2].as_u64().unwrap()).unwrap();
        let got = match read_json_capped(&headers, Body::from(body), most).await {
            Ok(value) => {
                good += 1;
                json!({ "json": json::stringify(&value).unwrap() })
            }
            Err(refusal) => {
                bad += 1;
                assert_eq!(refusal, ApiError::bad_request());
                json!({ "code": "bad_request", "status": refusal.status.as_u16() })
            }
        };
        assert_eq!(got, line["out"], "{line}");
    }
    assert!(good > 10 && bad > 10, "{good} {bad}");
}

#[test]
fn reports_as_in_typescript() {
    for line in recorded("caps") {
        let report = match line["in"].as_str().unwrap() {
            "absent" => None,
            "null" => Some(Value::Null),
            "8190" => Some(json!("x".repeat(8190))),
            "8191" => Some(json!("x".repeat(8191))),
            "4095" => Some(json!("😀".repeat(4095))),
            "4096" => Some(json!("😀".repeat(4096))),
            "quotes" => Some(json!("\"".repeat(4096))),
            other => unreachable!("{other}"),
        };
        assert_eq!(
            capabilities_within_bound(report.as_ref()),
            line["out"],
            "{line}"
        );
    }
}
