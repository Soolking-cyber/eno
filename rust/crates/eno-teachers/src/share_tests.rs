#![allow(clippy::unwrap_used)]

use serde_json::Value;

use super::*;

/// Every mix of what the state is made of, in the order of `oracle/pure.ts`; one letter of `states` is one answer.
#[test]
fn states_as_the_typescript() {
    let cases: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-10-states.json"
    ))
    .unwrap();
    assert_eq!(cases["askAgain"], ASK_AGAIN_MS);
    let mut states = cases["states"].as_str().unwrap().chars();
    let at = |ms: &Value| ms.as_i64().and_then(DbTime::from_millis);
    for share in cases["shares"].as_array().unwrap() {
        let share = share.as_array().map(|times| VideoShare {
            requested_at: at(&times[0]),
            shared_at: at(&times[1]),
            revoked_at: at(&times[2]),
        });
        for on_request in [None, Some(true), Some(false)] {
            for path in [None, Some(""), Some("p")] {
                for live in [true, false] {
                    for now in [2000, 999 + ASK_AGAIN_MS, 1000 + ASK_AGAIN_MS] {
                        let file = path.is_some_and(|path| !path.is_empty());
                        let got = teacher_video_state(share.as_ref(), on_request, file, live, now);
                        let bits = [
                            got.available,
                            got.share_on,
                            got.shared,
                            got.requested,
                            got.ask_again,
                        ];
                        let bits = bits.iter().rev().fold(0, |n, bit| 2 * n + u32::from(*bit));
                        let want = states.next().unwrap().to_digit(32).unwrap();
                        assert_eq!(bits, want, "{share:?} {on_request:?} {path:?} {live} {now}");
                        assert_eq!(got.requested_at, share.and_then(|s| s.requested_at));
                    }
                }
            }
        }
    }
    assert_eq!(states.next(), None);
}
