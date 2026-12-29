//! `src/lib/calls/server/events.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! What the server tells the phones, and the one way it does.
//!
//! ⛔ [`broadcast`] belongs in the transaction that wrote the change: the message leaves when it commits and never when it does not.
//! ⚠️ The messages are kept for about three days, so they carry no address of a visitor and no name.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{DbError, Tx, sqlx};
use js_compat::json;
use serde::Serialize;

use crate::protocol::{CallEvent, ParseError, Payload, ServerEvent, parse_event};

/// The name of every message about calls.
const REALTIME_EVENT: &str = "call_event";
/// Where a phone has the id of its tab.
const BOX_TAB: &str = "box";

/// What must reach every tab of a person. Not the topic of their chats: a connection joins a topic once, and the two live differently long.
#[must_use]
pub fn ring_topic(person: &str) -> String {
    format!("ring:{person}")
}

/// Everything inside a call. The two people of the conversation may listen, nobody else.
#[must_use]
pub fn call_topic(conversation: &str) -> String {
    format!("call:{conversation}")
}

/// An event of the server, under a new key.
///
/// # Errors
/// Every phone would refuse it: a bad call id, a report that is too long, or a kind that only phones send.
pub fn box_event(call_id: &str, payload: Payload) -> Result<ServerEvent, ParseError> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| ParseError::Invalid)?;
    let key = uuid::Builder::from_random_bytes(random).into_uuid();
    let event = CallEvent {
        call_id: call_id.to_owned(),
        idempotency_key: format!("box-{key}"),
        tab_id: BOX_TAB.to_owned(),
        neg_id: None,
        payload,
    };
    if !event.is_server_kind() {
        return Err(ParseError::Invalid);
    }
    parse_event(&serde_json::to_value(event).map_err(|_| ParseError::Invalid)?)
}

/// ⛔ In the transaction of the change it tells of.
///
/// # Errors
/// The database's: nothing of the transaction may be kept then.
pub async fn broadcast<E: Serialize>(
    tx: &mut Tx<'_>,
    topic: &str,
    event: &E,
) -> Result<(), DbError> {
    let event = json::stringify(event).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    sqlx::query("SELECT public.broadcast_call_event($1, $2, $3::text::jsonb)")
        .bind(topic)
        .bind(REALTIME_EVENT)
        .bind(event)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_base::calls_types::{CallEndReason, CallMedia};
    use serde_json::{Value, json};

    use super::*;

    const CALL: &str = "6f1c2b3a-4d5e-4f60-8a7b-9c0d1e2f3a4b";

    #[test]
    fn events_are_those_of_the_typescript() {
        let accepted = |tab: &str, capabilities| Payload::Accepted {
            callee_tab_id: tab.to_owned(),
            capabilities,
        };
        let reason = CallEndReason::Lost;
        // What `boxEvent` answered (`oracle/pure.ts`), `null` where it threw.
        let recorded: Vec<Value> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_calls_server-1-events.json"
        ))
        .unwrap();
        let long = |n: usize| Some(json!("x".repeat(n)));
        let events = [
            (
                CALL,
                Payload::Ring {
                    media: CallMedia::Video,
                },
            ),
            (CALL, Payload::Cancel),
            (CALL, Payload::Unavailable),
            (
                CALL,
                Payload::AnsweredElsewhere {
                    callee_tab_id: "tab-1".to_owned(),
                },
            ),
            (
                CALL,
                Payload::AnsweredElsewhere {
                    callee_tab_id: "tab 1".to_owned(),
                },
            ),
            (CALL, accepted("tab-1", None)),
            (CALL, accepted("tab-1", Some(Value::Null))),
            (
                CALL,
                accepted("tab-1", Some(json!({ "v": 1, "t": "é😀", "n": 1.5 }))),
            ),
            (CALL, accepted("", None)),
            (CALL, accepted("tab-1", long(8190)).clone()),
            (CALL, accepted("tab-1", long(8191))),
            (CALL, Payload::Ended { reason }),
            (CALL, Payload::End { reason }),
            (CALL, Payload::Ready),
            ("not-an-id", Payload::Cancel),
            ("6f1c2b3a-4d5e-9f60-8a7b-9c0d1e2f3a4b", Payload::Cancel),
            ("6F1C2B3A-4D5E-4F60-8A7B-9C0D1E2F3A4B", Payload::Cancel),
        ];
        assert_eq!(events.len(), recorded.len());
        for ((call, payload), expected) in events.into_iter().zip(recorded) {
            let mut got = json!(box_event(call, payload).ok());
            if let Some(key) = got.get_mut("idempotencyKey") {
                let id = key.as_str().unwrap().strip_prefix("box-").unwrap();
                assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 4);
                *key = json!("box-");
            }
            if let Some(text) = got.pointer_mut("/payload/capabilities")
                && text.as_str().is_some()
            {
                *text = json!(text.as_str().unwrap().len());
            }
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn topics() {
        assert_eq!(ring_topic("p"), "ring:p");
        assert_eq!(call_topic("c"), "call:c");
    }
}
