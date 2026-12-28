//! Expected values from TypeScript (`fleet` oracle `pure.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::Value;

use super::*;

const JOURNEY: &str = include_str!("../tests/fixtures/area-reach-1-journey.jsonl");
/// Weeks that have both cells of their own and small ones folded together.
const FOLDED: &str = include_str!("../tests/fixtures/area-reach-1-journey-2.jsonl");
const KIND: &str = include_str!("../tests/fixtures/area-reach-1-kind.jsonl");

/// `weekKey` of `outcome-cohorts.ts`, for as long as its module is not ported.
fn monday(at: i64) -> String {
    const DAY: i64 = 86_400_000;
    const OFFSET: i64 = 7 * 3_600_000;
    let day = (at + OFFSET).div_euclid(DAY);
    let start = (day - (day + 3).rem_euclid(7)) * DAY;
    let mut iso = js_compat::date::to_iso_string(start as f64).unwrap();
    iso.truncate(10);
    iso
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn conv(v: &Value) -> JourneyConv {
    let messages = v["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| MessageEvent {
            flags: Default::default(),
            message_id: text(&m["messageId"]),
            conversation_id: None,
            buyer_id: text(&m["buyerId"]),
            seller_id: text(&m["sellerId"]),
            listing_id: text(&m["listingId"]),
            delivered_at: m["deliveredAt"].as_i64(),
            listing_state: None,
        });
    let replies = v["replies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| SellerReply {
            at: r["at"].as_i64().unwrap(),
            body: r["body"].as_str().map(str::to_owned),
            kind: r["kind"].as_str().map(str::to_owned),
            automated: r["automated"].as_bool().unwrap_or(false),
        });
    JourneyConv {
        conversation_id: text(&v["conversationId"]),
        buyer_id: text(&v["buyerId"]),
        listing_id: text(&v["listingId"]),
        seller_id: text(&v["sellerId"]),
        district: v["district"].as_str().map(str::to_owned),
        kind: text(&v["kind"]),
        listing_status: text(&v["listingStatus"]),
        messages: messages.collect(),
        replies: replies.collect(),
        confirmed_booking: v["confirmedBooking"].as_bool().unwrap(),
        contact_sessions: v["contactSessions"].as_u64(),
    }
}

fn replay(week_of: fn(i64) -> String) {
    for line in JOURNEY.lines().chain(FOLDED.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let convs: Vec<JourneyConv> = case["c"].as_array().unwrap().iter().map(conv).collect();
        let empties: Option<Vec<Empty>> = case["e"].as_array().map(|list| {
            list.iter()
                .map(|e| Empty {
                    week: text(&e["week"]),
                    district: text(&e["district"]),
                    kind: text(&e["kind"]),
                    n: e["n"].as_u64().unwrap(),
                })
                .collect()
        });
        let got = summarise_journey_with(
            week_of,
            &convs,
            empties.as_deref(),
            case["o"]["now"].as_i64().unwrap(),
            case["o"]["floor"].as_u64().unwrap(),
            case["o"]["sessionsCaptured"].as_bool().unwrap(),
        );
        // As text: the order of the keys and the way a number prints count too.
        assert_eq!(
            js_compat::json::stringify(&got).unwrap(),
            js_compat::json::stringify(&case["r"]).unwrap(),
            "{line}"
        );
    }
}

#[test]
fn summary_as_in_typescript() {
    assert!(JOURNEY.lines().count() > 30 && FOLDED.lines().count() == 16);
    replay(monday);
}

#[test]
fn summary_with_the_week_of_the_cohorts() {
    replay(week_key);
}

#[test]
fn kind_as_in_typescript() {
    for line in KIND.lines() {
        let (sub, attributes, expected): (Option<String>, Option<String>, String) =
            serde_json::from_str(line).unwrap();
        assert_eq!(
            journey_kind_of(sub.as_deref(), attributes.as_deref()),
            expected,
            "{line}"
        );
    }
}
