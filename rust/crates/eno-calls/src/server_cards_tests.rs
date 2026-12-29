use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::server_relay::tests::recorded;

static PUSHED: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Stands in for the real one and keeps what it was given, as `oracle/flows.ts` does.
pub(super) async fn send_push_to_profile(
    _: &Cx,
    to: Uuid,
    input: PushInput,
    d: &PushDelivery,
) -> Result<u32, DbError> {
    let text = |text| match text {
        PushText::Plain(text) => json!(text),
        PushText::Pair { vi, en } => json!([vi, en]),
    };
    let to = to.to_string();
    let urgency = d.urgency.map(|urgency| {
        assert_eq!(urgency, Urgency::High);
        "high"
    });
    PUSHED.lock().unwrap().push(json!([
        &to[to.len() - 1..],
        text(input.title),
        input.body.map(text),
        input.url,
        input.tag,
        input.silent,
        input.ring,
        input.badge,
        urgency,
        d.ttl_sec,
        d.topic,
        d.skip_badge,
    ]));
    Ok(1)
}

/// The pushes so far.
pub(crate) fn pushed() -> Vec<Value> {
    PUSHED.lock().unwrap().clone()
}

pub(crate) fn forget_pushes() {
    PUSHED.lock().unwrap().clear();
}

#[test]
fn texts_as_in_typescript() {
    for line in recorded("duration") {
        let secs = line["in"].as_f64().unwrap_or(f64::NAN);
        assert_eq!(duration(secs), line["out"], "{line}");
    }
    for line in recorded("card") {
        let state = line["in"][0].as_str().unwrap().parse().unwrap();
        let connected = line["in"][1] == true;
        let texts = CallEndReason::ALL.iter();
        let texts = texts.map(|reason| card_text(outcome_of(connected, state, *reason), 61.0));
        assert_eq!(json!(texts.collect::<Vec<_>>()), line["out"], "{line}");
    }
    for line in recorded("topic") {
        let call: Uuid = line["in"].as_str().unwrap().parse().unwrap();
        assert_eq!(json!([topic(call), tag(call)]), line["out"]);
    }
    let shown = eno_base::feed_text::cut_text(CALL_REQUEST_TEXT, 140.0);
    assert_eq!(shown, CALL_REQUEST_TEXT);
}
