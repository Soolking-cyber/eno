//! `src/lib/calls/server/signal.ts`; unit `area:calls#3`, note `area-calls-3.md`.
//!
//! The server's pass over a phone's event before it is stored or relayed. It keeps junk and stray addresses out of the tables; the check
//! that protects a call is the receiving phone's own.

use crate::protocol::{CallEvent, IceCandidate, Payload};
use crate::sdp_guard::{self, MOST_BYTES, Relays};

#[derive(Clone, Debug)]
pub enum Sanitized {
    /// Refused, never repaired.
    InvalidSdp,
    Clean(Box<Clean>),
}

#[derive(Clone, Debug)]
pub struct Clean {
    /// `None`: nothing is left to relay.
    pub event: Option<CallEvent>,
    /// Candidates that came, and those that are left.
    pub before: usize,
    pub after: usize,
    /// There were candidates and none is left, which is what a wrong relay list looks like. The route logs it; the event, if there is one,
    /// is still relayed.
    pub lost_all: bool,
}

/// `End` must not reach this: the route ends the call first. Box-only kinds are refused earlier too.
pub fn sanitize_client_event(event: CallEvent, allow: &Relays) -> Sanitized {
    sanitize_with(event, allow)
}

/// What `sdp_guard` decides, apart so that the tests can replay what the TypeScript guard decided.
trait Guard {
    fn accepts(&self, sdp: &str) -> bool;
    fn sanitize(&self, sdp: &str) -> String;
    fn candidate(&self, line: &str) -> Option<String>;
}

impl Guard for Relays {
    fn accepts(&self, sdp: &str) -> bool {
        sdp_guard::problems(sdp, MOST_BYTES).is_empty()
    }
    fn sanitize(&self, sdp: &str) -> String {
        sdp_guard::sanitize(sdp, self)
    }
    fn candidate(&self, line: &str) -> Option<String> {
        sdp_guard::candidate(line, self)
    }
}

fn sanitize_with(mut event: CallEvent, guard: &impl Guard) -> Sanitized {
    match &mut event.payload {
        Payload::Offer { sdp, .. } | Payload::Answer { sdp } => {
            if !guard.accepts(sdp) {
                return Sanitized::InvalidSdp;
            }
            let before = count_candidates(sdp);
            *sdp = guard.sanitize(sdp);
            let after = count_candidates(sdp);
            Sanitized::Clean(Box::new(Clean {
                event: Some(event),
                before,
                after,
                lost_all: before > 0 && after == 0,
            }))
        }
        Payload::Candidates(candidates) => {
            // The empty end marker is never relayed: one that overtakes real candidates makes Firefox ignore them.
            candidates.retain(|one| !one.candidate.is_empty());
            let before = candidates.len();
            *candidates = std::mem::take(candidates)
                .into_iter()
                .filter_map(|one| {
                    let candidate = guard.candidate(&one.candidate)?;
                    Some(IceCandidate { candidate, ..one })
                })
                .collect();
            let after = candidates.len();
            Sanitized::Clean(Box::new(Clean {
                event: (after > 0).then_some(event),
                before,
                after,
                lost_all: before > 0 && after == 0,
            }))
        }
        _ => Sanitized::Clean(Box::new(Clean {
            event: Some(event),
            before: 0,
            after: 0,
            lost_all: false,
        })),
    }
}

/// `/^a=candidate:/gm`. JavaScript's `^` also matches after a lone CR, U+2028 and U+2029, which no accepted description has.
fn count_candidates(sdp: &str) -> usize {
    sdp.split('\n')
        .filter(|line| line.starts_with("a=candidate:"))
        .count()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The recorded answers of `sdp-guard.ts` for one event, given only for the texts it was asked about.
    struct Recorded<'a> {
        texts: &'a Value,
        case: &'a Value,
    }

    impl Recorded<'_> {
        fn text(&self, at: &Value) -> &str {
            self.texts[usize::try_from(at.as_u64().unwrap()).unwrap()]
                .as_str()
                .unwrap()
        }
        fn asked(&self, sdp: &str) {
            assert_eq!(sdp, self.text(&self.case["event"]["payload"]["sdp"]));
        }
    }

    impl Guard for Recorded<'_> {
        fn accepts(&self, sdp: &str) -> bool {
            self.asked(sdp);
            self.case["guard"]["ok"].as_bool().unwrap()
        }
        fn sanitize(&self, sdp: &str) -> String {
            self.asked(sdp);
            self.text(&self.case["guard"]["sdp"]).to_owned()
        }
        fn candidate(&self, line: &str) -> Option<String> {
            let asked = self.case["event"]["payload"]["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|one| one["candidate"] != "")
                .position(|one| one["candidate"] == line)
                .unwrap();
            self.case["guard"]["lines"][asked]
                .as_str()
                .map(str::to_owned)
        }
    }

    /// Absent and null kept apart.
    fn optional<T>(value: Option<&Value>, read: impl Fn(&Value) -> T) -> Option<Option<T>> {
        value.map(|value| (!value.is_null()).then(|| read(value)))
    }

    fn event(from: &Value, sdp: impl Fn(&Value) -> String) -> CallEvent {
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let payload = &from["payload"];
        CallEvent {
            call_id: text(&from["callId"]),
            idempotency_key: text(&from["idempotencyKey"]),
            tab_id: text(&from["tabId"]),
            neg_id: from.get("negId").map(|id| id.as_u64().unwrap() as u32),
            payload: match from["kind"].as_str().unwrap() {
                "offer" => Payload::Offer {
                    sdp: sdp(&payload["sdp"]),
                    codec_plan: payload.get("codecPlan").cloned(),
                    capabilities: payload.get("capabilities").cloned(),
                },
                "answer" => Payload::Answer {
                    sdp: sdp(&payload["sdp"]),
                },
                "candidates" => Payload::Candidates(
                    payload["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|one| IceCandidate {
                            candidate: text(&one["candidate"]),
                            sdp_mid: optional(one.get("sdpMid"), text),
                            sdp_mline_index: optional(one.get("sdpMLineIndex"), |index| {
                                index.as_u64().unwrap() as u8
                            }),
                            username_fragment: optional(one.get("usernameFragment"), text),
                        })
                        .collect(),
                ),
                "ready" => Payload::Ready,
                "restart_request" => Payload::RestartRequest,
                "hold" => Payload::Hold {
                    seq: payload["seq"].as_u64().unwrap(),
                },
                "resume" => Payload::Resume {
                    seq: payload["seq"].as_u64().unwrap(),
                },
                other => panic!("{other}"),
            },
        }
    }

    /// `Debug` shows every field, absent and null apart; the types have no `PartialEq`.
    fn shown(answer: &Sanitized) -> String {
        format!("{answer:?}")
    }

    fn check(texts: &Value, case: &Value, answer: impl Fn(CallEvent, Recorded<'_>) -> Sanitized) {
        let recorded = || Recorded { texts, case };
        let read = |from: &Value| event(from, |at| recorded().text(at).to_owned());
        let expected = &case["answer"];
        let expected = if expected["ok"] == true {
            let count = |key: &str| usize::try_from(expected[key].as_u64().unwrap()).unwrap();
            Sanitized::Clean(Box::new(Clean {
                event: (!expected["event"].is_null()).then(|| read(&expected["event"])),
                before: count("before"),
                after: count("after"),
                lost_all: expected["lostAll"].as_bool().unwrap(),
            }))
        } else {
            assert_eq!(*expected, json!({"ok": false, "error": "invalid_sdp"}));
            Sanitized::InvalidSdp
        };
        let got = answer(read(&case["event"]), recorded());
        assert_eq!(shown(&got), shown(&expected), "{case}");
    }

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/area-calls-3-signal.json")).unwrap()
    }

    fn relays(case: &Value) -> Relays {
        Relays::new(
            case["allow"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry.as_str().unwrap()),
        )
    }

    #[test]
    fn as_typescript_answers() {
        let fixture = fixture();
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() > 70);
        for case in cases {
            check(&fixture["texts"], case, |event, guard| {
                sanitize_with(event, &guard)
            });
        }
    }

    #[test]
    fn as_typescript_answers_with_the_guard_of_this_crate() {
        let fixture = fixture();
        for case in fixture["cases"].as_array().unwrap() {
            check(&fixture["texts"], case, |event, _| {
                sanitize_client_event(event, &relays(case))
            });
        }
    }

    /// `oracle/signal.ts` writes it. `ENO_CALL_SIGNAL_GUARD=1` uses the guard of this crate instead of the recorded one.
    #[test]
    #[ignore = "needs ENO_CALL_SIGNAL_FULL, the path of the unpacked full recording"]
    fn the_full_recording() {
        let own_guard = std::env::var("ENO_CALL_SIGNAL_GUARD").is_ok();
        let path = std::env::var("ENO_CALL_SIGNAL_FULL").unwrap();
        let mut all = 0;
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let recorded: Value = serde_json::from_str(line).unwrap();
            let case = &recorded["cases"][0];
            check(&recorded["texts"], case, |event, guard| {
                if own_guard {
                    sanitize_client_event(event, &relays(case))
                } else {
                    sanitize_with(event, &guard)
                }
            });
            all += 1;
        }
        println!("{all} cases");
        assert!(all > 20_000);
    }
}
