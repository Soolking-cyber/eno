use serde_json::json;

use super::*;

/// The rest is in `routes/v1_tests.rs`, recorded from TypeScript.
#[test]
fn the_forms_the_doors_take() {
    let all = Ok("*".to_owned());
    assert_eq!(webhook_events(None), all);
    for raw in [json!(null), json!("*"), json!([]), json!(""), json!(["*"])] {
        assert_eq!(webhook_events(Some(&raw)), all, "{raw}");
    }
    let two = json!("listing.created, listing.updated");
    let stored = Ok("listing.created listing.updated".to_owned());
    assert_eq!(webhook_events(Some(&two)), stored);
    let no_list = Err(BadEvents::NoList);
    assert_eq!(webhook_events(Some(&json!({ "a": 1 }))), no_list);
    let beside_all = json!(["*", "listing.sold"]);
    let unknown = Err(BadEvents::Unknown("listing.sold".to_owned()));
    assert_eq!(webhook_events(Some(&beside_all)), unknown);
}

#[tokio::test]
async fn an_address_inside_is_not_safe() {
    assert!(is_safe_url("https://8.8.8.8/hook").await);
    // The system's own name for this machine: a lookup that leads inside.
    assert!(!is_safe_url("https://localhost/hook").await);
    assert!(!is_safe_url("https://8.8.8.8/a\0b").await);
}
