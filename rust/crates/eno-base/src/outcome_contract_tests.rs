//! `outcome_contract.rs` against what `oracle/pure.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;

const CASES: &str = include_str!("../tests/fixtures/shared-lib-36.jsonl");

fn text(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::to_owned)
}

fn flag(v: &Value, key: &str) -> bool {
    v[key].as_bool().unwrap_or_default()
}

fn flags(v: &Value) -> ActorFlags {
    ActorFlags {
        user_agent: text(v, "userAgent"),
        is_staff: flag(v, "isStaff"),
        is_test: flag(v, "isTest"),
        is_spam: flag(v, "isSpam"),
    }
}

fn state(v: &Value) -> Option<ListingState> {
    Some(match v.as_str()? {
        "public" => ListingState::Public,
        "held" => ListingState::Held,
        "rejected" => ListingState::Rejected,
        "removed" => ListingState::Removed,
        other => {
            assert_eq!(other, "draft");
            ListingState::Draft
        }
    })
}

fn name(reason: Option<ExclusionReason>) -> Value {
    reason.map_or(Value::Null, |reason| {
        json!(match reason {
            ExclusionReason::SelfContact => "self_contact",
            ExclusionReason::Bot => "bot",
            ExclusionReason::Staff => "staff",
            ExclusionReason::Test => "test",
            ExclusionReason::RejectedItem => "rejected_item",
            ExclusionReason::Retry => "retry",
            ExclusionReason::Spam => "spam",
            ExclusionReason::NotPublic => "not_public",
            ExclusionReason::NotDelivered => "not_delivered",
        })
    })
}

const STATUSES: [(&str, ConversationStatus); 5] = [
    ("excluded", ConversationStatus::Excluded),
    ("no_contact", ConversationStatus::NoContact),
    ("pending", ConversationStatus::Pending),
    ("qualified", ConversationStatus::Qualified),
    ("expired", ConversationStatus::Expired),
];

fn consent(i: &Value) -> Value {
    let c = &i["c"];
    let record = c["state"].as_str().map(|state| ConsentRecord {
        state: match state {
            "granted" => ConsentState::Granted,
            "declined" => ConsentState::Declined,
            "revoked" => ConsentState::Revoked,
            _ => ConsentState::Unanswered,
        },
        granted_at: c["grantedAt"].as_i64(),
        revoked_at: c["revokedAt"].as_i64(),
    });
    json!(consent_held_at(record.as_ref(), i["at"].as_i64().unwrap()))
}

fn first(i: &Value) -> Value {
    let event = |v: &Value| ListingEvent {
        flags: flags(v),
        seller_id: text(v, "sellerId").unwrap(),
        listing_id: text(v, "listingId").unwrap(),
        public_at: v["publicAt"].as_i64().unwrap(),
        state: state(&v["state"]).unwrap(),
        attempt_key: text(v, "attemptKey"),
    };
    let events: Vec<ListingEvent> = i.as_array().unwrap().iter().map(event).collect();
    let place = |e: &ListingEvent| events.iter().position(|x| std::ptr::eq(x, e)).unwrap();
    let (firsts, dropped) = first_valid_listing_by_seller(&events);
    let firsts: Vec<usize> = firsts.into_iter().map(place).collect();
    let dropped: Vec<Value> = dropped
        .iter()
        .map(|d| json!([place(d.event), d.counted, name(d.reason)]))
        .collect();
    json!({ "firsts": firsts, "dropped": dropped })
}

fn reply(v: &Value) -> SellerReply {
    SellerReply {
        at: v["at"].as_i64().unwrap(),
        body: text(v, "body"),
        kind: text(v, "kind"),
        automated: flag(v, "automated"),
    }
}

fn conversation(i: &Value) -> Value {
    let message = |v: &Value| MessageEvent {
        flags: flags(v),
        message_id: text(v, "messageId").unwrap(),
        conversation_id: None,
        buyer_id: text(v, "buyerId").unwrap(),
        seller_id: text(v, "sellerId").unwrap(),
        listing_id: text(v, "listingId").unwrap(),
        delivered_at: v["deliveredAt"].as_i64(),
        listing_state: state(&v["listingState"]),
    };
    let messages: Vec<_> = i["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(message)
        .collect();
    let replies: Vec<_> = i["replies"].as_array().unwrap().iter().map(reply).collect();
    let confirmed = i["qualification"]["at"].as_i64();
    let v = classify_conversation(&messages, &replies, confirmed, i["now"].as_i64().unwrap());
    let status = STATUSES.iter().find(|(_, s)| *s == v.status).unwrap().0;
    json!({ "status": status, "reason": name(v.reason), "pairKey": v.pair_key, "anchorAt": v.anchor_at,
        "windowEnd": v.window_end, "qualifiedAt": v.qualified_at })
}

fn summary(i: &Value) -> Value {
    // Its place in the input stands in for the anchor, which nothing here looks at.
    let verdict = |(place, v): (usize, &Value)| ConversationVerdict {
        status: STATUSES.iter().find(|(s, _)| v["status"] == *s).unwrap().1,
        reason: None,
        pair_key: text(v, "pairKey").unwrap(),
        anchor_at: i64::try_from(place).ok(),
        window_end: None,
        qualified_at: v["qualifiedAt"].as_i64(),
    };
    let verdicts: Vec<_> = i
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(verdict)
        .collect();
    let s = summarise_conversations(&verdicts);
    let places =
        |list: &[ConversationVerdict]| list.iter().map(|v| v.anchor_at).collect::<Vec<_>>();
    json!([
        places(&s.qualified),
        places(&s.pending),
        places(&s.expired),
        places(&s.excluded)
    ])
}

/// The lines with (or without) a user agent, and how many there were.
fn run(cases: &str, with_agent: bool) -> usize {
    let mut ran = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if flag(&case, "ua") != with_agent {
            continue;
        }
        let i = &case["i"];
        let answer = match case["f"].as_str().unwrap() {
            "consent" => consent(i),
            "excl" => name(actor_exclusion(&flags(i))),
            "first" => first(i),
            "reply" => json!(is_substantive_reply(&reply(i))),
            "conv" => conversation(i),
            "sum" => summary(i),
            "sid" => json!(is_session_id(i.as_str().unwrap())),
            other => {
                assert_eq!(other, "", "an unknown function");
                Value::Null
            }
        };
        assert_eq!(answer, case["o"], "{line}");
        ran += 1;
    }
    ran
}

#[test]
fn judges_as_the_typescript_judges() {
    assert!(run(CASES, false) > 250);
}

#[test]
fn crawlers_are_excluded_as_in_typescript() {
    assert!(run(CASES, true) > 5);
}

/// The unpacked `oracle/full/pure.jsonl.gz`.
#[test]
#[ignore = "needs OUTCOME_CONTRACT_FULL, the path of the unpacked full recording"]
fn the_full_recording() {
    let path = std::env::var("OUTCOME_CONTRACT_FULL").unwrap();
    assert!(run(&std::fs::read_to_string(path).unwrap(), false) > 15_000);
}

#[test]
fn every_character_counts_as_in_typescript() {
    let runs: Vec<u32> =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-36-letters.json")).unwrap();
    let all: String = ('\0'..=char::MAX).collect();
    let re = LETTER_OR_DIGIT.as_ref().unwrap();
    let found: Vec<u32> = re
        .find_iter(&all)
        .map(|hit| u32::from(all[hit.range()].chars().next().unwrap()))
        .collect();
    let recorded: Vec<u32> = runs
        .chunks(2)
        .flat_map(|run| run[0]..=run[1])
        .filter(|c| char::from_u32(*c).is_some())
        .collect();
    assert!(recorded.len() > 100_000);
    let differs = |a: &[u32], b: &[u32]| -> Vec<u32> {
        let b: HashSet<u32> = b.iter().copied().collect();
        a.iter()
            .copied()
            .filter(|c| !b.contains(c))
            .take(9)
            .collect()
    };
    assert_eq!(differs(&found, &recorded), [0; 0], "only in Rust");
    assert_eq!(differs(&recorded, &found), [0; 0], "only in TypeScript");
}
