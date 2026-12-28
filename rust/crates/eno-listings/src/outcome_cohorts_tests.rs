//! Against what `outcome-cohorts.ts` answered (oracle `pure.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_base::outcome_contract::{
    ActorFlags, ConsentRecord, ConsentState, ListingEvent, ListingState, MessageEvent, SellerReply,
};
use serde::Deserialize;

use super::*;

const RULES: &str = include_str!("../tests/fixtures/shared-lib-35-rules.jsonl");
const EXPORTS: &str = include_str!("../tests/fixtures/shared-lib-35-exports.jsonl");

fn of<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn replay_rules(cases: &str) -> usize {
    for line in cases.lines() {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let text = |at: usize| case[at].as_str();
        // Some of the times are beyond what a date holds, as doubles.
        let time = |at: usize| case[at].as_f64().unwrap() as i64;
        match text(0).unwrap() {
            "week" => {
                assert_eq!(week_start_ms(time(1)), time(2), "{line}");
                assert_eq!(week_key(time(1)), text(3).unwrap(), "{line}");
            }
            "key" => {
                let expected: Option<i64> = of(&case[2]);
                assert_eq!(week_start_from_key(text(1).unwrap()), expected, "{line}");
            }
            "status" => assert_eq!(week_status(time(1), time(2)), text(3).unwrap(), "{line}"),
            "min" => assert_eq!(min_cell_from_env(text(1)), of::<u64>(&case[2]), "{line}"),
            "range" => {
                let expected = match text(4) {
                    Some("bad_week") => Err(RangeError::BadWeek),
                    Some("bad_range") => Err(RangeError::BadRange),
                    Some("future_week") => Err(RangeError::FutureWeek),
                    Some("range_too_long") => Err(RangeError::RangeTooLong),
                    Some(other) => panic!("{other}"),
                    None => {
                        let (week_keys, from, to_exclusive) = of(&case[4]);
                        Ok(WeekRange {
                            week_keys,
                            from,
                            to_exclusive,
                        })
                    }
                };
                assert_eq!(resolve_range(text(1), text(2), time(3)), expected, "{line}");
            }
            "enc" => {
                let offset = of(&case[1]);
                assert_eq!(encode_cursor(offset, text(2).unwrap()), text(3).unwrap());
            }
            "dec" => {
                let expected = case[2].as_object().map(|c| Cursor {
                    offset: c["offset"].as_f64().unwrap(),
                    snapshot: of(&c["snapshot"]),
                });
                assert_eq!(decode_cursor(text(1)), expected, "{line}");
            }
            other => panic!("{other}"),
        }
    }
    cases.lines().count()
}

type Session = (
    String,
    i64,
    String,
    String,
    String,
    String,
    Option<(String, Option<i64>, Option<i64>)>,
);
type Message = (
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    u8,
);
type Reply = (i64, Option<String>, String, bool);
type Talk = (String, i64, Vec<Message>, Vec<Reply>, Option<i64>);

#[derive(Deserialize)]
struct Recorded {
    now: i64,
    sessions: Vec<Session>,
    listings: Vec<(String, String, i64, String, Option<String>, u8)>,
    claims: Vec<(String, i64, String, String)>,
    talks: Vec<Talk>,
}

fn flags(bits: u8) -> ActorFlags {
    ActorFlags {
        user_agent: None,
        is_staff: bits & 1 != 0,
        is_test: bits & 2 != 0,
        is_spam: bits & 4 != 0,
    }
}

fn state(name: &str) -> ListingState {
    match name {
        "public" => ListingState::Public,
        "held" => ListingState::Held,
        "rejected" => ListingState::Rejected,
        "removed" => ListingState::Removed,
        "draft" => ListingState::Draft,
        other => panic!("{other}"),
    }
}

fn input(r: Recorded) -> CohortInput {
    let session = |(id, started_at, channel, family, lang, market, consent): Session| SessionRow {
        id,
        started_at,
        channel,
        family,
        lang,
        market,
        consent: consent.map(|(state, granted_at, revoked_at)| ConsentRecord {
            state: match state.as_str() {
                "granted" => ConsentState::Granted,
                "declined" => ConsentState::Declined,
                "revoked" => ConsentState::Revoked,
                "unanswered" => ConsentState::Unanswered,
                other => panic!("{other}"),
            },
            granted_at,
            revoked_at,
        }),
    };
    let message =
        |(message_id, buyer_id, seller_id, listing_id, delivered_at, at, bits): Message| {
            MessageEvent {
                flags: flags(bits),
                message_id,
                conversation_id: None,
                buyer_id,
                seller_id,
                listing_id,
                delivered_at,
                listing_state: at.as_deref().map(state),
            }
        };
    let reply = |(at, body, kind, automated): Reply| SellerReply {
        at,
        body,
        kind: Some(kind),
        automated,
    };
    CohortInput {
        sessions: r.sessions.into_iter().map(session).collect(),
        listing_claims: r
            .claims
            .into_iter()
            .map(
                |(session_id, initiated_at, listing_id, seller_id)| ListingClaim {
                    session_id,
                    initiated_at,
                    listing_id,
                    seller_id,
                },
            )
            .collect(),
        seller_listings: r
            .listings
            .into_iter()
            .map(
                |(seller_id, listing_id, public_at, at, attempt_key, bits)| ListingEvent {
                    flags: flags(bits),
                    seller_id,
                    listing_id,
                    public_at,
                    state: state(&at),
                    attempt_key,
                },
            )
            .collect(),
        conversation_claims: r
            .talks
            .into_iter()
            .map(
                |(session_id, initiated_at, messages, replies, at)| ConversationClaim {
                    session_id,
                    initiated_at,
                    messages: messages.into_iter().map(message).collect(),
                    replies: replies.into_iter().map(reply).collect(),
                    qualification_at: at,
                },
            )
            .collect(),
        now: r.now,
    }
}

type Export = (
    String,
    Recorded,
    u64,
    i64,
    Vec<String>,
    String,
    String,
    String,
);

/// The cells, what may be published of them and the document, each as the text TypeScript writes.
fn replay_exports(cases: &str) -> usize {
    for (at, line) in cases.lines().enumerate() {
        let (_, recorded, k, from, week_keys, cells, publications, document): Export =
            serde_json::from_str(line).unwrap();
        let text = js_compat::json::stringify::<Value>;
        let input = input(recorded);
        let ours = aggregate_cells(&input);
        assert_eq!(js_compat::json::stringify(&ours).unwrap(), cells, "{at}");
        let ours = suppress(ours, k);
        let written = js_compat::json::stringify(&ours).unwrap();
        assert_eq!(written, publications, "{at}");
        let doc = build_export(ExportInput {
            publications: ours,
            from,
            to_exclusive: from + week_keys.len() as i64 * WEEK_MS,
            week_keys,
            k,
            now: input.now,
        })
        .unwrap();
        assert_eq!(js_compat::json::stringify(&doc).unwrap(), document, "{at}");
        // The routes send the rows by way of a `Value`.
        let rows = text(&serde_json::to_value(&doc.rows).unwrap()).unwrap();
        assert!(document.contains(&format!(r#""rows":{rows},"snapshot""#)));
    }
    cases.lines().count()
}

#[test]
fn weeks_ranges_and_cursors_as_in_typescript() {
    assert!(replay_rules(RULES) > 390);
}

#[test]
fn cells_and_documents_as_in_typescript() {
    assert_eq!(replay_exports(EXPORTS), 9);
}

/// `SHARED_LIB_35_FULL`: the folder with the unpacked recordings (`oracle/full/*.gz`).
#[test]
#[ignore = "needs the full recording"]
fn the_full_recording() {
    let folder = std::env::var("SHARED_LIB_35_FULL").unwrap();
    let read = |name| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap();
    assert!(replay_rules(&read("rules")) > 7000);
    assert!(replay_exports(&read("exports")) > 3000);
}

#[test]
fn a_time_that_is_no_date_is_an_error() {
    let input = ExportInput {
        publications: Vec::new(),
        week_keys: Vec::new(),
        from: 0,
        to_exclusive: 0,
        k: 10,
        now: i64::MAX,
    };
    assert_eq!(
        build_export(input).unwrap_err().to_string(),
        "Invalid time value"
    );
}
